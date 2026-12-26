<script lang="ts">
  import type { TransitionConfig } from 'svelte/transition';
  import { animationStore } from '../../state/animationStore.svelte';
  import { discoveryPreviewStore } from '../../state/discoveryPreviewStore.svelte';
  import { playbackStore } from '../../state/playbackStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import { t } from '../../i18n';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import PlayPauseIcon from '../Icons/PlayPauseIcon.svelte';
  import LoopIcon from '../Icons/LoopIcon.svelte';
  import Seekbar from './Seekbar.svelte';

  let previewValue = $state(0);
  let isPreviewActive = $state(false);
  let shouldShowPreviewBubble = $derived(
    discoveryPreviewStore.isPlaying || (uiStore.activeTab === 'discover' && discoveryPreviewStore.hasPreview)
  );
  let previewBubbleVisible = $state(false);
  // The seekbar follows the preview while a Discovery preview is actively playing.
  let seekingPreview = $derived(discoveryPreviewStore.isPlaying);
  let seekValue = $derived(seekingPreview ? discoveryPreviewStore.position : playbackStore.currentTimeSeconds);
  let seekMax = $derived(seekingPreview ? discoveryPreviewStore.duration : playbackStore.durationSeconds);
  let seekKey = $derived(
    seekingPreview
      ? `preview:${discoveryPreviewStore.sourceId}:${discoveryPreviewStore.item?.id ?? ''}`
      : playbackStore.activeSong?.id
  );

  function handleSeek(value: number, options?: { immediate?: boolean }) {
    if (seekingPreview) discoveryPreviewStore.seek(value);
    else playbackStore.seek(value, options);
  }

  $effect(() => {
    previewBubbleVisible = shouldShowPreviewBubble;
  });

  $effect(() => {
    if (playbackStore.isPlaying && discoveryPreviewStore.hasPreview) {
      discoveryPreviewStore.stop();
    }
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
    if (!playbackStore.isPlaying && discoveryPreviewStore.hasPreview) {
      discoveryPreviewStore.stop();
    }
    playbackStore.togglePlay();
  }

  function handlePrev() {
    playbackStore.prevTrack();
  }

  function handleNext() {
    playbackStore.nextTrack();
  }

  function toggleShuffle() {
    playbackStore.toggleShuffle();
  }

  function cycleLoopMode() {
    playbackStore.cycleLoopMode();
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
        class:active={playbackStore.isAutoplayActive}
        onclick={toggleAutoplay}
        disabled={playbackStore.isAutoplayDisabledByLoop}
        aria-label={playbackStore.isAutoplayDisabledByLoop ? t('player.autoplayDisabledByLoop') : (playbackStore.isAutoplay ? t('player.autoplayOn') : t('player.autoplayOff'))}
        aria-pressed={playbackStore.isAutoplayActive}
        title={playbackStore.isAutoplayDisabledByLoop ? t('player.autoplayDisabledByLoop') : (playbackStore.isAutoplay ? t('player.autoplayOn') : t('player.autoplayOff'))}
      >
        <FluentIcon name="Autoplay" size={16} active={playbackStore.isAutoplayActive} />
      </button>

      <!-- Shuffle -->
      <button
        class="ctrl-btn icon-only"
        class:active={playbackStore.isShuffled}
        onclick={toggleShuffle}
        disabled={playbackStore.queue.length <= 1 && !playbackStore.isAutoplayActive}
        title={playbackStore.isShuffled ? t('player.shuffleOn') : t('player.shuffleOff')}
      >
        <FluentIcon name="Shuffle" size={14} active={playbackStore.isShuffled} />
      </button>

      <!-- Previous -->
      <button
        class="ctrl-btn icon-only"
        onclick={handlePrev}
        disabled={!playbackStore.activeSong && playbackStore.queue.length === 0 && playbackStore.autoplayQueue.length === 0}
        title={t('player.previous')}
      >
        <FluentIcon name="Previous" size={14} />
      </button>
    </div>

    <!-- Center Play/Pause Circle Button -->
    <div class="play-main-wrap">
      <button
        class="play-main-btn"
        class:playing={playbackStore.isPlaying}
        onclick={togglePlay}
        disabled={!playbackStore.hasPlayableSong}
        title={playbackStore.isPlaying ? t('player.pause') : t('player.play')}
      >
        <PlayPauseIcon playing={playbackStore.isPlaying} size={16} />
      </button>
      {#if previewBubbleVisible}
        <button
          type="button"
          class="preview-bubble-btn"
          class:playing={discoveryPreviewStore.isPlaying}
          onclick={() => discoveryPreviewStore.togglePlayPause()}
          title={discoveryPreviewStore.isPlaying ? t('discover.pausePreview') : t('discover.playPreview')}
          aria-label={discoveryPreviewStore.isPlaying ? t('discover.pausePreview') : t('discover.playPreview')}
          transition:previewBubble
        >
          <PlayPauseIcon
            playing={discoveryPreviewStore.isPlaying}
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
        disabled={!playbackStore.canGoNext}
        title={t('player.next')}
      >
        <FluentIcon name="Next" size={14} />
      </button>

      <!-- Loop Mode -->
      <button
        class="ctrl-btn icon-only"
        class:active={playbackStore.loopMode !== 'off'}
        onclick={cycleLoopMode}
        title={t('player.loopMode', { mode: t('player.loop' + (playbackStore.loopMode === 'single' ? 'Single' : playbackStore.loopMode === 'all' ? 'All' : 'Off')) })}
      >
        <LoopIcon mode={playbackStore.loopMode} size={14} active={playbackStore.loopMode !== 'off'} />
      </button>

      <!-- Listen Mode toggle using Headphones icon -->
      <button
        class="ctrl-btn icon-only listen-btn"
        class:active={playbackStore.isListenMode}
        disabled={playbackStore.listenModeLocked}
        aria-pressed={playbackStore.isListenMode}
        aria-label={t('player.listenMode')}
        onclick={toggleListenMode}
        title={playbackStore.listenModeLocked ? t('accessibility.locked') : playbackStore.isListenMode ? t('player.listenModeActive') : t('player.listenModeInactive')}
      >
        <FluentIcon name="Headphones" size={16} filled={playbackStore.isListenMode} />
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
        disabled={seekingPreview ? !discoveryPreviewStore.duration : !playbackStore.activeSong}
        tinted={seekingPreview}
        bind:previewValue
        bind:isPreviewActive
        onseek={handleSeek}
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
    background: #ffffff;
  }

  .play-main-btn:active:not(:disabled) {
    transform: scale(0.96);
  }

  .play-main-btn:disabled {
    opacity: 0.35;
    cursor: not-allowed;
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
    background: var(--accent-color, var(--accent, #1DB954));
    color: var(--bg-app, #000000);
    box-shadow: 0 0 0 2px var(--bg-app, #000000);
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: transform var(--transition-fast, 0.14s ease), filter var(--transition-fast, 0.14s ease);
  }

  .preview-bubble-btn:is(:hover, :focus-visible) {
    transform: scale(1.08);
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
