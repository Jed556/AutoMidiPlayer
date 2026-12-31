<script lang="ts">
  import { DEFAULT_UI_PREFERENCES } from '../../../../shared/defaults/settings';
  import { onMount, onDestroy, untrack } from 'svelte';
  import { fromAction } from 'svelte/attachments';
  import { scrollPositionStore } from '../../state/scrollPositionStore';
  import { manualViewportPosition } from '../../utils/scrollPositions';
  import { uiStore } from '../../state/uiStore.svelte';
  import { seekRoll, type RollSource } from './rollSource';
  import { PreviewFit, rememberRollView, restoreRollView } from './rollViewport';
  import { controlUsesKey, matchViewHotkey } from '../../utils/inAppHotkeys';
  import { settingsStore } from '../../state/settingsStore.svelte';
  import { themeStore } from '../../state/themeStore.svelte';
  import { animationStore } from '../../state/animationStore.svelte';
  import { noteGrowth } from '../../utils/noteGrowth';
  import { appendedNotes, noteStart, noteDuration, type RollTrack } from '../../utils/noteIndex';
  import { getNoteTextColor } from '../../utils/noteAppearance';
  import { PianoKeyWindow, PianoStrikeEffects, type PianoStrike } from './pianoStrikeEffects';
  import { FrameTween } from '../../utils/frameTween';
  import type { RollNote, KeyChangeMarker } from '$shared/types/midi';
  import MarkerHover from './MarkerHover.svelte';
  import { markerAt, markerTime, type MarkerLayout } from './markerLayout';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import {
    addedNotesOutsideView,
    calculateFitKeyHeight,
    calculateScrollYFromCenter,
    limitRollZoom,
    resizeRollLayer,
    rollResizeScale,
    visiblePitchRange,
    KEY_WIDTH,
  } from './rollLayout';

  interface Props {
    source: RollSource;
    markers: MarkerLayout;
    active: boolean;
    renderTracks: RollTrack[];
    zoomX?: number;
    zoomY?: number;
    scrollX?: number;
    onPlayheadPosition?: (x: number) => void;
    hoverTime?: number | null;
    isLockedToPlayhead?: boolean;
    highlightedTrackIndex?: number | null;
    persistenceKey?: string;
  }

  let {
    source,
    markers,
    active,
    renderTracks,
    zoomX = $bindable(DEFAULT_UI_PREFERENCES.studio.zoomX), // pixels per second
    zoomY = $bindable(DEFAULT_UI_PREFERENCES.studio.zoomY), // pixels per semitone
    scrollX = $bindable(0),
    onPlayheadPosition,
    hoverTime = $bindable(null),
    isLockedToPlayhead = $bindable(DEFAULT_UI_PREFERENCES.studio.isLockedToPlayhead),
    highlightedTrackIndex = null,
    persistenceKey,
  }: Props = $props();

  let scrollY = $state(0);
  const transport = $derived(source.transport);
  const preview = $derived(source.kind === 'preview' ? source.transport : undefined);
  const editor = $derived(source.kind === 'song' ? source.transport : undefined);

  function formatHoverTime(seconds: number): string {
    const m = Math.floor(seconds / 60);
    const s = Math.floor(seconds % 60);
    const ms = Math.floor((seconds % 1) * 10);
    return `${m}:${s < 10 ? '0' : ''}${s}.${ms}`;
  }

  let canvasContainer: HTMLDivElement;
  let canvas: HTMLCanvasElement;
  let overlayCanvas: HTMLCanvasElement;
  let overlayCtx: CanvasRenderingContext2D | null = null;
  let strikeEffects: PianoStrikeEffects | null = null;
  const keyWindow = new PianoKeyWindow();
  let reducedMotion = $state(false);
  const effectsEnabled = $derived(!settingsStore.settings.reducePianoRollEffects && !animationStore.isOff && !reducedMotion);
  let motionQuery: MediaQueryList | null = null;
  const handleMotionChange = () => { reducedMotion = motionQuery?.matches ?? false; };
  let ctx: CanvasRenderingContext2D | null = null;
  let animFrameId = 0;
  let frameTime = 0;

  function requestPaint() {
    if (!ctx || !mounted || animFrameId || document.hidden || !active) return;
    animFrameId = requestAnimationFrame(paintFrame);
  }

  function paintFrame(timestamp: number) {
    animFrameId = 0;
    // During a resize, use the current bounds for the playback paint so
    // ResizeObserver doesn't have to paint the same frame a second time.
    if (resizing) {
      resizing = false;
      measureCanvas(canvasContainer.getBoundingClientRect());
    }
    render(timestamp);
  }

  function visibilityChanged() {
    if (document.hidden) {
      cancelAnimationFrame(animFrameId);
      animFrameId = 0;
      keyWindow.reset();
      preview?.activeTrackIds.clear();
      strikeEffects?.clear();
    } else {
      dirty = true;
      requestPaint();
    }
  }

  const MIN_PITCH = 21; // A0
  const MAX_PITCH = 108; // C8
  const TOTAL_PITCHES = MAX_PITCH - MIN_PITCH + 1;

  const layeredTracks = $derived(highlightedTrackIndex === null ? renderTracks : [
    ...renderTracks.filter(track => track.index !== highlightedTrackIndex),
    ...renderTracks.filter(track => track.index === highlightedTrackIndex),
  ]);
  let dirty = true;
  let overlayDirty = true;
  let renderedTime = NaN;
  let renderedTracks: RollTrack[] | undefined;
  const heldTrackIds = new Set<number>();
  // While the playhead is still, keep existing pixels and repaint just the
  // source-time range touched by new notes, including overlaps in other layers.
  let damagedLeft = Infinity;
  let damagedRight = -Infinity;

  function damage(x: number, w: number) {
    if (x > width || x + w < KEY_WIDTH) return;
    damagedLeft = Math.min(damagedLeft, Math.floor(x) - 2);
    damagedRight = Math.max(damagedRight, Math.ceil(x + w) + 2);
  }
  let width = 0;
  let height = 0;
  let pixelRatio = 1;
  let sizeDirty = false;
  let resizing = false;
  // The window can collapse a sidebar automatically. Its transition may start
  // several paints later. A manual drawer change creates a new layout instead.
  const sidebarLayout = $derived({
    libraryWidth: uiStore.libraryWidth,
    collapsed: source.kind === 'preview' ? uiStore.converterSidebarCollapsed : uiStore.studioSidebarCollapsed,
  });
  let windowLayout: typeof sidebarLayout | undefined;
  let windowResizePending = false;
  let mounted = $state(false);
  let viewportInitialized = false;
  let previewFit: PreviewFit | undefined;
  let viewportKey = '';
  let lastViewport = { x: 0, y: 0 };
  let viewportSaveTimer: ReturnType<typeof setTimeout> | undefined;

  function rollSize() {
    return { width, height, windowWidth: window.innerWidth, windowHeight: window.innerHeight };
  }

  // A pending song fit takes precedence over a saved viewport.
  $effect(() => {
    const key = persistenceKey;
    if (!mounted || !key) return;
    let disposed = false;
    untrack(cancelZoomAnimations);
    viewportInitialized = false;
    viewportKey = key;
    void scrollPositionStore.ready().then(() => {
      if (disposed) return;
      untrack(() => {
        const view = restoreRollView(source, key, rollSize());
        windowLayout = view?.resized ? sidebarLayout : undefined;
        if (view) {
          zoomX = view.zoomX;
          zoomY = view.zoomY;
          isLockedToPlayhead = view.locked;
        }
        previewFit = preview ? new PreviewFit(view?.fittedVersion) : undefined;
        const saved = source.kind === 'song' && source.fitPending ? undefined : scrollPositionStore.get(key);
        const containerH = height || canvasContainer?.clientHeight || 400;
        const maxY = Math.max(0, TOTAL_PITCHES * zoomY - containerH);
        const centerY = Math.max(0, (MAX_PITCH - 60) * zoomY - containerH / 2);
        scrollY = Math.min(maxY, saved ? saved.y * (view?.scale.y ?? 1) : centerY);
        const manualX = Math.min(Math.max(0, transport.durationSeconds * zoomX), (saved?.x ?? 0) * (view?.scale.x ?? 1));
        scrollX = isLockedToPlayhead
          ? Math.max(0, transport.currentTimeSeconds * zoomX)
          : manualX;
        zoomYCenterFromTopTo = (scrollY + containerH / 2) / zoomY;
        zoomYCenterFromTopFrom = zoomYCenterFromTopTo;
        lastViewport = { x: manualX, y: scrollY };
        viewportInitialized = true;
        dirty = true;
        requestPaint();
      });
    });
    return () => {
      disposed = true;
      if (viewportSaveTimer) clearTimeout(viewportSaveTimer);
      viewportSaveTimer = undefined;
      if (viewportInitialized) {
        rememberRollView(source, {
          key, size: rollSize(), zoomX, zoomY, locked: isLockedToPlayhead, fittedVersion: previewFit?.version,
        });
        scrollPositionStore.set(key, lastViewport);
      }
      viewportInitialized = false;
    };
  });

  function rememberViewport(next: typeof lastViewport) {
    if (next === lastViewport) return;
    lastViewport = next;
    if (!viewportSaveTimer) viewportSaveTimer = setTimeout(() => {
      viewportSaveTimer = undefined;
      scrollPositionStore.set(viewportKey, lastViewport);
    }, 250);
  }

  $effect(() => {
    const position = { x: scrollX, y: scrollY };
    const locked = isLockedToPlayhead;
    if (viewportInitialized) rememberViewport(manualViewportPosition(lastViewport, position, locked));
  });
  $effect(() => {
    active; transport.activeSong?.id; preview?.versionId; transport.seekRevision;
    keyWindow.reset();
    strikeEffects?.clear();
    dirty = true;
    requestPaint();
  });

  $effect(() => {
    zoomX; zoomY; scrollX; scrollY; isLockedToPlayhead;
    themeStore.themeProgress; themeStore.accentColor;
    highlightedTrackIndex; animationStore.durationMs; reducedMotion; effectsEnabled; hoveredTarget;
    transport.currentTimeSeconds; transport.isPlaying;
    transport.isScrubbing;
    editor?.activeNotes;
    markers;
    dirty = true;
    requestPaint();
  });

  $effect(() => {
    layeredTracks;
    requestPaint();
  });

  $effect(() => {
    hoverTime; isDraggingMarker; dragCurrentTimeMs;
    preview?.confirmedSeconds;
    overlayDirty = true;
    requestPaint();
  });

  // Hover state
  let hoveredTarget = $state.raw<{ note: RollNote; track: RollTrack } | null>(null);
  const hoveredNote = $derived(hoveredTarget?.note ?? null);
  let hoverStartedAt = 0;
  const HOVER_GAP = 4;
  let hoveredMarker: KeyChangeMarker | null = $state(null);
  let markerHover = $state<ReturnType<typeof MarkerHover>>();
  let tooltipPos = $state({ x: 0, y: 0 });

  $effect(() => {
    if (hoveredTarget && (!renderTracks.includes(hoveredTarget.track) || hoveredTarget.track.muted)) {
      hoveredTarget = null;
    }
  });

  // Panning & dragging state
  let isMiddlePanning = $state(false);
  let isSpacePressed = $state(false);
  let panStartX = 0;
  let panStartY = 0;
  let initialScrollX = 0;
  let initialScrollY = 0;
  let isDraggingPlayhead = false;
  let isPointerDownPlayhead = false;
  let playheadScrubScrollX = 0;
  let startPlayheadMouseX = 0;
  let startPlayheadMouseY = 0;

  // Key marker dragging
  let isDraggingMarker = $state(false);
  let isPointerDownMarker = false;
  let isPointerDownMarkerBadge = false;
  let hasMarkerMoved = false;
  let draggedMarker: KeyChangeMarker | null = null;
  let dragStartMouseX = 0;
  let dragStartTimeMs = 0;
  let dragCurrentTimeMs = $state<number | null>(null);

  function markerX(marker: KeyChangeMarker, time: number) {
    if (isDraggingMarker && marker.id === draggedMarker?.id && dragCurrentTimeMs !== null) {
      time = dragCurrentTimeMs / 1000;
    }
    return KEY_WIDTH + time * zoomX - scrollX;
  }

  function popupX(marker: KeyChangeMarker) {
    const x = markerX(marker, markerTime(marker));
    const containerW = width || canvasContainer?.clientWidth || 800;
    return Math.max(KEY_WIDTH + 48, Math.min(containerW - 48, x));
  }

  // Smooth Zoom Animation State
  const zoomAnimationX = new FrameTween();
  let zoomXAnchorTimeSec = 0;

  const zoomAnimationY = new FrameTween();
  let zoomYCenterFromTopFrom = 0;
  let zoomYCenterFromTopTo = 0;

  function getAnimationDuration(): number {
    if (reducedMotion || animationStore.isOff || animationStore.durationMs <= 0) {
      return 0;
    }
    return animationStore.durationMs;
  }

  export function cancelZoomAnimations() {
    zoomAnimationX.cancel();
    if (zoomAnimationY.active) {
      zoomAnimationY.cancel();
      const ch = canvasContainer?.clientHeight || 400;
      zoomYCenterFromTopTo = (scrollY + ch / 2) / (zoomY || 1);
      zoomYCenterFromTopFrom = zoomYCenterFromTopTo;
    }
  }

  function zoomToX(target: number) {
    const clamped = limitRollZoom(target, zoomAnimationX.target(zoomX), 20, 400);
    if (!zoomAnimationX.active && zoomX === clamped) return;

    if (!zoomAnimationX.active) {
      zoomXAnchorTimeSec = isLockedToPlayhead
        ? transport.currentTimeSeconds
        : Math.max(0, scrollX / (zoomX || 1));
    }

    const duration = getAnimationDuration();
    if (duration <= 0) {
      zoomAnimationX.cancel();
      zoomX = clamped;
      scrollX = Math.max(0, zoomXAnchorTimeSec * clamped);
      dirty = true;
      return;
    }

    zoomAnimationX.start(zoomX, clamped, performance.now(), duration);
    requestPaint();
  }

  export function zoomInX() {
    const base = zoomAnimationX.target(zoomX);
    zoomToX(base * 1.25);
  }

  export function zoomOutX() {
    const base = zoomAnimationX.target(zoomX);
    zoomToX(base * 0.8);
  }

  export function resetZoomX() {
    zoomToX(DEFAULT_UI_PREFERENCES.studio.zoomX);
  }

  function zoomToY(target: number, specificCenterFromTop?: number) {
    const clamped = limitRollZoom(target, zoomAnimationY.target(zoomY), 2, 40);
    if (specificCenterFromTop === undefined && zoomAnimationY.active &&
        zoomAnimationY.target(zoomY) === clamped && zoomYCenterFromTopFrom === zoomYCenterFromTopTo) return;

    const containerH = canvasContainer?.clientHeight || 400;
    const currentCenter = (scrollY + containerH / 2) / (zoomY || 1);

    if (specificCenterFromTop !== undefined) {
      zoomYCenterFromTopFrom = currentCenter;
      zoomYCenterFromTopTo = specificCenterFromTop;
    } else if (!zoomAnimationY.active || zoomYCenterFromTopFrom !== zoomYCenterFromTopTo) {
      zoomYCenterFromTopFrom = currentCenter;
      zoomYCenterFromTopTo = currentCenter;
    }

    const duration = getAnimationDuration();
    if (duration <= 0) {
      zoomAnimationY.cancel();
      zoomY = clamped;
      zoomYCenterFromTopFrom = zoomYCenterFromTopTo;
      scrollY = calculateScrollYFromCenter(zoomYCenterFromTopTo, clamped, containerH, TOTAL_PITCHES);
      dirty = true;
      return;
    }

    const targetScrollY = calculateScrollYFromCenter(zoomYCenterFromTopTo, clamped, containerH, TOTAL_PITCHES);
    if (Math.abs(clamped - zoomY) < 0.001 && Math.abs(targetScrollY - scrollY) < 0.5) {
      zoomAnimationY.cancel();
      zoomY = clamped;
      zoomYCenterFromTopFrom = zoomYCenterFromTopTo;
      scrollY = targetScrollY;
      dirty = true;
      return;
    }

    // A fit request can change the center while retaining the same key height.
    zoomAnimationY.cancel();
    zoomAnimationY.start(zoomY, clamped, performance.now(), duration);
    requestPaint();
  }

  export function zoomInY() {
    const base = zoomAnimationY.target(zoomY);
    zoomToY(base + 2);
  }

  export function zoomOutY() {
    const base = zoomAnimationY.target(zoomY);
    zoomToY(base - 2);
  }

  function advanceZoomAnimations(now: number) {
    const nextX = zoomAnimationX.advance(now);
    const nextY = zoomAnimationY.advance(now);
    if (nextX) {
      zoomX = nextX.value;
      scrollX = Math.max(0, zoomXAnchorTimeSec * zoomX);
    }
    if (nextY) {
      zoomY = nextY.value;
      const center = zoomYCenterFromTopFrom +
        (zoomYCenterFromTopTo - zoomYCenterFromTopFrom) * nextY.easedProgress;
      scrollY = calculateScrollYFromCenter(center, zoomY, height, TOTAL_PITCHES);
      if (!zoomAnimationY.active) zoomYCenterFromTopFrom = zoomYCenterFromTopTo;
    }
    if (nextX || nextY) {
      dirty = true;
    }
  }

  function fittedKeys(h: number) {
    const range = visiblePitchRange(renderTracks, MIN_PITCH, MAX_PITCH);
    return calculateFitKeyHeight(h, range, MIN_PITCH, MAX_PITCH);
  }

  export function fitKeyHeight(previous?: RollTrack[]) {
    const h = canvasContainer?.clientHeight;
    if (!h) return;
    if (previous) {
      // Check the destination so successive batches don't restart an ongoing fit.
      const zoom = zoomAnimationY.target(zoomY);
      const y = zoomAnimationY.active
        ? calculateScrollYFromCenter(zoomYCenterFromTopTo, zoom, h, TOTAL_PITCHES) : scrollY;
      if (isMiddlePanning || !addedNotesOutsideView(previous, renderTracks, zoom, y, h, MIN_PITCH, MAX_PITCH)) return;
    }
    const { targetZoom, targetCenterFromTop } = fittedKeys(h);
    zoomToY(targetZoom, targetCenterFromTop);
  }

  function updatePitchFit() {
    if (source.kind === 'preview') {
      const request = previewFit?.update(source.transport.versionId, renderTracks);
      if (request) fitKeyHeight(request === 'fit' ? undefined : request);
      return;
    }
    // Library records can arrive before the native MIDI notes.
    if (!source.fitPending || !renderTracks.some(track => track.notes.length)) return;

    source.onFit();
    zoomAnimationY.cancel();
    const { targetZoom, targetCenterFromTop } = fittedKeys(height);
    zoomY = targetZoom;
    scrollY = calculateScrollYFromCenter(targetCenterFromTop, zoomY, height, TOTAL_PITCHES);
    dirty = true;
  }

  // Note scrub preview tracking
  let scrubAuditionedPitches = new Set<number>();

  const NOTE_NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];
  const IS_BLACK_KEY = [false, true, false, true, false, false, true, false, true, false, true, false];

  function getNoteName(pitch: number): string {
    const octave = Math.floor(pitch / 12) - 1;
    const note = NOTE_NAMES[pitch % 12];
    return `${note}${octave}`;
  }

  function preserveVisibleRange(nextWidth: number, nextHeight: number) {
    const scale = rollResizeScale(width, height, nextWidth, nextHeight);
    zoomAnimationX.rescale(scale.x);
    zoomAnimationY.rescale(scale.y);
    zoomX *= scale.x;
    zoomY *= scale.y;
    scrollX *= scale.x;
    scrollY *= scale.y;
    // Following playback leaves a separate manual time offset for restoration.
    if (isLockedToPlayhead && lastViewport.x && scale.x !== 1) {
      rememberViewport({ x: lastViewport.x * scale.x, y: scrollY });
    }
  }

  function measureCanvas(bounds: DOMRectReadOnly) {
    const dpr = window.devicePixelRatio || 1;
    if (windowResizePending) {
      // Sample after all window resize listeners have updated the layout.
      windowLayout = sidebarLayout;
      windowResizePending = false;
    }
    // Keep the logical viewport separate from the padded, pixel-aligned bitmap.
    const { width: nextWidth, height: nextHeight } = bounds;
    if (nextWidth <= KEY_WIDTH || nextHeight <= 0) return false;
    if (width === nextWidth && height === nextHeight && pixelRatio === dpr) return false;
    if (windowLayout === sidebarLayout && active && viewportInitialized) {
      preserveVisibleRange(nextWidth, nextHeight);
    }
    width = nextWidth;
    height = nextHeight;
    pixelRatio = dpr;
    dirty = true;
    sizeDirty = true;
    return true;
  }

  function resizeCanvas(bounds: DOMRectReadOnly) {
    resizing = true;
    // ResizeObserver runs after animation callbacks. Paint the newly exposed
    // area before this frame is presented, keeping any playback frame queued.
    if (measureCanvas(bounds) && mounted && active && !document.hidden) {
      const time = document.timeline.currentTime;
      render(typeof time === 'number' ? time : performance.now());
    }
  }

  function onWindowResize() {
    resizing = true;
    windowResizePending = true;
    requestPaint();
  }

  function mountStrikeEffects(node: HTMLCanvasElement) {
    strikeEffects = new PianoStrikeEffects(node);
    sizeDirty = true;
    return { destroy() { strikeEffects = null; } };
  }

  function applyCanvasSize() {
    resizeRollLayer(ctx!, width, height, pixelRatio);
    resizeRollLayer(overlayCtx!, width, height, pixelRatio);
    strikeEffects?.resize(width, height, pixelRatio);
    sizeDirty = false;
  }

  function noteBounds(note: RollNote) {
    const w = Math.max(4, noteDuration(note) * zoomX);
    const h = Math.max(3, zoomY - 2);
    return {
      x: KEY_WIDTH + noteStart(note) * zoomX - scrollX,
      y: (MAX_PITCH - (note.pitch ?? note.noteNumber)) * zoomY - scrollY + 1,
      w, h,
      radius: Math.min(3, w / 2, h / 2),
    };
  }

  function drawNote(context: CanvasRenderingContext2D, note: RollNote, track: RollTrack, renderTime: number, bounds = noteBounds(note)) {
    const { x, y, h } = bounds;
    if (y + h < 0 || y > height) return;
    const growth = preview ? noteGrowth(note, frameTime, effectsEnabled ? animationStore.durationMs : 0) : 1;
    if (growth < 1) damage(x, bounds.w);
    const w = bounds.w * growth;
    if (w <= 0) return;
    const radius = Math.min(bounds.radius, w / 2);
    context.fillStyle = track.color;
    context.beginPath();
    context.roundRect(x, y, w, h, radius);
    context.fill();
    const start = noteStart(note);
    if (renderTime >= start && renderTime < start + noteDuration(note)) {
      context.save();
      context.strokeStyle = track.color;
      if (effectsEnabled && transport.isPlaying) {
        context.shadowColor = track.color;
        context.shadowBlur = 14;
      }
      context.lineWidth = 1;
      context.stroke();
      context.restore();
    }
    if (w > 32 && h > 11) {
      context.fillStyle = track.labelColor;
      context.font = '600 10px system-ui, sans-serif';
      context.fillText(getNoteName(note.pitch ?? note.noteNumber), x + 4, y + h - 4);
    }
  }

  function render(timestamp: number) {
    if (!ctx || !canvas || !canvasContainer) return;
    // All callbacks painting this frame receive the same timestamp, including the waveform.
    frameTime = timestamp;
    if (!active || width <= 0 || height <= 0 || document.hidden) {
      strikeEffects?.clear();
      return;
    }
    // Sample the clock before the idle guard. Returning to a view must not
    // leave its bitmap at an old position if a reactive invalidation was missed.
    const renderTime = transport.getAnimatedTime();
    if (renderTime !== renderedTime) dirty = true;
    if (!dirty && renderedTracks !== layeredTracks) {
      const additions = preview && !hoveredTarget ? appendedNotes(renderedTracks, layeredTracks) : null;
      if (!additions) dirty = true;
      else {
        for (const notes of additions) {
          for (const note of notes) {
            const { x, w, y, h } = noteBounds(note);
            if (y + h >= 0 && y <= height) damage(x, w);
            // Active colors on the pinned keyboard may also have changed.
            if (noteStart(note) <= renderTime && noteStart(note) + noteDuration(note) > renderTime) dirty = true;
          }
        }
        renderedTracks = layeredTracks;
      }
    }
    if (viewportInitialized) updatePitchFit();
    // Advance and paint in one callback, using the current time rather than an
    // RAF timestamp that may predate a wheel event or another frame callback.
    advanceZoomAnimations(performance.now());
    if (!preview || transport.isPlaying || zoomAnimationX.active || zoomAnimationY.active) requestPaint();
    if (sizeDirty) applyCanvasSize();
    if (!dirty && damagedLeft >= damagedRight) {
      if (overlayDirty) drawOverlay(renderTime);
      strikeEffects?.draw(performance.now());
      return;
    }
    const partial = !dirty && !hoveredTarget;
    const left = partial ? Math.max(KEY_WIDTH + 1, damagedLeft) : KEY_WIDTH;
    const right = partial ? Math.min(width, damagedRight) : width;
    damagedLeft = Infinity;
    damagedRight = -Infinity;
    if (partial) {
      ctx.save();
      ctx.beginPath();
      ctx.rect(left, 0, Math.max(0, right - left), height);
      ctx.clip();
    }
    dirty = false;
    renderedTime = renderTime;
    renderedTracks = layeredTracks;
    // Manual panning unlocks follow; locked scrubbing also uses the keyboard edge.
    if (isLockedToPlayhead && !isMiddlePanning && !isDraggingMarker) {
      // The keyboard edge is the strike line, including at the end of a song.
      scrollX = Math.max(0, renderTime * zoomX);
    }

    const tp = themeStore.themeProgress; // 0 = Dark, 1 = Light
    const accentColor = themeStore.accentColor || '#1db954';

    // Clear background
    const bgVal = Math.round(32 + (250 - 32) * tp);
    ctx.fillStyle = `rgb(${bgVal}, ${bgVal}, ${bgVal})`;
    ctx.fillRect(0, 0, width, height);

    const viewportW = width - KEY_WIDTH;

    // 1. Draw horizontal pitch rows
    const blackLaneAlpha = 0.22 - (0.22 - 0.05) * tp;
    const whiteLaneAlpha = 0.04 + (0.50 - 0.04) * tp;
    const dividerColor = tp > 0.5 ? 'rgba(0, 0, 0, 0.05)' : 'rgba(255, 255, 255, 0.05)';
    const octaveColor = tp > 0.5 ? 'rgba(0, 0, 0, 0.15)' : 'rgba(255, 255, 255, 0.15)';

    for (let p = MAX_PITCH; p >= MIN_PITCH; p--) {
      const y = (MAX_PITCH - p) * zoomY - scrollY;
      if (y + zoomY < 0 || y > height) continue;

      const isBlack = IS_BLACK_KEY[p % 12];
      ctx.fillStyle = isBlack
        ? `rgba(0, 0, 0, ${blackLaneAlpha.toFixed(3)})`
        : `rgba(255, 255, 255, ${whiteLaneAlpha.toFixed(3)})`;
      ctx.fillRect(KEY_WIDTH, y, viewportW, zoomY);

      // Pitch divider line
      ctx.strokeStyle = dividerColor;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(KEY_WIDTH, y);
      ctx.lineTo(width, y);
      ctx.stroke();

      // Octave separator line (C notes)
      if (p % 12 === 0) {
        ctx.strokeStyle = octaveColor;
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.moveTo(KEY_WIDTH, y);
        ctx.lineTo(width, y);
        ctx.stroke();
      }
    }

    // 2. Draw vertical time grid lines (measures and beats)
    const bpm = editor?.activeSong?.tempo || 120;
    const beatDuration = 60 / bpm;
    const measureDuration = beatDuration * 4;

    const startSec = Math.max(0, scrollX / zoomX);
    const endSec = (scrollX + viewportW) / zoomX;

    const firstMeasure = Math.floor(startSec / measureDuration);
    const lastMeasure = Math.ceil(endSec / measureDuration);
    const gridLineColor = tp > 0.5 ? 'rgba(0, 0, 0, 0.12)' : 'rgba(255, 255, 255, 0.12)';
    const gridTextColor = tp > 0.5 ? 'rgba(0, 0, 0, 0.35)' : 'rgba(255, 255, 255, 0.35)';
    const beatLineColor = tp > 0.5 ? 'rgba(0, 0, 0, 0.04)' : 'rgba(255, 255, 255, 0.04)';

    for (let m = firstMeasure; m <= lastMeasure; m++) {
      const measureTime = m * measureDuration;
      const x = KEY_WIDTH + (measureTime * zoomX) - scrollX;

      if (x >= KEY_WIDTH && x <= width) {
        // Measure line
        ctx.strokeStyle = gridLineColor;
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.moveTo(x, 0);
        ctx.lineTo(x, height);
        ctx.stroke();

        // Measure number
        ctx.fillStyle = gridTextColor;
        ctx.font = '10px Inter, system-ui, sans-serif';
        ctx.fillText(`${m + 1}`, x + 4, 14);
      }

      // Beat subdivisions
      for (let b = 1; b < 4; b++) {
        const beatTime = measureTime + b * beatDuration;
        const bx = KEY_WIDTH + (beatTime * zoomX) - scrollX;
        if (bx >= KEY_WIDTH && bx <= width) {
          ctx.strokeStyle = beatLineColor;
          ctx.lineWidth = 1;
          ctx.beginPath();
          ctx.moveTo(bx, 0);
          ctx.lineTo(bx, height);
          ctx.stroke();
        }
      }
    }

    // 3. Draw Key Change Marker Vertical Lines
    for (const { marker, time, selected: isSelected } of markers.lines) {
      const kx = markerX(marker, time);
      if (kx >= KEY_WIDTH && kx <= width) {
        const color = isSelected ? accentColor : '#f59e0b';

        // Dashed vertical marker line
        ctx.strokeStyle = color;
        ctx.lineWidth = isSelected ? 2.5 : 1.5;
        ctx.setLineDash([4, 4]);
        ctx.beginPath();
        ctx.moveTo(kx, 0);
        ctx.lineTo(kx, height);
        ctx.stroke();
        ctx.setLineDash([]);
      }
    }

    // 4. Draw Notes from all enabled tracks & determine active key colors
    const playing = transport.isPlaying && !transport.isScrubbing;
    keyWindow.update(renderTime, playing, source.kind === 'preview' ? source.transport.playbackSpeed : source.transport.enginePlaybackSpeed);
    const activePitchColors = new Map<number, string>();
    heldTrackIds.clear();
    const strikes = effectsEnabled ? new Map<number, PianoStrike>() : null;
    const strikeX = isLockedToPlayhead ? KEY_WIDTH : KEY_WIDTH + renderTime * zoomX - scrollX;

    ctx.save();
    ctx.beginPath();
    ctx.rect(KEY_WIDTH, 0, viewportW, height);
    ctx.clip();
    const hover = hoveredTarget;
    let hoverMask: Path2D | null = null;
    let hoverBounds: { x: number; y: number; w: number; h: number } | null = null;
    if (hover) {
      const progress = reducedMotion || animationStore.isOff ? 1
        : Math.min(1, (performance.now() - hoverStartedAt) / animationStore.durationMs);
      const gap = HOVER_GAP * (1 - Math.pow(1 - progress, 3));
      const { x, y, w, h, radius } = noteBounds(hover.note);
      // Cut only the other notes out of this space, preserving the lane/grid below.
      hoverBounds = { x: x - gap, y: y - gap, w: w + gap * 2, h: h + gap * 2 };
      hoverMask = new Path2D();
      hoverMask.rect(KEY_WIDTH, 0, viewportW, height);
      hoverMask.roundRect(hoverBounds.x, hoverBounds.y, hoverBounds.w, hoverBounds.h, radius + gap);
      if (progress < 1) dirty = true;
    }
    for (const track of layeredTracks) {
      if (track.muted) continue;
      for (const note of track.between(keyWindow.from, renderTime)) {
        if (!keyWindow.active(noteStart(note), noteDuration(note))) continue;
        const pitch = note.pitch ?? note.noteNumber;
        if (preview) heldTrackIds.add(track.index);
        activePitchColors.set(pitch, track.color);
        if (!strikes) continue;
        const y = (MAX_PITCH - pitch + 0.5) * zoomY - scrollY;
        if (y >= 0 && y <= height && strikeX >= KEY_WIDTH && strikeX <= width) {
          strikes.set(pitch, { id: `${track.index}:${note.id}`, x: strikeX, y, height: Math.max(2, zoomY - 2), color: track.color });
        }
      }
      for (const note of track.between(startSec + (left - KEY_WIDTH - 4) / zoomX, (scrollX + right - KEY_WIDTH) / zoomX)) {
        if (hover?.track === track && hover.note === note) continue;
        const bounds = noteBounds(note);
        // A complex clip on every note becomes expensive in a zoomed-out roll.
        // Only notes touching the hover gap need it (including active-note glow).
        const padding = renderTime >= noteStart(note) && renderTime < noteStart(note) + noteDuration(note) ? 16 : 0;
        if (hoverBounds && hoverMask &&
            bounds.x - padding <= hoverBounds.x + hoverBounds.w && bounds.x + bounds.w + padding >= hoverBounds.x &&
            bounds.y - padding <= hoverBounds.y + hoverBounds.h && bounds.y + bounds.h + padding >= hoverBounds.y) {
          ctx.save();
          ctx.clip(hoverMask, 'evenodd');
          drawNote(ctx, note, track, renderTime, bounds);
          ctx.restore();
        } else {
          drawNote(ctx, note, track, renderTime, bounds);
        }
      }
    }
    preview?.updateActiveTracks(heldTrackIds);
    // Draw the hovered note last, including above overlaps within its own track.
    if (hover) drawNote(ctx, hover.note, hover.track, renderTime);
    ctx.restore();

    // 5. Draw Piano Keyboard on Left Margin (Pinned)
    const blackCapW = KEY_WIDTH * 0.62;
    const extW = KEY_WIDTH - blackCapW;
    const fontSize = Math.min(10, Math.max(7.5, zoomY * 0.65));

    const whiteKeyVal = Math.round(240 + (255 - 240) * tp);
    const whiteKeyBg = `rgb(${whiteKeyVal}, ${whiteKeyVal}, ${whiteKeyVal})`;
    const blackCapR = Math.round(26 + (39 - 26) * tp);
    const blackCapG = Math.round(26 + (39 - 26) * tp);
    const blackCapB = Math.round(30 + (42 - 30) * tp);
    const blackCapBg = `rgb(${blackCapR}, ${blackCapG}, ${blackCapB})`;
    const blackExtR = Math.round(42 + (74 - 42) * tp);
    const blackExtG = Math.round(42 + (74 - 42) * tp);
    const blackExtB = Math.round(48 + (80 - 48) * tp);
    const blackExtBg = `rgb(${blackExtR}, ${blackExtG}, ${blackExtB})`;
    // Black keys are always dark in both themes, so their text remains light
    const blackKeyTextColor = 'rgba(215, 215, 220, 0.75)';

    for (let p = MAX_PITCH; p >= MIN_PITCH; p--) {
      const y = (MAX_PITCH - p) * zoomY - scrollY;
      if (y + zoomY < 0 || y > height) continue;

      const pitchClass = p % 12;
      const isBlack = IS_BLACK_KEY[pitchClass];
      const activeColor = activePitchColors.get(p);
      const isKeyActive = activeColor !== undefined;
      const label = getNoteName(p);

      if (isKeyActive) {
        ctx.fillStyle = activeColor;
        ctx.fillRect(0, y, KEY_WIDTH, zoomY);

        ctx.strokeStyle = 'rgba(128, 128, 128, 0.25)';
        ctx.lineWidth = 1;
        ctx.strokeRect(0, y, KEY_WIDTH, zoomY);

        if (!isBlack || zoomY >= 11) {
          ctx.fillStyle = getNoteTextColor(activeColor);
          ctx.font = `600 ${fontSize}px Inter, system-ui, sans-serif`;
          const textMetrics = ctx.measureText(label);
          const textX = Math.max(4, KEY_WIDTH - textMetrics.width - 4);
          const textY = y + (zoomY + fontSize) / 2 - 1.5;
          ctx.fillText(label, textX, textY);
        }
      } else if (isBlack) {
        ctx.fillStyle = blackCapBg;
        ctx.fillRect(0, y, blackCapW, zoomY);

        ctx.fillStyle = blackExtBg;
        ctx.fillRect(blackCapW, y, extW, zoomY);

        ctx.strokeStyle = 'rgba(128, 128, 128, 0.16)';
        ctx.lineWidth = 1;
        ctx.strokeRect(0, y, blackCapW, zoomY);
        ctx.strokeRect(blackCapW, y, extW, zoomY);

        if (zoomY >= 11) {
          ctx.fillStyle = blackKeyTextColor;
          ctx.font = `${fontSize}px Inter, system-ui, sans-serif`;
          const textMetrics = ctx.measureText(label);
          const textX = Math.max(blackCapW + 2, KEY_WIDTH - textMetrics.width - 4);
          const textY = y + (zoomY + fontSize) / 2 - 1.5;
          ctx.fillText(label, textX, textY);
        }
      } else {
        ctx.fillStyle = whiteKeyBg;
        ctx.fillRect(0, y, KEY_WIDTH, zoomY);

        ctx.strokeStyle = 'rgba(128, 128, 128, 0.16)';
        ctx.lineWidth = 1;
        ctx.strokeRect(0, y, KEY_WIDTH, zoomY);

        if (pitchClass === 0 || zoomY >= 11) {
          ctx.fillStyle = 'rgba(20, 20, 20, 0.75)';
          ctx.font = `${fontSize}px Inter, system-ui, sans-serif`;
          const textMetrics = ctx.measureText(label);
          const textX = Math.max(4, KEY_WIDTH - textMetrics.width - 4);
          const textY = y + (zoomY + fontSize) / 2 - 1.5;
          ctx.fillText(label, textX, textY);
        }
      }
    }

    // 1px keyboard separator border
    const sepAlpha = 0.4 - (0.4 - 0.15) * tp;
    ctx.strokeStyle = `rgba(0, 0, 0, ${sepAlpha.toFixed(3)})`;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(KEY_WIDTH + 0.5, 0);
    ctx.lineTo(KEY_WIDTH + 0.5, height);
    ctx.stroke();

    if (strikes) {
      strikeEffects?.update([...strikes.values()], renderTime, playing, tp > 0.5);
      strikeEffects?.draw(performance.now());
    }

    if (partial) ctx.restore();
    if (!partial || overlayDirty) drawOverlay(renderTime);
    if (dirty || damagedLeft < damagedRight) requestPaint();
  }

  // Cursor movement must not repaint thousands of notes just to move a guide.
  // Keep the playhead and marker badges here too, preserving their paint order.
  function drawOverlay(renderTime: number) {
    const ctx = overlayCtx;
    if (!ctx) return;
    overlayDirty = false;
    ctx.clearRect(0, 0, width, height);
    const tp = themeStore.themeProgress;
    const accentColor = themeStore.accentColor || '#1db954';

    const through = preview?.confirmedSeconds;
    if (through != null && through > 0 && through < transport.durationSeconds) {
      const edge = KEY_WIDTH + through * zoomX - scrollX;
      if (edge > KEY_WIDTH && edge < width) {
        ctx.save();
        ctx.strokeStyle = accentColor;
        ctx.globalAlpha = 0.65;
        ctx.setLineDash([4, 4]);
        ctx.beginPath();
        ctx.moveTo(edge, 0);
        ctx.lineTo(edge, height);
        ctx.stroke();
        ctx.restore();
      }
    }

    // 5.5 Draw Hover Guide Line & Timestamp Pill (theme-dependent, linked with TimelineScrubber)
    const isDark = tp < 0.5;
    if (hoverTime !== null && hoverTime >= 0 && !isDraggingPlayhead && !isMiddlePanning) {
      const hoverX = KEY_WIDTH + (hoverTime * zoomX) - scrollX;
      if (hoverX >= KEY_WIDTH && hoverX <= width) {
        // Vertical dashed guide line
        ctx.strokeStyle = isDark ? 'rgba(255, 255, 255, 0.45)' : 'rgba(0, 0, 0, 0.45)';
        ctx.lineWidth = 1;
        ctx.setLineDash([3, 3]);
        ctx.beginPath();
        ctx.moveTo(hoverX, 0);
        ctx.lineTo(hoverX, height);
        ctx.stroke();
        ctx.setLineDash([]);

        // Small timestamp pill at bottom (matching WPF PianoRollHoverOverlay)
        const timeStr = formatHoverTime(hoverTime);
        ctx.font = '500 10px Inter, system-ui, sans-serif';
        const tm = ctx.measureText(timeStr);
        const pillW = Math.round(tm.width + 12);
        const pillH = 18;
        const pillX = Math.round(Math.max(KEY_WIDTH + 4, Math.min(width - pillW - 4, hoverX - pillW / 2)));
        const pillY = Math.round(height - pillH - 6);

        ctx.fillStyle = isDark ? 'rgba(24, 24, 28, 0.92)' : 'rgba(250, 250, 252, 0.94)';
        ctx.beginPath();
        ctx.roundRect(pillX, pillY, pillW, pillH, 4);
        ctx.fill();

        ctx.strokeStyle = isDark ? 'rgba(255, 255, 255, 0.22)' : 'rgba(0, 0, 0, 0.18)';
        ctx.lineWidth = 1;
        ctx.stroke();

        ctx.fillStyle = isDark ? '#ffffff' : '#111111';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        ctx.fillText(timeStr, pillX + pillW / 2, pillY + pillH / 2);
        ctx.textAlign = 'start';
        ctx.textBaseline = 'alphabetic';
      }
    }

    // 6. Draw Playhead (theme-dependent: White in dark mode, Black in light mode matching WPF)
    const playheadX = KEY_WIDTH + (renderTime * zoomX) - scrollX;
    // Share the exact pixel drawn this frame, relative to the time axis.
    onPlayheadPosition?.(isLockedToPlayhead ? 0 : playheadX - KEY_WIDTH);
    if (!isLockedToPlayhead && playheadX >= KEY_WIDTH && playheadX <= width) {
      const playheadR = Math.round(255 - 231 * tp);
      const playheadG = Math.round(255 - 231 * tp);
      const playheadB = Math.round(255 - 227 * tp);
      const playheadColor = `rgb(${playheadR}, ${playheadG}, ${playheadB})`;

      ctx.strokeStyle = playheadColor;
      ctx.lineWidth = 1.8;
      ctx.beginPath();
      ctx.moveTo(playheadX, 0);
      ctx.lineTo(playheadX, height);
      ctx.stroke();

      ctx.fillStyle = playheadColor;
      ctx.beginPath();
      ctx.moveTo(playheadX - 6, 0);
      ctx.lineTo(playheadX + 6, 0);
      ctx.lineTo(playheadX, 10);
      ctx.closePath();
      ctx.fill();
    }

    // 7. Draw Marker Top Badges (Always on top of notes, grid, keyboard, and playhead)
    for (const { marker, time, selected: isSelected, label: badgeText } of markers.badges) {
      const kx = markerX(marker, time);
      if (kx >= KEY_WIDTH - 20 && kx <= width + 20) {
        const color = isSelected ? accentColor : '#f59e0b';

        // Top marker badge
        ctx.font = 'bold 9.5px Inter, system-ui, sans-serif';
        const tm = ctx.measureText(badgeText);
        const bw = tm.width + 10;
        const bh = 15;
        const bx = Math.max(KEY_WIDTH + 2, Math.min(width - bw - 2, kx - bw / 2));

        ctx.fillStyle = color;
        ctx.fillRect(bx, 1, bw, bh);
        ctx.fillStyle = '#000000';
        ctx.textAlign = 'center';
        ctx.fillText(badgeText, bx + bw / 2, 12);
        ctx.textAlign = 'start';
      }
    }

  }

  function auditionScrubNotes(currentSec: number) {
    if (source.kind !== 'song') return;
    const activePitches = new Set<number>();
    for (const track of renderTracks) {
      if (track.muted) continue;
      for (const note of track.between(currentSec, currentSec)) {
        const pitch = note.pitch ?? note.noteNumber;
        activePitches.add(pitch);
        if (!scrubAuditionedPitches.has(pitch)) {
          scrubAuditionedPitches.add(pitch);
          source.audition(pitch);
        }
      }
    }

    for (const p of scrubAuditionedPitches) {
      if (!activePitches.has(p)) {
        scrubAuditionedPitches.delete(p);
      }
    }
  }

  function handleWheel(e: WheelEvent) {
    e.preventDefault();
    if (!canvas) return;
    hoveredTarget = null;
    markerHover?.hide();

    if (e.ctrlKey && !e.shiftKey) {
      // Horizontal Zoom X (Left anchored)
      const factor = e.deltaY < 0 ? 1.18 : 0.82;
      const base = zoomAnimationX.target(zoomX);
      zoomToX(base * factor);
    } else if (e.altKey || (e.shiftKey && e.ctrlKey)) {
      // Vertical Zoom Y (Middle anchored)
      const delta = e.deltaY < 0 ? 2 : -2;
      const base = zoomAnimationY.target(zoomY);
      zoomToY(base + delta);
    } else if (e.shiftKey) {
      // Horizontal Scroll X
      cancelZoomAnimations();
      isLockedToPlayhead = false;
      scrollX = Math.max(0, scrollX + e.deltaY);
    } else {
      // Vertical Scroll Y
      cancelZoomAnimations();
      const maxScrollY = Math.max(0, TOTAL_PITCHES * zoomY - (canvasContainer?.clientHeight || 400));
      scrollY = Math.max(0, Math.min(maxScrollY, scrollY + e.deltaY));
    }
  }

  function handleMouseDown(e: MouseEvent) {
    if (!canvasContainer) return;
    hoveredTarget = null;
    const rect = canvasContainer.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const y = e.clientY - rect.top;

    // 1. Middle mouse button OR Space/Alt held with left click => 2D Panning
    if (e.button === 1 || (e.button === 0 && (isSpacePressed || e.altKey))) {
      e.preventDefault();
      cancelZoomAnimations();
      isMiddlePanning = true;
      isLockedToPlayhead = false;
      panStartX = e.clientX;
      panStartY = e.clientY;
      initialScrollX = scrollX;
      initialScrollY = scrollY;
      return;
    }

    // Any mouse click dismisses the marker popup immediately
    markerHover?.hide();

    // 2. Left click on canvas
    if (e.button === 0 && x >= KEY_WIDTH) {
      // Check if user clicked on or near a marker line or badge
      const hit = markerAt(markers, 'roll', x, y, markerX);
      if (hit) {
        const marker = hit.marker;

        // Prepare marker click / drag detection
        isPointerDownMarker = true;
        isDraggingMarker = false;
        hasMarkerMoved = false;
        isPointerDownMarkerBadge = hit.isBadge;
        draggedMarker = marker;
        dragStartMouseX = e.clientX;
        dragStartTimeMs = marker.timeMs ?? Math.round(markerTime(marker) * 1000);
        return;
      }

      // Otherwise playhead click / scrub
      playheadScrubScrollX = scrollX;
      transport.beginScrub();
      isPointerDownPlayhead = true;
      isDraggingPlayhead = false;
      startPlayheadMouseX = e.clientX;
      startPlayheadMouseY = e.clientY;
      scrubAuditionedPitches.clear();
      updatePlayheadFromMouse(x, false);
    }
  }

  function handleMouseMove(e: MouseEvent) {
    if (!canvasContainer) return;
    const rect = canvasContainer.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const y = e.clientY - rect.top;

    if (isMiddlePanning) {
      markerHover?.hide();
      hoverTime = null;
      const dx = e.clientX - panStartX;
      const dy = e.clientY - panStartY;
      scrollX = Math.max(0, initialScrollX - dx);
      const maxScrollY = Math.max(0, TOTAL_PITCHES * zoomY - (canvasContainer?.clientHeight || 400));
      scrollY = Math.max(0, Math.min(maxScrollY, initialScrollY - dy));
      return;
    }

    if (isPointerDownMarker && draggedMarker) {
      markerHover?.hide();
      if (!isDraggingMarker) {
        const dx = Math.abs(e.clientX - dragStartMouseX);
        if (dx >= 5) {
          isDraggingMarker = true;
          dragCurrentTimeMs = dragStartTimeMs;
          editor?.selectMarker(draggedMarker);
        }
      }

      if (isDraggingMarker) {
        hoverTime = null;
        const dx = e.clientX - dragStartMouseX;
        const dxSec = dx / zoomX;
        const totalDur = transport.durationSeconds || 120;
        const rawMs = Math.max(0, Math.min(totalDur * 1000, dragStartTimeMs + dxSec * 1000));
        // Snap to 10ms intervals
        const snappedMs = Math.round(rawMs / 10) * 10;
        if (dragCurrentTimeMs !== snappedMs) {
          dragCurrentTimeMs = snappedMs;
          if (snappedMs !== dragStartTimeMs) {
            hasMarkerMoved = true;
          }
          dirty = true;
        }

        return;
      }
    }

    if (isPointerDownPlayhead && !isDraggingPlayhead) {
      const dist = Math.hypot(e.clientX - startPlayheadMouseX, e.clientY - startPlayheadMouseY);
      if (dist >= 4) {
        isDraggingPlayhead = true;
      }
    }

    if (isDraggingPlayhead) {
      markerHover?.hide();
      hoverTime = null;
      updatePlayheadFromMouse(x, true);
      auditionScrubNotes(transport.currentTimeSeconds);
    } else {
      if (x >= KEY_WIDTH && x <= rect.width && y >= 0 && y <= rect.height) {
        const totalDur = transport.durationSeconds || 120;
        const targetX = x - KEY_WIDTH + scrollX;
        hoverTime = Math.max(0, Math.min(totalDur, targetX / zoomX));
      } else {
        hoverTime = null;
      }
      const hit = markerAt(markers, 'roll', x, y, markerX);
      hoveredMarker = hit?.marker ?? null;
      if (!isPointerDownMarker && !isPointerDownPlayhead) {
        markerHover?.hover(hit?.isBadge ? hit.marker : null);
      }
      detectNoteHover(x, y);
    }
  }

  function handleWindowMouseMove(e: MouseEvent) {
    if (canvasContainer?.contains(e.target as Node)) return;
    if (isPointerDownPlayhead || isMiddlePanning || isDraggingMarker || isPointerDownMarker) handleMouseMove(e);
  }

  function handleMouseUp() {
    if (isPointerDownMarker && draggedMarker) {
      if (!isDraggingMarker) {
        // Pure click: toggle selection and only seek if NOT clicked on top badge
        const isSelected = editor?.toggleMarker(draggedMarker);
        if (isSelected && !isPointerDownMarkerBadge) {
          transport.seek(markerTime(draggedMarker));
        }
      } else if (source.kind === 'song' && hasMarkerMoved && dragCurrentTimeMs !== null) {
        source.moveMarker(draggedMarker, dragCurrentTimeMs);
      }
    }
    isPointerDownMarker = false;
    isPointerDownMarkerBadge = false;
    isDraggingMarker = false;
    hasMarkerMoved = false;
    draggedMarker = null;
    dragCurrentTimeMs = null;

    isMiddlePanning = false;
    if (isPointerDownPlayhead) transport.endScrub();
    isPointerDownPlayhead = false;
    isDraggingPlayhead = false;
    dirty = true;
    scrubAuditionedPitches.clear();
  }

  function handleDblClick(e: MouseEvent) {
    if (!editor || !canvasContainer) return;
    const rect = canvasContainer.getBoundingClientRect();
    const x = e.clientX - rect.left;
    if (x >= KEY_WIDTH) {
      const targetSec = Math.max(0, (x - KEY_WIDTH + scrollX) / zoomX);
      editor.addKeyMarker(targetSec);
    }
  }

  function updatePlayheadFromMouse(canvasX: number, immediate = false) {
    // Keep the drag's time mapping stable while the locked viewport moves.
    const originX = isPointerDownPlayhead ? playheadScrubScrollX : scrollX;
    const targetX = canvasX - KEY_WIDTH + originX;
    const targetSec = Math.max(0, targetX / zoomX);
    seekRoll(source, targetSec, immediate);
  }

  function detectNoteHover(canvasX: number, canvasY: number) {
    if (canvasX < KEY_WIDTH || canvasX > width || canvasY < 0 || canvasY > height) {
      hoveredTarget = null;
      return;
    }

    const time = (canvasX - KEY_WIDTH + scrollX) / zoomX;
    for (const track of [...layeredTracks].reverse()) {
      if (track.muted) continue;
      let hit: RollNote | null = null;
      for (const note of track.between(time - 4 / zoomX, time)) {
        const { x, y, w, h } = noteBounds(note);
        if (canvasX >= x && canvasX <= x + w && canvasY >= y && canvasY <= y + h) {
          hit = note;
        }
      }
      // The last matching note is the one painted on top within this track.
      if (hit) {
        if (hoveredTarget?.note !== hit || hoveredTarget.track !== track) {
          hoverStartedAt = performance.now();
          hoveredTarget = { note: hit, track };
        }
        tooltipPos = { x: canvasX + 10, y: canvasY - 10 };
        return;
      }
    }
    hoveredTarget = null;
  }


  function handleGlobalKeyDown(e: KeyboardEvent) {
    if (!active || uiStore.activeDialog ||
        uiStore.gameSelectorOpen || settingsStore.hotkeysSuspended || e.isComposing) return;

    // Space can still start a grab after the app has handled play/pause.
    if (e.code === 'Space') {
      if (!document.hasFocus() || controlUsesKey(document.activeElement, e.key)) return;
      isSpacePressed = true;
    }
    const settings = settingsStore.settings;
    const action = settings.inAppHotkeysEnabled && matchViewHotkey(e, settings.pianoRollHotkeys);
    if (e.code === 'Space') e.preventDefault();
    if (!action) return;

    switch (action) {
      case 'RollZoomInX': zoomInX(); break;
      case 'RollZoomOutX': zoomOutX(); break;
      case 'RollResetZoomX': resetZoomX(); break;
      case 'RollZoomInY': zoomInY(); break;
      case 'RollZoomOutY': zoomOutY(); break;
      case 'RollFitHeight': fitKeyHeight(); break;
      case 'RollSeekBack':
      case 'RollSeekBackFast':
        transport.seek(Math.max(0, transport.currentTimeSeconds - (action === 'RollSeekBack' ? 1 : 5)));
        break;
      case 'RollSeekForward':
      case 'RollSeekForwardFast':
        transport.seek(Math.min(transport.durationSeconds, transport.currentTimeSeconds + (action === 'RollSeekForward' ? 1 : 5)));
        break;
      case 'RollScrollUp':
      case 'RollScrollDown': {
        cancelZoomAnimations();
        const max = Math.max(0, TOTAL_PITCHES * zoomY - (canvasContainer?.clientHeight || 400));
        const delta = action === 'RollScrollUp' ? -32 : 32;
        scrollY = Math.max(0, Math.min(max, scrollY + delta));
        break;
      }
      case 'RollStart':
        cancelZoomAnimations();
        transport.seek(0);
        scrollX = 0;
        break;
      case 'RollEnd':
        transport.seek(transport.durationSeconds);
        break;
      case 'RollPreviousMarker':
      case 'RollNextMarker':
        if (!editor) return;
        editor.navigateMarker(action === 'RollPreviousMarker' ? 'prev' : 'next');
        break;
      case 'RollDeleteMarker':
        if (!editor?.selectedMarkerId) return;
        if (!e.repeat) editor.deleteSelectedMarker();
        break;
      default: return;
    }
    e.preventDefault();
  }

  function handleGlobalKeyUp(e: KeyboardEvent) {
    if (e.code === 'Space') {
      isSpacePressed = false;
    }
  }

  let resizeObserver: ResizeObserver | null = null;

  onMount(() => {
    ctx = canvas.getContext('2d');
    overlayCtx = overlayCanvas.getContext('2d');
    motionQuery = window.matchMedia('(prefers-reduced-motion: reduce)');
    handleMotionChange();
    motionQuery.addEventListener('change', handleMotionChange);
    measureCanvas(canvasContainer.getBoundingClientRect());

    if (typeof ResizeObserver !== 'undefined' && canvasContainer) {
      resizeObserver = new ResizeObserver(([entry]) => resizeCanvas(entry.contentRect));
      resizeObserver.observe(canvasContainer);
    }

    window.addEventListener('resize', onWindowResize);
    window.addEventListener('mouseup', handleMouseUp);
    window.addEventListener('mousemove', handleWindowMouseMove);
    window.addEventListener('blur', handleMouseUp);
    window.addEventListener('keydown', handleGlobalKeyDown);
    window.addEventListener('keyup', handleGlobalKeyUp);
    document.addEventListener('visibilitychange', visibilityChanged);

    // Initial center around pitch 60
    const initialCenterPitch = 60;
    const containerH = canvasContainer.clientHeight || 400;
    scrollY = Math.max(0, (MAX_PITCH - initialCenterPitch) * zoomY - containerH / 2);
    zoomYCenterFromTopTo = MAX_PITCH - initialCenterPitch + 0.5;
    zoomYCenterFromTopFrom = zoomYCenterFromTopTo;
    mounted = true;
    requestPaint();
  });

  onDestroy(() => {
    mounted = false;
    preview?.activeTrackIds.clear();
    document.removeEventListener('visibilitychange', visibilityChanged);
    cancelZoomAnimations();
    motionQuery?.removeEventListener('change', handleMotionChange);
    if (animFrameId) cancelAnimationFrame(animFrameId);
    if (resizeObserver) {
      resizeObserver.disconnect();
      resizeObserver = null;
    }
    window.removeEventListener('resize', onWindowResize);
    handleMouseUp();
    window.removeEventListener('mouseup', handleMouseUp);
    window.removeEventListener('mousemove', handleWindowMouseMove);
    window.removeEventListener('blur', handleMouseUp);
    window.removeEventListener('keydown', handleGlobalKeyDown);
    window.removeEventListener('keyup', handleGlobalKeyUp);
  });
