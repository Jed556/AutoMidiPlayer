<script module lang="ts">
  import { MidiPeakCache } from './waveform';

  // Replacing the SoundFont stack also replaces its order array, even on a
  // same-name reload. Keep peaks across page visits only for that stack.
  const peakCaches = new WeakMap<string[], MidiPeakCache>();
  let shownSongId: string | undefined;
</script>

<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { cubicOut } from 'svelte/easing';
  import { Tween, prefersReducedMotion } from 'svelte/motion';
  import { devicePixelRatio } from 'svelte/reactivity/window';
  import { api } from '../../backend';
  import { t } from '../../i18n';
  import { animationStore } from '../../state/animationStore.svelte';
  import { converterStore as converter } from '../../state/converterStore.svelte';
  import { playbackStore } from '../../state/playbackStore.svelte';
  import { settingsStore } from '../../state/settingsStore.svelte';
  import type { RollTrack } from '../../utils/noteIndex';
  import { revealEnd, type Reveal } from '../../utils/noteGrowth';
  import Button from '../Common/Button.svelte';
  import { timeLabel } from './presentation';
  import { BAR_WIDTH, BIN_US, WAVE_BLEND, WAVE_HEIGHT, TILE_BINS, TILE_SECONDS, peakBars, peakPath, toggleWaveform, WaveformTiles,
    easePeakChanges, midiTileKey, visibleReveal, waveformPosition, WaveformReveals, type Peak, type WaveView } from './waveform';

  let { scrollX, zoomX, playheadX, renderTracks, noteReveal }: {
    scrollX: number; zoomX: number; playheadX: number; renderTracks: RollTrack[]; noteReveal?: Reveal;
  } = $props();
  const player = converter.transport;
  const draft = $derived(converter.draft);
  const version = $derived(converter.version);
  const hasMidi = $derived(!!converter.stream || !!converter.result?.tracks.length);
  const through = $derived(player.confirmedSeconds ?? player.durationSeconds);
  const edge = $derived(through * zoomX - scrollX);
  let display = $state<WaveView>('both');
  let width = $state(0);
  let tiles = $state.raw<ReadonlyMap<number, Peak[]>>(new Map());
  let midiError = $state('');
  let retry = $state(0);
  let dragStart = $state<number | null>(null);
  const midiReady = $derived(hasMidi && !midiError);
  const canToggle = $derived(!!converter.waveform && midiReady);
  const view = $derived(!midiReady ? 'original' : !converter.waveform ? 'midi' : display);
  const gradientId = $props.id();
  const motion = new Tween(WAVE_BLEND.both, { easing: cubicOut });
  const blend = $derived(canToggle ? motion.current : WAVE_BLEND[view]);
  const halfGap = $derived(blend.both / WAVE_HEIGHT);
  const showSong = $derived(blend.midi < 1);
  const showMidi = $derived(blend.song < 1);
  const motionDuration = $derived(converter.backgrounded || prefersReducedMotion.current ? 0 : animationStore.durationMs);
  const growthDuration = $derived(settingsStore.settings.reducePianoRollEffects ? 0 : motionDuration);

  const { offset, shift } = $derived(waveformPosition(scrollX, devicePixelRatio.current ?? 1));
  const start = $derived(dragStart ?? scrollX / zoomX);
  const first = $derived(Math.max(0, Math.floor(offset / zoomX / TILE_SECONDS)));
  const last = $derived(Math.ceil(Math.min(through, (scrollX + width + BAR_WIDTH) / zoomX) / TILE_SECONDS) - 1);
  const scoreId = $derived(hasMidi ? version?.id : undefined);

  $effect.pre(() => {
    const target = WAVE_BLEND[display];
    const duration = canToggle ? motionDuration : 0;
    // A seek with MIDI hidden can leave the viewport uncached. Keep Song visible
    // while the requested tiles load, without waiting for a moving right edge.
    if (canToggle && !converter.backgrounded && target.song < motion.target.song) {
      for (let i = first; i <= (player.isPlaying ? Math.min(first, last) : last); i++) {
        if (!tiles.has(i)) return;
      }
    }
    if (target !== motion.target || !duration) void motion.set(target, { duration });
  });

  // Appending a default-gain instrument only changes tiles touched by its notes.
  const levelsKey = $derived.by(() => {
    let end = player.levels.length;
    const gain = player.unseenGain ?? 1;
    while (end > 0 && player.levels[end - 1] === gain) end--;
    return gain + '/' + player.levels.slice(0, end).join(',');
  });
  // One clock redraws the existing path for overlapping sweeps and mix changes.
  let latest = $state.raw<Reveal>();
  let mixChangedAt = $state<number>();
  let frameTime = $state(0);
  $effect(() => {
    const duration = growthDuration;
    const active = latest;
    const mixEnd = mixChangedAt === undefined ? 0 : mixChangedAt + duration;
    if (!duration || (!active && !mixEnd)) return;
    function update(now: number) {
      frameTime = now;
      if (now < mixEnd || (active && now < revealEnd(active, duration))) frame = requestAnimationFrame(update);
    }
    let frame = requestAnimationFrame(update);
    return () => cancelAnimationFrame(frame);
  });

  let songGrowth = $state.raw<Reveal>();
  const loadedSong = $derived(width > 0 && converter.waveform?.peaks.length ? draft?.id : undefined);
  $effect.pre(() => {
    const visible = loadedSong && loadedSong !== shownSongId && untrack(() => growthDuration && showSong);
    if (loadedSong) shownSongId = loadedSong;
    const reveal = visible ? untrack(() =>
      visibleReveal(0, player.durationSeconds * 1000, offset, zoomX, width, performance.now())) : undefined;
    songGrowth = reveal;
    if (reveal) latest = reveal;
  });

  const midiGrowth = new WaveformReveals();
  function viewport(fromMs: number, now: number) {
    return visibleReveal(fromMs, through * 1000, offset, zoomX, width, now);
  }

  const cache = new WaveformTiles((next, cached) => {
    untrack(() => {
      const visible = growthDuration && showMidi && viewport(0, performance.now());
      if (visible) {
        const reveal = midiGrowth.update(tiles, next, visible, growthDuration, cached);
        if (reveal && (!latest || reveal.at > latest.at)) latest = reveal;
      }
    });
    tiles = next;
  }, e => {
    midiGrowth.reset(performance.now());
    midiError = String(e);
    // Fall back to the original without losing the ordered sources needed by Retry.
    player.useVersion(undefined, player.levels, player.originalAvailable, undefined, false, player.extraVersionIds);
  });

  let previousThrough = 0;
  const restoredScore = untrack(() => scoreId);
  const restoredUs = untrack(() => converter.stream?.throughUs ?? version?.checkpoint?.throughUs);
  $effect.pre(() => {
    const restored = scoreId && scoreId === restoredScore;
    retry;
    previousThrough = restored ? untrack(() => through * 1000) : 0;
    midiGrowth.reset(performance.now(), previousThrough * 1000);
    midiError = '';
    cache.source();
  });
  $effect.pre(() => {
    const from = previousThrough;
    previousThrough = through * 1000;
    const notes = noteReveal;
    if (!notes || !scoreId || !growthDuration || !showMidi || view === 'original' || previousThrough <= from) return;
    const span = untrack(() => viewport(from, performance.now()));
    if (span) {
      midiGrowth.pair(notes, span, untrack(() => tiles));
      latest = notes;
    }
  });
  $effect(() => {
    const id = scoreId;
    retry;
    if (converter.backgrounded) return;
    const change = converter.change;
    // A restored snapshot can contain late notes from any missed batch.
    const throughUs = Math.round(through * 1e6);
    const snapshot = !change?.animate && !!converter.result;
    if (snapshot && id && id === restoredScore) midiGrowth.reset(performance.now(), throughUs);
    cache.advance(throughUs, change?.affected ?? [], snapshot);
  });
  $effect(() => {
    const ahead = player.isPlaying && (last + 1) * TILE_SECONDS < through ? 1 : 0;
    const end = !converter.backgrounded && view !== 'original' && width > 0 ? last + ahead : -1;
    const released = midiGrowth.visible(first, end, performance.now());
    if (released) latest = released;
    // Reveal a saved score in one sweep. Live notes and a moving playhead
    // should never wait for the far edge of the waveform.
    const snapshot = !converter.stream || (scoreId === restoredScore && !converter.change?.animate);
    cache.visible(first, end, snapshot && !player.isPlaying && !noteReveal);
  });
  let lastExtras: string[] | undefined;
  $effect(() => {
    const key = draft?.id;
    const result = scoreId;
    const extras = player.extraVersionIds;
    const fonts = playbackStore.soundFontOrder;
    retry;
    if (!key || !result || midiError) return;
    levelsKey;
    const load = () => untrack(() => {
      let peaks = peakCaches.get(fonts);
      if (!peaks) {
        peaks = new MidiPeakCache();
        peakCaches.set(fonts, peaks);
      }
      const source = { draft: key, version: result, extras };
      const levels = player.levels, unseen = player.unseenGain;
      cache.source(tile => api.converter.midiPeaks(key, result, tile, levels, unseen, extras), {
        cache: peaks,
        restoredUs: result === restoredScore ? restoredUs : undefined,
        key: (tile, end) => untrack(() => midiTileKey(source, tile, end ?? Math.round(through * 1e6),
          renderTracks, converter.result?.tracks ?? [], levels, unseen)),
      });
    });
    // Fetch the first peaks alongside the notes. Only debounce fader updates.
    const changed = extras !== lastExtras;
    lastExtras = extras;
    if (changed || !untrack(() => tiles.size)) return load();
    const timer = setTimeout(load, 150);
    return () => clearTimeout(timer);
  });
  onDestroy(() => cache.source());

  const songBars = $derived.by(() => {
    const wave = converter.waveform;
    const growth = growthDuration ? songGrowth : undefined;
    return converter.backgrounded || !showSong || !wave || !draft ? [] : peakBars(draft.durationUs, wave.peakBinUs,
      offset, zoomX, width, i => wave.peaks[i], () => growth);
  });
  let midiBars = $state.raw<ReturnType<typeof peakBars>>([]);
  let previousOffset = 0, previousZoom = 0;
  let previousScore: string | undefined;
  $effect.pre(() => {
    const peaks = tiles;
    const next = converter.backgrounded || !showMidi || !draft ? [] : peakBars(Math.round(through * 1e6), BIN_US,
      offset, zoomX, width, i => peaks.get(Math.floor(i / TILE_BINS))?.[i % TILE_BINS], i =>
        growthDuration ? midiGrowth.at(i) : undefined);
    if (scoreId && scoreId === previousScore && zoomX === previousZoom && growthDuration) {
      const now = performance.now();
      const shift = (offset - previousOffset) / BAR_WIDTH;
      if (easePeakChanges(untrack(() => midiBars), next, shift, now, growthDuration)) mixChangedAt = now;
    }
    previousScore = scoreId;
    previousZoom = zoomX;
    previousOffset = offset;
    midiBars = next;
  });

  function waveColor(song: number) {
    return `color-mix(in srgb, var(--audio-color) ${song * 100}%, var(--midi-color))`;
  }

  function endSeek() {
    dragStart = null;
    player.endScrub();
  }

  function retryPreview() {
    player.useVersion(version?.id, player.levels, player.originalAvailable, converter.stream?.throughUs,
      converter.review.controls.some(c => c.solo), player.extraVersionIds);
    retry++;
  }
