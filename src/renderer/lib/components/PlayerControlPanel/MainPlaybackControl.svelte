<script lang="ts">
  import type { TransitionConfig } from 'svelte/transition';
  import { animationStore } from '../../state/animationStore.svelte';
  import { discoveryPreviewStore } from '../../state/discoveryPreviewStore.svelte';
  import { converterStore } from '../../state/converterStore.svelte';
  import { playbackStore } from '../../state/playbackStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import { t } from '../../i18n';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import PlayPauseIcon from '../Icons/PlayPauseIcon.svelte';
  import LoopIcon from '../Icons/LoopIcon.svelte';
  import Seekbar from './Seekbar.svelte';

  let previewValue = $state(0);
  let isPreviewActive = $state(false);
  const transport = converterStore.transport;
  const mainPreview = $derived(converterStore.mainPreview);
  const seekingPreview = $derived(discoveryPreviewStore.isPlaying);
  const original = $derived(converterStore.playerActive ? transport : null);
  const playing = $derived(mainPreview?.playRequested ?? playbackStore.isPlaying);
  // The playhead can reach unfinished MIDI before Play is pressed or between batches.
  const waitingForMidi = $derived(transport.waiting && !transport.isScrubbing &&
    (transport.playRequested || converterStore.playerTranscribing));
  // Transcription has its own audio-only transport. Keep the library's queue settings intact.
  const inTranscription = $derived(uiStore.activeTab === 'converter');
  const discoverBubble = $derived(discoveryPreviewStore.isPlaying ||
    (uiStore.activeTab === 'discover' && discoveryPreviewStore.hasPreview && !transport.playRequested));
  const transcriptionBubble = $derived(!inTranscription && original?.available && !discoverBubble);
  const bubblePlaying = $derived(transcriptionBubble ? transport.playRequested : discoveryPreviewStore.isPlaying);
  const bubbleLabel = $derived(transcriptionBubble
    ? t(bubblePlaying ? 'converter.pausePreview' : 'converter.playPreview', { name: converterStore.draft?.name ?? '' })
    : t(bubblePlaying ? 'discover.pausePreview' : 'discover.playPreview'));
  const autoplay = $derived(!inTranscription && playbackStore.isAutoplayActive);
  const shuffled = $derived(!inTranscription && playbackStore.isShuffled);
  const listening = $derived(inTranscription || playbackStore.isListenMode);
  const looping = $derived(inTranscription ? converterStore.transport.looping : playbackStore.loopMode !== 'off');
  const autoplayLabel = $derived(!inTranscription && playbackStore.isAutoplayDisabledByLoop
    ? t('player.autoplayDisabledByLoop') : t(autoplay ? 'player.autoplayOn' : 'player.autoplayOff'));
  const previousLabel = $derived(t(inTranscription ? 'converter.jumpStart' : 'player.previous'));
  const nextLabel = $derived(t(inTranscription ? 'converter.jumpEnd' : 'player.next'));
  const loopLabel = $derived(inTranscription ? t(looping ? 'converter.loopOn' : 'converter.loopOff')
    : t('player.loopMode', { mode: t('player.loop' + (playbackStore.loopMode === 'single' ? 'Single' : playbackStore.loopMode === 'all' ? 'All' : 'Off')) }));
  let seekValue = $derived(original?.currentTimeSeconds ?? (seekingPreview ? discoveryPreviewStore.position : playbackStore.currentTimeSeconds));
  let seekMax = $derived(original?.durationSeconds ?? (seekingPreview ? discoveryPreviewStore.duration : playbackStore.durationSeconds));
  let seekKey = $derived(
    original ? `converter:${original.draft?.id}` : seekingPreview
      ? `preview:${discoveryPreviewStore.sourceId}:${discoveryPreviewStore.item?.id ?? ''}`
      : playbackStore.activeSong?.id
  );

  function handleSeek(value: number, options?: { immediate?: boolean }) {
    if (original) original.seek(value, isPreviewActive ? { immediate: false } : options);
    else if (seekingPreview) discoveryPreviewStore.seek(value);
    else playbackStore.seek(value, options);
  }

  $effect(() => {
    if (playbackStore.isPlaying && discoveryPreviewStore.hasPreview) {
      discoveryPreviewStore.stop();
    }
  });

  // A running Converter audition can outlive its page.
  $effect(() => {
    if (transport.isPlaying) transport.setVolume(playbackStore.volume);
  });
  $effect(() => {
    if ((transport.playRequested || transport.isScrubbing) && (playbackStore.isPlaying || discoveryPreviewStore.isPlaying)) transport.pause();
  });

  function previewBubble(_node: Element): TransitionConfig {
    const duration = Math.round(animationStore.durationMs * 2);
    if (
      animationStore.isOff ||
      duration <= 0 ||
      (typeof window !== 'undefined' && window.matchMedia('(prefers-reduced-motion: reduce)').matches)
    ) {
      return { duration: 0 };
    }
    return {
      duration,
      easing: (t) => t,
      css: (t) => {
        const s = Math.sin(t * Math.PI * 0.5);
        const inv = 1 - s;
        const w0 = inv * inv * inv;
        const w1 = 3 * inv * inv * s;
        const w2 = 3 * inv * s * s;
        const w3 = s * s * s;
        const x = w0 * -3 + w1 * 24 + w2 * 32 + w3 * 13;
        const y = w0 * -6 + w1 * -10 + w2 * 32 + w3 * 11;
        const dx = x - 13;
        const dy = y - 11;
        const scale = 0.52 + 0.48 * s + 0.1 * Math.sin(Math.PI * Math.pow(s, 2.2));
        const opacity = Math.min(1, s / 0.22);
        const zIndex = s < 0.7 ? 1 : 3;
        return `
          transform: translate(${dx.toFixed(2)}px, ${dy.toFixed(2)}px) scale(${scale.toFixed(3)});
          opacity: ${opacity.toFixed(3)};
          z-index: ${zIndex};
        `;
      },
    };
  }

  function toggleAutoplay() {
    playbackStore.toggleAutoplay();
  }

  function togglePlay() {
    if (mainPreview) return void mainPreview.togglePlay();
    if (!playbackStore.isPlaying && discoveryPreviewStore.hasPreview) {
      discoveryPreviewStore.stop();
    }
    playbackStore.togglePlay();
  }

  function handlePrev() {
    if (inTranscription) mainPreview?.seek(0, { immediate: true });
    else playbackStore.prevTrack();
  }

  function handleNext() {
    if (inTranscription) mainPreview?.seek(mainPreview.durationSeconds, { immediate: true });
    else playbackStore.nextTrack();
  }

  function toggleShuffle() {
    playbackStore.toggleShuffle();
  }

  function cycleLoopMode() {
    if (inTranscription) converterStore.transport.looping = !looping;
    else playbackStore.cycleLoopMode();
  }

  function toggleListenMode() {
    playbackStore.toggleListenMode();
  }

  function formatTime(seconds?: number): string {
    if (seconds === undefined || seconds === null || isNaN(seconds)) return '0:00';
    const sVal = Math.max(0, seconds);
    const mins = Math.floor(sVal / 60);
    const secs = Math.floor(sVal % 60);
    return `${mins}:${secs < 10 ? '0' : ''}${secs}`;
  }
