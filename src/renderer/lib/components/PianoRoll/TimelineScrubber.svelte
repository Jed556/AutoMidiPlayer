<script lang="ts">
  import { DEFAULT_UI_PREFERENCES } from '../../../../shared/defaults/settings';
  import { onMount, onDestroy } from 'svelte';
  import { prefersReducedMotion } from 'svelte/motion';
  import { animationStore } from '../../state/animationStore.svelte';
  import type PianoRollCanvas from './PianoRollCanvas.svelte';
  import { settingsStore } from '../../state/settingsStore.svelte';
  import { viewHotkeyTitle } from '../../utils/inAppHotkeys';
  import { seekRoll, type RollSource } from './rollSource';
  import { themeStore } from '../../state/themeStore.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import { t } from '../../i18n';
  import { TimelineReveal } from './timelineReveal';
  import { TimelineNoteWidth } from './rollLayout';
  import { appendedNotes, noteStart, noteDuration, type RollTrack } from '../../utils/noteIndex';
  import type { KeyChangeMarker } from '$shared/types/midi';
  import MarkerHover from './MarkerHover.svelte';
  import { markerAt, markerTime, type MarkerLayout } from './markerLayout';

  interface Props {
    source: RollSource;
    markers: MarkerLayout;
    active: boolean;
    animateNotes?: boolean;
    renderTracks: RollTrack[];
    scrollX: number;
    zoomX: number;
    viewportWidth: number;
    onScroll: (x: number) => void;
    controls: Pick<ReturnType<typeof PianoRollCanvas>, 'zoomInX' | 'zoomOutX' | 'resetZoomX' | 'zoomInY' | 'zoomOutY' | 'fitKeyHeight'> | undefined;
    hoverTime?: number | null;
    isLockedToPlayhead?: boolean;
  }

  let {
    source,
    markers,
    active,
    animateNotes = false,
    renderTracks,
    scrollX = 0,
    zoomX = DEFAULT_UI_PREFERENCES.studio.zoomX,
    viewportWidth = 800,
    onScroll,
    controls,
    hoverTime = $bindable(null),
    isLockedToPlayhead = $bindable(DEFAULT_UI_PREFERENCES.studio.isLockedToPlayhead)
  }: Props = $props();

  const transport = $derived(source.transport);
  const preview = $derived(source.kind === 'preview' ? source.transport : undefined);
  const editor = $derived(source.kind === 'song' ? source.transport : undefined);

  let scrubberCanvas = $state<HTMLCanvasElement>();
  let scrubberContainer = $state<HTMLDivElement>();
  let canvasWrap = $state<HTMLDivElement>();
  let ctx: CanvasRenderingContext2D | null = null;
  let animId = 0;

  function requestPaint() {
    if (!ctx || animId || document.hidden || !active) return;
    animId = requestAnimationFrame(renderMiniMap);
  }

  function visibilityChanged() {
    if (document.hidden) {
      cancelAnimationFrame(animId);
      animId = 0;
    } else {
      dirty = true;
      requestPaint();
    }
  }

  const SCRUBBER_HEIGHT = 44;

  let isDraggingScrubber = $state(false);
  let isPointerDownScrubber = false;
  let isPointerDownViewport = false;
  let startMouseX = 0;
  let startMouseY = 0;
  let downCanvasX = 0;
  let isDraggingViewport = $state(false);
  let viewportDragOffset = $state(0);

  let markerHover = $state<ReturnType<typeof MarkerHover>>();

  function popupX(marker: KeyChangeMarker) {
    const w = canvasWrap?.clientWidth || 800;
    const x = (canvasWrap?.offsetLeft || 10) + markerTime(marker) / getTotalDuration() * w;
    return Math.max(48, Math.min((scrubberContainer?.clientWidth || 800) - 48, x));
  }

  let dirty = true;
  let renderedTime = NaN;
  let notesDirty = true;
  let noteLayer: HTMLCanvasElement;
  const reveal = new TimelineReveal();
  const revealDuration = $derived(preview && !prefersReducedMotion.current && !settingsStore.settings.reducePianoRollEffects
    ? animationStore.durationMs : 0);
  let revealVersion: string | undefined;
  let cachedTracks: RollTrack[] | undefined;
  let cachedDuration = 0;
  let width = 0;
  let height = 0;
  let pixelRatio = 1;
  let sizeDirty = false;
  const noteSize = new TimelineNoteWidth(() => {
    cachedTracks = undefined;
    notesDirty = true;
    sizeDirty = true;
    dirty = true;
    requestPaint();
  });
  $effect(() => {
    renderTracks; transport.durationSeconds;
    notesDirty = true;
    dirty = true;
    requestPaint();
  });
  $effect(() => {
    active;
    scrollX; zoomX; viewportWidth; hoverTime;
    themeStore.themeProgress; themeStore.accentColor;
    transport.currentTimeSeconds; markers;
    if (!revealDuration) reveal.finish();
    transport.isPlaying;
    dirty = true;
    requestPaint();
  });

  function getTotalDuration(): number {
    return Math.max(1, transport.durationSeconds);
  }

  function renderMiniMap(now: number) {
    animId = 0;
    if (!ctx || !scrubberCanvas || !canvasWrap || document.hidden || !active) return;
    if (!preview || transport.isPlaying) requestPaint();
    const renderTime = transport.getAnimatedTime(isDraggingScrubber);
    if (renderTime !== renderedTime) dirty = true;
    // Timing projections replace the index even when the source MIDI is unchanged.
    // Check the cache identity before the dirty guard so threshold edits repaint it.
    if (cachedTracks !== renderTracks || cachedDuration !== getTotalDuration()) {
      notesDirty = true;
      dirty = true;
    }
    if (!dirty || width <= 0 || height <= 0) return;
    if (sizeDirty) applyCanvasSize();
    dirty = false;
    renderedTime = renderTime;
    const w = width;
    const h = height;

    const song = transport.activeSong;
    const tp = themeStore.themeProgress; // 0 = dark, 1 = light
    const isDark = tp < 0.5;

    // Background
    const bgVal = Math.round(26 + (244 - 26) * tp);
    ctx.fillStyle = `rgb(${bgVal}, ${bgVal}, ${bgVal})`;
    ctx.fillRect(0, 0, w, h);

    const totalDur = getTotalDuration();

    if (song) {
      if (notesDirty) {
        const layer = noteLayer.getContext('2d')!;
        // New notes must land in the same time coordinates as the cached ones.
        const noteWidth = noteSize.width;
        const additions = preview && cachedDuration === totalDur ? appendedNotes(cachedTracks, renderTracks) : null;
        if (!additions) layer.clearRect(0, 0, noteWidth, h);
        let first = noteWidth, end = 0;
        for (const [i, track] of renderTracks.entries()) {
          if (track.muted) continue;
          layer.fillStyle = track.color;
          for (const note of additions?.[i] ?? track.notes) {
            const nx = noteStart(note) / totalDur * noteWidth;
            const nw = Math.max(1, noteDuration(note) / totalDur * noteWidth);
            const pitch = note.pitch ?? note.noteNumber;
            const ny = Math.max(2, Math.min(h - 16, h - ((pitch - 21) / 88) * (h - 18) - 12));
            layer.fillRect(nx, ny, nw, 2);
            if (preview) {
              first = Math.min(first, nx);
              end = Math.max(end, nx + nw);
            }
          }
        }
        if (preview) {
          if (revealVersion !== preview.versionId) {
            revealVersion = preview.versionId;
            reveal.reset();
          }
          const right = Math.min(1, end / noteWidth);
          if (!animateNotes && !additions) reveal.reset(right);
          else reveal.extend(first / noteWidth, right, now, animateNotes ? revealDuration : 0);
        }
        notesDirty = false;
        cachedTracks = renderTracks;
        cachedDuration = totalDur;
      }
      ctx.drawImage(noteLayer, 0, 0, w, h);

      // Mask only the cached notes. The ruler, viewport and playhead stay visible.
      const sweep = preview && reveal.sample(now);
      if (sweep) {
        const x = sweep.position * w;
        const feather = Math.min(10, Math.max(0.01, x - sweep.first * w));
        const mask = ctx.createLinearGradient(x, 0, x + feather, 0);
        mask.addColorStop(0, `rgba(${bgVal}, ${bgVal}, ${bgVal}, 0)`);
        mask.addColorStop(1, `rgb(${bgVal}, ${bgVal}, ${bgVal})`);
        ctx.fillStyle = mask;
        ctx.fillRect(x, 0, w - x, h);
        dirty = true;
        requestPaint();
      }

      // 2. Ruler ticks and timestamps (every 10s, 30s, or 60s)
      const stepSec = totalDur <= 60 ? 10 : totalDur <= 180 ? 30 : totalDur <= 600 ? 60 : 120;
      ctx.fillStyle = isDark ? 'rgba(255, 255, 255, 0.45)' : 'rgba(0, 0, 0, 0.5)';
      ctx.font = '9px Inter, system-ui, sans-serif';
      ctx.textAlign = 'center';

      for (let sec = 0; sec <= totalDur; sec += stepSec) {
        const rx = (sec / totalDur) * w;
        ctx.strokeStyle = isDark ? 'rgba(255, 255, 255, 0.18)' : 'rgba(0, 0, 0, 0.18)';
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.moveTo(rx, h - 8);
        ctx.lineTo(rx, h - 3);
        ctx.stroke();

        const m = Math.floor(sec / 60);
        const s = Math.floor(sec % 60);
        const text = `${m}:${s < 10 ? '0' : ''}${s}`;
        const textX = Math.max(12, Math.min(w - 12, rx));
        ctx.fillText(text, textX, h - 1);
      }

      // 3. Key Change Markers (amber vertical lines)
      const accentColor = themeStore.accentColor || '#1db954';

      for (const { time, selected: isSelected } of markers.lines) {
        const mx = (time / totalDur) * w;

        // Vertical marker line
        ctx.strokeStyle = isSelected ? accentColor : '#f59e0b';
        ctx.lineWidth = isSelected ? 2 : 1.5;
        ctx.beginPath();
        ctx.moveTo(mx, 0);
        ctx.lineTo(mx, h - 10);
        ctx.stroke();
      }

      // Theme-dependent colors for viewport and playhead matching WPF TimelineCanvas
      const playheadR = Math.round(255 - 231 * tp);
      const playheadG = Math.round(255 - 231 * tp);
      const playheadB = Math.round(255 - 227 * tp);
      const playheadColor = `rgb(${playheadR}, ${playheadG}, ${playheadB})`;

      const vpVal = Math.round(255 * (1 - tp));
      const vpFill = `rgba(${vpVal}, ${vpVal}, ${vpVal}, 0.125)`;
      const vpBorder = `rgba(${vpVal}, ${vpVal}, ${vpVal}, ${(0.78 - 0.08 * tp).toFixed(2)})`;
      const vpGrip = `rgba(${vpVal}, ${vpVal}, ${vpVal}, ${(0.94 - 0.08 * tp).toFixed(2)})`;

      // 4. Viewport highlight box (showing currently visible piano roll horizon ahead)
      const totalRollW = totalDur * zoomX;
      if (totalRollW > 0) {
        const viewLeftRatio = scrollX / totalRollW;
        const viewWidthRatio = viewportWidth / totalRollW;

        const vx = Math.max(0, viewLeftRatio * w);
        const vw = Math.min(w - vx, Math.max(24, viewWidthRatio * w));

        ctx.fillStyle = vpFill;
        ctx.fillRect(vx, 1, vw, h - 2);
        ctx.strokeStyle = vpBorder;
        ctx.lineWidth = 1.5;
        ctx.strokeRect(vx, 1, vw, h - 2);

        // Tactile grip lines on the right edge of viewport
        if (vw > 16) {
          ctx.fillStyle = vpGrip;
          ctx.fillRect(vx + vw - 3, 4, 2, h - 8);
        }
      }

      // 5. Hover guide line (linked with PianoRollCanvas)
      if (hoverTime !== null && hoverTime >= 0 && hoverTime <= totalDur && !isDraggingScrubber && !isDraggingViewport) {
        const hx = (hoverTime / totalDur) * w;
        ctx.strokeStyle = isDark ? 'rgba(255, 255, 255, 0.45)' : 'rgba(0, 0, 0, 0.45)';
        ctx.lineWidth = 1;
        ctx.setLineDash([3, 3]);
        ctx.beginPath();
        ctx.moveTo(hx, 0);
        ctx.lineTo(hx, h);
        ctx.stroke();
        ctx.setLineDash([]);
      }

      // 6. Playhead vertical line & head
      const px = (renderTime / totalDur) * w;
      ctx.strokeStyle = playheadColor;
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.moveTo(px, 0);
      ctx.lineTo(px, h);
      ctx.stroke();

      // Top handle matching WPF PlayheadHandleGeometry
      ctx.fillStyle = playheadColor;
      ctx.beginPath();
      ctx.moveTo(px - 5, 0);
      ctx.lineTo(px + 5, 0);
      ctx.lineTo(px + 5, 6);
      ctx.lineTo(px, 11);
      ctx.lineTo(px - 5, 6);
      ctx.closePath();
      ctx.fill();

      // 7. Key Change Marker Badges (Always on top of viewport box and playhead)
      for (const { time, selected: isSelected, note: badgeText } of markers.badges) {
        const mx = (time / totalDur) * w;
        ctx.font = 'bold 9px Inter, system-ui, sans-serif';
        const tm = ctx.measureText(badgeText);
        const bw = tm.width + 6;
        const bh = 11;
        const bx = Math.max(1, Math.min(w - bw - 1, mx - bw / 2));

        ctx.fillStyle = isSelected ? (themeStore.accentColor || '#1db954') : '#f59e0b';
        ctx.fillRect(bx, 1, bw, bh);
        ctx.fillStyle = '#000000';
        ctx.fillText(badgeText, bx + bw / 2, 10);
      }
    } else {
      if (notesDirty) {
        const layer = noteLayer?.getContext('2d');
        if (layer) layer.clearRect(0, 0, noteSize.width, h);
        notesDirty = false;
      }
      cachedTracks = renderTracks;
      cachedDuration = totalDur;
    }
  }

  function hitTestMarker(x: number, y: number) {
    const w = canvasWrap?.clientWidth;
    if (!w || !markers.lines.length) return null;
    const duration = getTotalDuration();
    return markerAt(markers, 'timeline', x, y, (_, time) => time / duration * w);
  }

  function handleCanvasMouseDown(e: MouseEvent) {
    if (!canvasWrap || e.button !== 0) return;
    const rect = canvasWrap.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const y = e.clientY - rect.top;
    const w = rect.width;
    const totalDur = getTotalDuration();
    if (w <= 0 || totalDur <= 0) return;

    // Dismiss marker popup on any click
    markerHover?.hide();

    // 1. Check if clicked on a marker
    const hit = hitTestMarker(x, y);
    if (hit) {
      const isSelected = editor?.toggleMarker(hit.marker);
      if (isSelected && !hit.isBadge) {
        transport.seek(markerTime(hit.marker));
      }
      return;
    }

    // 2. Check if clicked directly on or near the playhead needle
    const renderTime = transport.getAnimatedTime(isDraggingScrubber);
    const px = (renderTime / totalDur) * w;
    if (Math.abs(x - px) <= 6) {
      transport.beginScrub();
      isPointerDownScrubber = true;
      isDraggingScrubber = true;
      startMouseX = e.clientX;
      startMouseY = e.clientY;
      updateScrubberPosition(x, true);
      return;
    }

    // 3. Check if clicked inside viewport box (visible area indicator)
    const totalRollW = totalDur * zoomX;
    const vx = (scrollX / totalRollW) * w;
    const vw = Math.min(w - vx, Math.max(24, (viewportWidth / totalRollW) * w));

    if (x >= vx && x <= vx + vw) {
      isPointerDownViewport = true;
      isDraggingViewport = false;
      viewportDragOffset = x - vx;
      downCanvasX = x;
      startMouseX = e.clientX;
      startMouseY = e.clientY;
      return;
    }

    // 4. Playhead click / scrub outside viewport
    transport.beginScrub();
    isPointerDownScrubber = true;
    isDraggingScrubber = false;
    startMouseX = e.clientX;
    startMouseY = e.clientY;
    updateScrubberPosition(x, false);
  }

  function handleCanvasMouseMove(e: MouseEvent) {
    if (isDraggingViewport || isDraggingScrubber || isPointerDownViewport || isPointerDownScrubber) {
      hoverTime = null;
      markerHover?.hide();
      return;
    }
    if (!canvasWrap) return;
    const rect = canvasWrap.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const y = e.clientY - rect.top;
    const w = rect.width;
    const totalDur = getTotalDuration();

    if (x >= 0 && x <= w && y >= 0 && y <= rect.height && totalDur > 0) {
      hoverTime = Math.max(0, Math.min(totalDur, (x / w) * totalDur));
    } else {
      hoverTime = null;
    }

    const hit = hitTestMarker(x, y);
    markerHover?.hover(hit?.isBadge ? hit.marker : null);
  }

  function handleCanvasMouseLeave() {
    if (!isDraggingViewport && !isDraggingScrubber && !isPointerDownViewport && !isPointerDownScrubber) {
      hoverTime = null;
      markerHover?.hover(null);
    }
  }

  function handleWindowMouseMove(e: MouseEvent) {
    if (!canvasWrap) return;

    if (isDraggingViewport || isDraggingScrubber) {
      markerHover?.hide();
    }

    // Scrubber drag threshold check
    if (isPointerDownScrubber && !isDraggingScrubber) {
      const dist = Math.hypot(e.clientX - startMouseX, e.clientY - startMouseY);
      if (dist >= 4) {
        isDraggingScrubber = true;
        hoverTime = null;
      }
    }

    // Viewport drag threshold check (hold & drag to pan visible area)
    if (isPointerDownViewport && !isDraggingViewport) {
      const dist = Math.hypot(e.clientX - startMouseX, e.clientY - startMouseY);
      if (dist >= 4) {
        isDraggingViewport = true;
        isLockedToPlayhead = false;
        hoverTime = null;
      }
    }

    if (isDraggingViewport) {
      hoverTime = null;
      const rect = canvasWrap.getBoundingClientRect();
      const x = e.clientX - rect.left;
      const w = rect.width;
      const totalDur = getTotalDuration();
      const totalRollW = totalDur * zoomX;
      const targetVx = x - viewportDragOffset;
      const newScrollX = Math.max(0, Math.min(Math.max(0, totalRollW - viewportWidth), (targetVx / w) * totalRollW));
      onScroll(newScrollX);
    } else if (isDraggingScrubber) {
      hoverTime = null;
      const rect = canvasWrap.getBoundingClientRect();
      const x = e.clientX - rect.left;
      updateScrubberPosition(x, true);
    }
  }

  function handleWindowMouseUp() {
    if (isPointerDownViewport) {
      if (!isDraggingViewport) {
        // User clicked inside visible area indicator without dragging -> move playhead there!
        updateScrubberPosition(downCanvasX, false);
      }
      isPointerDownViewport = false;
      isDraggingViewport = false;
    }

    if (isPointerDownScrubber) transport.endScrub();
    isPointerDownScrubber = false;
    isDraggingScrubber = false;
    dirty = true;
    requestPaint();
  }

  function updateScrubberPosition(canvasX: number, immediate = false) {
    if (!canvasWrap) return;
    const w = canvasWrap.clientWidth;
    const totalDur = getTotalDuration();
    if (w <= 0 || totalDur <= 0) return;

    const ratio = Math.max(0, Math.min(1, canvasX / w));
    const seekSec = ratio * totalDur;
    seekRoll(source, seekSec, immediate);
  }

  function handleScrubberWheel(e: WheelEvent) {
    markerHover?.hide();
    if (e.ctrlKey && !e.shiftKey) {
      e.preventDefault();
      if (e.deltaY < 0) {
        controls?.zoomInX();
      } else {
        controls?.zoomOutX();
      }
    } else if (e.altKey || (e.shiftKey && e.ctrlKey)) {
      e.preventDefault();
      if (e.deltaY < 0) {
        controls?.zoomInY();
      } else {
        controls?.zoomOutY();
      }
    }
  }

  function resize() {
    if (!scrubberCanvas || !canvasWrap) return;
    const dpr = window.devicePixelRatio || 1;
    const nextWidth = canvasWrap.clientWidth;
    const nextHeight = canvasWrap.clientHeight;
    if (nextWidth <= 0 || nextHeight <= 0) return;
    if (width === nextWidth && height === nextHeight && pixelRatio === dpr) return;
    noteSize.resize(nextWidth, height !== nextHeight || pixelRatio !== dpr);
    width = nextWidth;
    height = nextHeight;
    pixelRatio = dpr;
    dirty = true;
    sizeDirty = true;
    requestPaint();
  }

  function applyCanvasSize() {
    if (!scrubberCanvas || !ctx) return;
    // Resize and repaint together so layout changes cannot expose a blank bitmap.
    const targetW = Math.round(width * pixelRatio);
    const targetH = Math.round(height * pixelRatio);
    if (scrubberCanvas.width !== targetW) scrubberCanvas.width = targetW;
    if (scrubberCanvas.height !== targetH) scrubberCanvas.height = targetH;
    const noteW = Math.round(noteSize.width * pixelRatio);
    if (noteLayer.width !== noteW) noteLayer.width = noteW;
    if (noteLayer.height !== targetH) noteLayer.height = targetH;
    noteLayer.getContext('2d')!.setTransform(pixelRatio, 0, 0, pixelRatio, 0, 0);
    ctx.setTransform(pixelRatio, 0, 0, pixelRatio, 0, 0);
    sizeDirty = false;
  }

  let resizeObserver: ResizeObserver | null = null;

  onMount(() => {
    if (!scrubberCanvas) return;
    noteLayer = document.createElement('canvas');
    ctx = scrubberCanvas.getContext('2d');
    resize();

    if (typeof ResizeObserver !== 'undefined' && canvasWrap) {
      resizeObserver = new ResizeObserver(() => {
        resize();
      });
      resizeObserver.observe(canvasWrap);
    }

    window.addEventListener('resize', resize);
    window.addEventListener('mousemove', handleWindowMouseMove);
    window.addEventListener('mouseup', handleWindowMouseUp);
    window.addEventListener('blur', handleWindowMouseUp);
    document.addEventListener('visibilitychange', visibilityChanged);
    requestPaint();
  });

  onDestroy(() => {
    noteSize.cancel();
    document.removeEventListener('visibilitychange', visibilityChanged);
    if (animId) cancelAnimationFrame(animId);
    if (resizeObserver) {
      resizeObserver.disconnect();
      resizeObserver = null;
    }
    window.removeEventListener('resize', resize);
    window.removeEventListener('mousemove', handleWindowMouseMove);
    handleWindowMouseUp();
    window.removeEventListener('mouseup', handleWindowMouseUp);
    window.removeEventListener('blur', handleWindowMouseUp);
  });