</script>

<!-- Pointer handlers hit-test the canvas; keyboard shortcuts are registered on window. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  class={['canvas-container', {
    'is-panning': isMiddlePanning,
    'is-space-grab': isSpacePressed && !isMiddlePanning,
    'is-marker-hover': hoveredMarker !== null || isDraggingMarker,
    'is-marker-dragging': isDraggingMarker
  }]}
  bind:this={canvasContainer}
  onwheel={handleWheel}
  onmousedown={handleMouseDown}
  onmousemove={handleMouseMove}
  onmouseup={handleMouseUp}
  ondblclick={handleDblClick}
  onmouseleave={() => {
    hoveredTarget = null;
    hoveredMarker = null;
    hoverTime = null;
    markerHover?.hover(null);
  }}
  role="region"
  aria-label="Piano Roll Interactive Editor"
>
  <canvas bind:this={canvas} class="roll-canvas"></canvas>
  <canvas bind:this={overlayCanvas} class="overlay-canvas" aria-hidden="true"></canvas>
  {#if effectsEnabled}
    <canvas {@attach fromAction(mountStrikeEffects)} class="strike-canvas" aria-hidden="true"></canvas>
  {/if}

  {#if hoveredNote}
    <div
      class="note-tooltip"
      style="transform: translate3d({tooltipPos.x}px, {tooltipPos.y}px, 0);"
    >
      <div class="tip-pitch">{getNoteName(hoveredNote.pitch ?? hoveredNote.noteNumber)} (MIDI {hoveredNote.pitch ?? hoveredNote.noteNumber})</div>
      <div class="tip-detail tip-duration">
        <span>Start: {noteStart(hoveredNote).toFixed(3)}s | Dur: {(hoveredNote.rawDuration ?? noteDuration(hoveredNote)).toFixed(3)}s</span>
        {#if hoveredNote.tapDurationMs !== undefined}
          <FluentIcon name="ChevronRight" size={10} />
          <span>{hoveredNote.tapDurationMs}ms</span>
        {/if}
      </div>
      <div class="tip-detail">Vel: {hoveredNote.velocity ?? 80}</div>
    </div>
  {/if}

  {#if editor}
    <MarkerHover bind:this={markerHover} {editor} getX={popupX} placement="below" />
  {/if}
</div>

<style>
  .canvas-container {
    width: 100%;
    min-height: 0;
    position: relative;
    overflow: hidden;
    user-select: none;
    cursor: crosshair;
    flex: 1 1 0;
    outline: none;
  }

  .canvas-container.is-panning {
    cursor: grabbing !important;
  }

  .canvas-container.is-space-grab {
    cursor: grab !important;
  }

  .canvas-container.is-marker-hover {
    cursor: pointer !important;
  }

  .canvas-container.is-marker-dragging {
    cursor: ew-resize !important;
  }

  .canvas-container > canvas {
    position: absolute;
    top: 0;
    left: 0;
  }

  .strike-canvas, .overlay-canvas {
    pointer-events: none;
  }

  .note-tooltip {
    position: absolute;
    left: 0;
    top: 0;
    will-change: transform;
    pointer-events: none;
    background: var(--bg-card, #27272a);
    border: none;
    border-radius: var(--radius-sm);
    box-shadow: var(--shadow-xl);
    padding: 6px 10px;
    z-index: 10;
    white-space: nowrap;
    animation: tip-in var(--anim-fast, 0.1s) ease;
  }

  .tip-pitch {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--accent);
  }

  .tip-detail {
    font-size: 10.5px;
    color: var(--text-secondary);
    margin-top: 1px;
  }

  .tip-duration { display: flex; align-items: center; gap: 3px; }

  @keyframes tip-in {
    from { opacity: 0; translate: 0 4px; }
    to { opacity: 1; translate: 0 0; }
  }
</style>