</script>

<div class="main-playback-control">
  <!-- Control Buttons matching WPF MainPlaybackControl -->
  <div class="controls-row">
    <!-- Left transport side: Autoplay, Shuffle, Previous (spacing: 12px) -->
    <div class="transport-group">
      <!-- Autoplay -->
      <button
        type="button"
        class="ctrl-btn icon-only autoplay-btn"
        class:active={autoplay}
        onclick={toggleAutoplay}
        disabled={inTranscription || playbackStore.isAutoplayDisabledByLoop}
        aria-label={autoplayLabel}
        aria-pressed={autoplay}
        title={autoplayLabel}
      >
        <FluentIcon name="Autoplay" size={16} active={autoplay} />
      </button>

      <!-- Shuffle -->
      <button
        class="ctrl-btn icon-only"
        class:active={shuffled}
        onclick={toggleShuffle}
        disabled={inTranscription || (playbackStore.queue.length <= 1 && !autoplay)}
        aria-pressed={shuffled}
        aria-label={t(shuffled ? 'player.shuffleOn' : 'player.shuffleOff')}
        title={t(shuffled ? 'player.shuffleOn' : 'player.shuffleOff')}
      >
        <FluentIcon name="Shuffle" size={14} active={shuffled} />
      </button>

      <!-- Previous -->
      <button
        class="ctrl-btn icon-only"
        onclick={handlePrev}
        disabled={inTranscription ? !mainPreview?.available : !playbackStore.activeSong && playbackStore.queue.length === 0 && playbackStore.autoplayQueue.length === 0}
        aria-label={previousLabel}
        title={previousLabel}
      >
        <FluentIcon name="Previous" size={14} />
      </button>
    </div>

    <!-- Center Play/Pause Circle Button -->
    <div class="play-main-wrap">
      <button
        class="play-main-btn"
        class:transcription={inTranscription}
        class:playing={playing}
        onclick={togglePlay}
        disabled={mainPreview ? !mainPreview.available : !playbackStore.hasPlayableSong}
        title={playing ? t('player.pause') : t('player.play')}
        aria-label={playing ? t('player.pause') : t('player.play')}
      >
        <PlayPauseIcon {playing} waiting={!!mainPreview && waitingForMidi} size={16} />
      </button>
      {#if discoverBubble || transcriptionBubble}
        <button
          type="button"
          class="preview-bubble-btn"
          class:playing={bubblePlaying}
          onclick={() => transcriptionBubble ? transport.togglePlay() : discoveryPreviewStore.togglePlayPause()}
          title={bubbleLabel}
          aria-label={bubbleLabel}
          transition:previewBubble
        >
          <PlayPauseIcon
            playing={bubblePlaying}
            waiting={transcriptionBubble && waitingForMidi}
            size={10}
            duration={animationStore.isOff ? 0 : animationStore.timing * 1.4}
          />
        </button>
      {/if}
    </div>

    <!-- Right transport side: Next, Loop, Listen Mode (Headphones) -->
    <div class="transport-group">
      <!-- Next -->
      <button
        class="ctrl-btn icon-only"
        onclick={handleNext}
        disabled={inTranscription ? !mainPreview?.available : !playbackStore.canGoNext}
        aria-label={nextLabel}
        title={nextLabel}
      >
        <FluentIcon name="Next" size={14} />
      </button>

      <!-- Loop Mode -->
      <button
        class="ctrl-btn icon-only"
        class:active={looping}
        onclick={cycleLoopMode}
        aria-label={loopLabel}
        aria-pressed={inTranscription ? looping : undefined}
        title={loopLabel}
      >
        <LoopIcon mode={inTranscription ? undefined : playbackStore.loopMode} size={14} active={looping} />
      </button>

      <!-- Listen Mode toggle using Headphones icon -->
      <button
        class="ctrl-btn icon-only listen-btn"
        class:active={listening}
        disabled={inTranscription || playbackStore.listenModeLocked}
        aria-pressed={listening}
        aria-label={t('player.listenMode')}
        onclick={toggleListenMode}
        title={inTranscription ? t('converter.listenOnly') : playbackStore.listenModeLocked ? t('accessibility.locked') : listening ? t('player.listenModeActive') : t('player.listenModeInactive')}
      >
        <FluentIcon name="Headphones" size={16} filled={listening} />
      </button>
    </div>
  </div>

  <!-- Progress Bar (Grid MinWidth 400 with current, seekbar, total) -->
  <div class="seekbar-row">
    <span class="time-label current">
      {formatTime(isPreviewActive ? previewValue : seekValue)}
    </span>

    <div class="seek-slider-wrap">
      <Seekbar
        songId={seekKey}
        value={seekValue}
        max={seekMax || 100}
        disabled={original ? !original.available : seekingPreview ? !discoveryPreviewStore.duration : !playbackStore.activeSong}
        tinted={!!original || seekingPreview}
        bind:previewValue
        bind:isPreviewActive
        onseek={handleSeek}
        onchange={() => original?.endScrub()}
      />
    </div>

    <span class="time-label total">{formatTime(seekMax)}</span>
  </div>
</div>

<style>
  .main-playback-control {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    box-sizing: border-box;
    width: 100%;
    max-width: 500px;
    min-width: 260px;
    user-select: none;
  }

  .controls-row {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .transport-group {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .ctrl-btn {
    width: 32px;
    height: 32px;
    border-radius: 4px;
    background: transparent;
    border: none;
    color: var(--text-primary);
    opacity: 0.35;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: opacity var(--transition-normal, 0.22s cubic-bezier(0, 0, 0.2, 1)), color var(--transition-fast, 0.16s ease);
    padding: 0;
  }

  .ctrl-btn:is(:hover, :focus-visible):not(:disabled) {
    background: transparent;
    opacity: 1;
    color: var(--text-primary);
  }

  .ctrl-btn.active {
    color: var(--accent-color, var(--accent, #1DB954));
    opacity: 0.85;
  }

  .ctrl-btn.active:is(:hover, :focus-visible):not(:disabled) {
    color: var(--accent-color, var(--accent, #1DB954));
    opacity: 1;
  }

  .ctrl-btn:disabled,
  .ctrl-btn:disabled:hover {
    opacity: 0.22;
    cursor: not-allowed;
  }

  .listen-btn.active:not(:disabled) {
    color: var(--accent-color, var(--accent, #1DB954));
    opacity: 0.85;
  }

  .listen-btn.active:is(:hover, :focus-visible):not(:disabled) {
    color: var(--accent-color, var(--accent, #1DB954));
    opacity: 1;
  }

  .play-main-wrap {
    position: relative;
    isolation: isolate;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 32px;
    margin: 0 4px;
  }

  /* Spotify-style PlayPauseButton: 32x32 circular button */
  .play-main-btn {
    position: relative;
    z-index: 2;
    width: 32px;
    height: 32px;
    border-radius: 50%;
    background: var(--text-primary);
    color: var(--bg-primary);
    border: none;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: transform var(--transition-fast, 0.14s ease), background var(--transition-fast, 0.14s ease);
  }

  .play-main-btn:is(:hover, :focus-visible):not(:disabled) {
    transform: scale(1.06);
  }

  .play-main-btn:not(.transcription):is(:hover, :focus-visible):not(:disabled) {
    background: #ffffff;
  }

  .play-main-btn:active:not(:disabled) {
    transform: scale(0.96);
  }

  .play-main-btn:disabled {
    opacity: 0.35;
    cursor: not-allowed;
  }

  .play-main-btn.transcription,
  .preview-bubble-btn {
    background: var(--accent-color, var(--accent, #1DB954));
    color: var(--bg-app, #000000);
  }

  .preview-bubble-btn {
    position: absolute;
    right: -7px;
    bottom: -5px;
    z-index: 3;
    width: 20px;
    height: 20px;
    padding: 0;
    border-radius: 50%;
    border: none;
    box-shadow: 0 0 0 2px var(--bg-app, #000000);
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: transform var(--transition-fast, 0.14s ease), filter var(--transition-fast, 0.14s ease);
  }

  .preview-bubble-btn:is(:hover, :focus-visible):not(:disabled) {
    transform: scale(1.08);
  }

  .play-main-btn.transcription:is(:hover, :focus-visible):not(:disabled),
  .preview-bubble-btn:is(:hover, :focus-visible):not(:disabled) {
    filter: brightness(1.08);
  }

  .preview-bubble-btn:active {
    transform: scale(0.94);
  }

  .preview-bubble-btn:focus-visible {
    outline: 2px solid var(--accent-color, #1DB954);
    outline-offset: 2px;
  }

  .seekbar-row {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-width: 220px;
    max-width: 500px;
  }

  .time-label {
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    color: var(--text-primary);
    opacity: 0.7;
    min-width: 32px;
    height: 20px;
    line-height: 20px;
    text-align: center;
  }

  .seek-slider-wrap {
    flex: 1;
    display: flex;
    align-items: center;
  }
</style>