</script>

<div class={['scrubber-bar', { compact: !!preview }]} bind:this={scrubberContainer} onwheel={handleScrubberWheel}>
  <div
    class={['canvas-wrap', { dragging: isDraggingViewport }]}
    bind:this={canvasWrap}
    onmousedown={handleCanvasMouseDown}
    onmousemove={handleCanvasMouseMove}
    onmouseleave={handleCanvasMouseLeave}
    role="presentation"
  >
    <canvas bind:this={scrubberCanvas} class="mini-canvas"></canvas>
  </div>

  <div class="zoom-controls-wrapper">
    <!-- Lock to Playhead Button -->
    <button
      class={['tool-btn lock-btn', { 'is-locked': isLockedToPlayhead }]}
      aria-pressed={isLockedToPlayhead}
      onclick={() => { isLockedToPlayhead = !isLockedToPlayhead; }}
      title={isLockedToPlayhead
        ? (t('studio.lockToPlayheadLocked') || 'Follow Playhead: Locked (Click to unlock view)')
        : (t('studio.lockToPlayheadUnlocked') || 'Follow Playhead: Unlocked (Click to lock to playhead)')}
    >
      <FluentIcon name={isLockedToPlayhead ? "LockClosed" : "LockOpen"} size={13} />
    </button>

    <span class="tool-divider" aria-hidden="true"></span>

    <!-- Horizontal Zoom Controls -->
    <div class="zoom-group">
      <button type="button" class="tool-btn" onclick={() => controls?.resetZoomX()} title={viewHotkeyTitle(settingsStore.settings, 'RollResetZoomX', t('studio.resetZoom'))}>
        <span class="zoom-axis-icon">
          <FluentIcon name="ArrowBidirectionalLeftRight" size={13} />
        </span>
      </button>
      <button class="tool-btn" onclick={() => controls?.zoomInX()} title={viewHotkeyTitle(settingsStore.settings, 'RollZoomInX', t('studio.zoomIn'), t('studio.horizontalWheel'))}>
        <FluentIcon name="Add" size={13} />
      </button>
      <button class="tool-btn" onclick={() => controls?.zoomOutX()} title={viewHotkeyTitle(settingsStore.settings, 'RollZoomOutX', t('studio.zoomOut'), t('studio.horizontalWheel'))}>
        <FluentIcon name="Subtract" size={13} />
      </button>
    </div>

    <span class="tool-divider" aria-hidden="true"></span>

    <!-- Vertical Zoom Controls (Key Height) -->
    <div class="zoom-group">
      <button type="button" class="tool-btn" onclick={() => controls?.fitKeyHeight()} title={viewHotkeyTitle(settingsStore.settings, 'RollFitHeight', t('studio.resetZoomY'))}>
        <span class="zoom-axis-icon is-vertical">
          <FluentIcon name="ArrowBidirectionalLeftRight" size={13} />
        </span>
      </button>
      <button class="tool-btn" onclick={() => controls?.zoomInY()} title={viewHotkeyTitle(settingsStore.settings, 'RollZoomInY', t('studio.zoomInY'), t('studio.verticalWheel'))}>
        <FluentIcon name="Add" size={13} />
      </button>
      <button class="tool-btn" onclick={() => controls?.zoomOutY()} title={viewHotkeyTitle(settingsStore.settings, 'RollZoomOutY', t('studio.zoomOutY'), t('studio.verticalWheel'))}>
        <FluentIcon name="Subtract" size={13} />
      </button>
    </div>
  </div>

  {#if editor}
    <MarkerHover bind:this={markerHover} {editor} getX={popupX} placement="above" />
  {/if}
</div>

<style>
  .scrubber-bar {
    position: relative;
    display: flex;
    align-items: center;
    background: var(--bg-secondary);
    border-top: none;
    height: 44px;
    padding: 0 10px;
    gap: 8px;
    user-select: none;
    width: 100%;
    box-sizing: border-box;
    flex-shrink: 0;
  }

  .canvas-wrap {
    flex: 1;
    height: 34px;
    position: relative;
    border-radius: var(--radius-sm);
    overflow: hidden;
    cursor: pointer;
    border: none;
    background: rgba(0, 0, 0, 0.25);
  }

  .canvas-wrap.dragging {
    cursor: grabbing;
  }

  .mini-canvas {
    display: block;
    width: 100%;
    height: 100%;
  }

  .zoom-controls-wrapper {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .lock-btn {
    width: 28px;
    height: 28px;
    border-radius: var(--radius-sm);
    background: transparent;
    border: none;
    color: var(--text-secondary);
    opacity: 0.65;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: all var(--transition-fast, 0.15s ease);
    flex-shrink: 0;
  }

  .lock-btn:hover {
    opacity: 1;
    color: var(--text-primary);
  }

  .lock-btn.is-locked {
    background: transparent;
    color: var(--accent);
    opacity: 1;
  }

  .lock-btn.is-locked:hover {
    filter: brightness(1.1);
  }

  .zoom-group {
    display: flex;
    align-items: center;
    gap: 2px;
    background: transparent;
    border-radius: var(--radius-sm);
    padding: 2px 0;
    flex-shrink: 0;
  }

  .tool-divider {
    width: 1px;
    height: 16px;
    background: var(--border-subtle);
    flex-shrink: 0;
  }

  .zoom-axis-icon {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    user-select: none;
    pointer-events: none;
  }

  .zoom-axis-icon.is-vertical {
    transform: rotate(90deg);
  }

  .tool-btn {
    width: 24px;
    height: 24px;
    border-radius: var(--radius-sm);
    background: transparent;
    border: none;
    color: var(--text-primary);
    opacity: 0.5;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: opacity var(--transition-normal, 0.22s cubic-bezier(0, 0, 0.2, 1));
  }

  .tool-btn:hover {
    background: transparent;
    opacity: 1;
  }

  .tool-btn:active {
    opacity: 0.75;
  }
  .tool-btn:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  @container piano-roll (max-width: 390px) {
    .scrubber-bar.compact { flex-wrap: wrap; height: auto; gap: 2px; padding-top: 5px; }
    .compact .canvas-wrap { flex-basis: 100%; height: 24px; }
    .compact .zoom-controls-wrapper { flex: 1; justify-content: center; gap: 3px; }
  }
  @container piano-roll (max-width: 225px) {
    .compact .zoom-controls-wrapper .tool-btn { width: 20px; padding: 0; }
    .compact .zoom-group { gap: 0; }
  }
</style>