</script>

{#if draft}
  <div class="recording">
    {#if hasMidi && midiError}
      <div class="preview-error">
        <Button variant="ghost" size="sm" colorMode="warning" icon="ArrowSync" title={midiError}
          onclick={retryPreview}>{t('converter.midiUnavailable')}</Button>
      </div>
    {/if}
    <div class="waveform">
      <div class="wave-controls" role="group" aria-label={t('converter.waveform')}>
        <Button variant="filled" size="sm" disabled={!canToggle} pressed={!!converter.waveform && view !== 'midi'}
          title={t('converter.songWaveform')} ariaLabel={t('converter.songWaveform')}
          onclick={() => display = toggleWaveform(view, 'original')}>{t('converter.audio')}</Button>
        <Button variant="filled" size="sm" disabled={!canToggle} pressed={view !== 'original'}
          title={t('converter.midiWaveform')} ariaLabel={t('converter.midiWaveform')}
          onclick={() => display = toggleWaveform(view, 'midi')}>{t('converter.midi')}</Button>
      </div>
      <div class="signal" bind:contentRect={null, (rect: DOMRectReadOnly) => width = rect.width}>
        <svg aria-hidden="true" viewBox={`0 0 ${Math.max(width, 1)} ${WAVE_HEIGHT}`} preserveAspectRatio="none">
          <defs>
            <linearGradient id={gradientId} gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="0" y2={WAVE_HEIGHT}>
              <stop offset={0.5 - halfGap} stop-color={waveColor(1 - blend.midi)} />
              <stop offset={0.5 - halfGap} stop-opacity="0" />
              <stop offset={0.5 + halfGap} stop-opacity="0" />
              <stop offset={0.5 + halfGap} stop-color={waveColor(blend.song)} />
            </linearGradient>
          </defs>
          <g transform={`translate(${shift},0)`}>
            <path d={peakPath(songBars, midiBars, blend, frameTime, growthDuration)} stroke={`url(#${gradientId})`} />
          </g>
        </svg>
        {#if player.confirmedSeconds !== null && edge > 0 && edge < width && showMidi}
          <span class="boundary" style:left={edge + 'px'} style:opacity={1 - blend.song}></span>
        {/if}
        {#if playheadX >= 0 && playheadX <= width}
          <span class="needle" style:transform={`translateX(${Math.max(0, playheadX - 1)}px)`}></span>
        {/if}
        <input type="range" min={start} max={start + width / zoomX} step="0.001"
          value={player.currentTimeSeconds} aria-label={t('converter.seek')} disabled={!player.available}
          aria-valuetext={timeLabel(player.currentTimeSeconds * 1e6)}
          onpointerdown={() => dragStart = scrollX / zoomX}
          oninput={(event) => player.seek(Number(event.currentTarget.value), { immediate: false })}
          onchange={endSeek} onpointercancel={endSeek} onpointerup={endSeek} onblur={endSeek} />
      </div>
    </div>
  </div>
{/if}

<style>
  .recording { --audio-color: color-mix(in srgb, #73a9f8 82%, var(--text-primary));
    --midi-color: var(--accent-color); background: var(--bg-secondary); flex: 0 0 auto;
    border-bottom: 1px solid var(--border-subtle, #8882); }
  .preview-error { display: flex; justify-content: flex-end; padding: 1px 12px 5px; }
  @container piano-roll (max-width: 390px) { .preview-error { padding-inline: 8px; } }
  .waveform { display: flex; align-items: center; height: clamp(46px, 8.2vh, 94px); background: var(--surface-color); }
  /* Align the waveform origin with the first note column. */
  .wave-controls { flex: 0 0 calc(var(--piano-key-width) - 10px); height: 100%; margin: 0 5px; display: grid;
    grid-template-rows: repeat(2, minmax(0, 1fr)); align-items: center; }
  .wave-controls :global(.fluent-btn) { height: calc(100% - 4px); max-height: 28px; padding: 0;
    font-size: 11px; font-weight: 600; color: var(--text-secondary); }
  .wave-controls :global(.fluent-btn[aria-pressed='true']) {
    color: var(--surface-color);
    background: var(--accent-color);
  }
  .wave-controls :global(.fluent-btn[aria-pressed='true']:hover:enabled) { filter: brightness(1.08); }
  .wave-controls :global(.fluent-btn:focus-visible) { outline-color: var(--text-primary); outline-offset: -2px; }
  .signal { flex: 1; min-width: 0; height: 100%; position: relative; overflow: hidden; }
  svg, input { position: absolute; inset: 0; width: 100%; height: 100%; padding: 0; margin: 0; }
  path { fill: none; stroke-width: 2; }
  .boundary { position: absolute; top: 0; bottom: 0; border-left: 1px dashed var(--midi-color); }
  .needle { position: absolute; inset: 0 auto 0 0; width: 2px; background: var(--text-primary); }
  input { appearance: none; opacity: 0; cursor: pointer; }
  input::-webkit-slider-thumb { appearance: none; width: 1px; height: 100%; }
  input::-moz-range-thumb { width: 1px; border: none; }
  .signal:has(:focus-visible) { outline: 2px solid var(--accent-color); outline-offset: -2px; }
</style>
