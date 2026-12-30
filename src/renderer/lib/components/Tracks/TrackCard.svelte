<script lang="ts">
  import { playbackStore } from '../../state/playbackStore.svelte';
  import { t } from '../../i18n';
  import type { TrackRow } from '../../utils/trackList';
  import Slider from '../Common/Slider.svelte';
  import GradientSweep from '../Common/GradientSweep.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import TrackDetailsButton from './TrackDetailsButton.svelte';
  import { trackDetails, type trackSummary } from './trackDetails';

  let { row, first, isExpanded, open, summary, interacted, measureTrack, onexpand, onmute }: {
    row: TrackRow;
    first: boolean;
    isExpanded: boolean;
    open: number;
    summary: ReturnType<typeof trackSummary>;
    interacted: boolean;
    measureTrack: (node: HTMLElement, isFirst: () => boolean) => void;
    onexpand: (index: number) => void;
    onmute: (index: number, muted: boolean) => void;
  } = $props();

  const track = $derived(row.track);
  const trackIndex = $derived(track.index);
  const trackVol = $derived(playbackStore.getTrackLevel(track));
  const isMuted = $derived(trackVol === 0);
  const isTrackSounding = $derived(playbackStore.isPlaying && !isMuted && playbackStore.activeTrackIds.has(trackIndex));
  const hasOverflow = $derived(!summary.volume || !summary.blackKeys || !summary.duration || !summary.frequent);

  function setVolume(value: number) {
    void playbackStore.setTrackVolume(trackIndex, value);
  }

  function activate(event: MouseEvent | KeyboardEvent) {
    if ((event.target as HTMLElement | null)?.closest('button')) return;
    if (event instanceof KeyboardEvent) {
      if (event.key !== 'Enter' && event.key !== ' ') return;
      event.preventDefault();
    }
    onexpand(trackIndex);
  }
</script>

{#snippet volumeControl(tooltipOnDragOnly: boolean)}
  <button
    type="button"
    class="track-vol-btn"
    onclick={() => onmute(trackIndex, !isMuted)}
    title={trackVol === 0 ? t('tracks.unmuteTrackAudio') : t('tracks.muteTrackAudio')}
  >
    <FluentIcon
      name={trackVol === 0 ? 'Volume0' : trackVol < 0.5 ? 'Volume1' : 'Volume2'}
      size={14}
    />
  </button>
  <div class="track-slider-container">
    <Slider
      min={0}
      max={1}
      step={0.01}
      smooth={true}
      value={trackVol}
      oninput={setVolume}
      onchange={setVolume}
      formatTooltip={(v) => `${Math.round(v * 100)}%`}
      {tooltipOnDragOnly}
    />
  </div>
  <span class="track-vol-pct">{Math.round(trackVol * 100)}%</span>
{/snippet}

{#snippet stats(overflow: boolean)}
  <GradientSweep visible={summary.blackKeys !== overflow} direction="horizontal" collapseMargin="left" marginAmount="16px">
    <div class="track-stat stat-black-keys" title={t('tracks.blackKeysTooltip')}>
      <span class="stat-label">{t('tracks.blackKeys')}</span>
      <span class="stat-num">{Math.round(track.blackKeyRatio ?? 0)}%</span>
    </div>
  </GradientSweep>

  <GradientSweep visible={summary.duration !== overflow} direction="horizontal" collapseMargin="left" marginAmount="16px">
    <div class="track-stat stat-duration" title={t('tracks.avgDurationTooltip')}>
      <span class="stat-label">{t('tracks.avgDuration')}</span>
      <span class="stat-num">{Math.round(track.avgDurationMs ?? track.avgDuration ?? 0)}ms</span>
    </div>
  </GradientSweep>

  <GradientSweep visible={summary.frequent !== overflow} direction="horizontal" collapseMargin="left" marginAmount="16px">
    <div class="track-stat stat-frequent" title={t('tracks.frequentTooltip')}>
      <span class="stat-label">{t('tracks.frequent')}</span>
      <span class="stat-num">{Math.round(track.frequentNotesRatio ?? track.frequentRatio ?? 0)}%</span>
    </div>
  </GradientSweep>
{/snippet}

<div class={['track-item', { muted: isMuted }]} {@attach node => measureTrack(node, () => first)}>

  <div
    class={['track-card', { 'active-glow': isTrackSounding }]}
    role="button"
    tabindex="0"
    aria-expanded={isExpanded}
    onclick={activate}
    onkeydown={activate}
  >
    <div class="track-card-row">

      <div class="track-num">{row.number.toString().padStart(2, '0')}</div>

      <div class="track-identity">
        <button
          class={['fluent-switch', { checked: !isMuted, interacted }]}
          onclick={(e) => {
            e.stopPropagation();
            onmute(trackIndex, !isMuted);
          }}
          title={t('tracks.trackMuteTooltip')}
          aria-label={t('tracks.trackMuteTooltip')}
          role="switch"
          aria-checked={!isMuted}
        >
          <div class="switch-thumb"></div>
        </button>

        <div class="name-instrument-stack">
          <span class="track-title">{track.name || t('tracks.trackNum', { num: row.number })}</span>
          {#if track.instrument || track.instrumentName}
            <span class="track-instrument">{track.instrument || track.instrumentName}</span>
          {/if}
        </div>
      </div>

      <GradientSweep visible={summary.volume} direction="horizontal">
        <div
          class="track-volume-wrap"
          role="presentation"
          onclick={(e) => e.stopPropagation()}
          onkeydown={(e) => e.stopPropagation()}
          title={t('tracks.trackVolumeTooltip')}
        >
          {@render volumeControl(true)}
        </div>
      </GradientSweep>

      <div class="stats-group">
        <div class="track-stat stat-playable" title={t('tracks.notesStatTooltip')}>
          <span class="stat-label">{t('tracks.playable')}</span>
          <span class="stat-num">{playbackStore.getTrackPlayablePercentage(track)}%</span>
        </div>

        <div class="track-stat stat-notes" title={t('tracks.totalNotesTooltip')}>
          <span class="stat-label">{t('tracks.notes')}</span>
          <span class="stat-num">{track.noteCount || track.notes?.length || 0}</span>
        </div>
        {@render stats(false)}
      </div>

      <TrackDetailsButton expanded={isExpanded} label={t('tracks.toggleDetails')} onclick={event => {
        event.stopPropagation();
        onexpand(trackIndex);
      }} />
    </div>
  </div>

  <!-- Keep one natural panel for measurement while all rows are collapsed. -->
  {#if isExpanded || open > 0 || first}
    {@render details()}
  {/if}
</div>

{#snippet details()}
  {const { timing, pitch } = $derived(trackDetails(track, playbackStore.durationSeconds))}
  <div
    class={['accordion-track', { expanded: isExpanded && open > 0 }]}
    inert={!isExpanded}
    style:grid-template-rows={`${open}fr`}
  >
    <div class="accordion-inner">
      <div class="expanded-panel">
        <div class="range-row">
          <span class="range-title">{t('tracks.timeRange')}</span>
          <div class="range-bar-track">
            <div
              class="range-bar-fill"
              style="--target-left: {timing.startPct}%; --target-width: {timing.widthPct}%;"
            ></div>
          </div>
          <span class="range-time">{timing.display}</span>
        </div>

        <div class="range-row">
          <span class="range-title">{t('tracks.pitchRange')}</span>
          <div class="range-bar-track">
            <div
              class="range-bar-fill pitch"
              style="--target-left: {pitch.startPct}%; --target-width: {pitch.widthPct}%;"
            ></div>
          </div>
          <span class="range-time">
            {pitch.display}
            <span class="range-avg">({pitch.avgDisplay})</span>
          </span>
        </div>

        <!-- Overflow Section (reveals with sweep down gradient, smoothly adjusting accordion height) -->
        <GradientSweep visible={hasOverflow} direction="vertical" gradientLength="24px">
          <div class="overflow-row">

            {#if !summary.volume}
              <div class="overflow-vol-block">
                <div
                  class="range-vol-expanded"
                  role="presentation"
                  onclick={(e) => e.stopPropagation()}
                  onkeydown={(e) => e.stopPropagation()}
                >
                  {@render volumeControl(false)}
                </div>
              </div>
            {:else}
              <div class="overflow-title-spacer">
                <span class="range-title">{t('tracks.details') || 'Details'}</span>
              </div>
            {/if}
            <div class="overflow-stats-block">
              {@render stats(true)}
            </div>
          </div>
        </GradientSweep>
      </div>
    </div>
  </div>
{/snippet}

<style>
  .track-item {
    display: flex;
    flex-direction: column;
    position: relative;
    width: 100%;
    opacity: 1;
    transition: opacity var(--transition-normal, 0.22s cubic-bezier(0, 0, 0.2, 1));
    will-change: opacity;
  }

  .track-item.muted {
    opacity: 0.55;
  }

  /* Card matching WPF Border */
  .track-card {
    position: relative;
    border: 1px solid var(--card-stroke);
    border-radius: 6px;
    background: var(--card-bg);
    box-shadow: var(--card-shadow);
    display: flex;
    flex-direction: column;
    overflow: hidden;
    z-index: 2;
    cursor: pointer;
    width: 100%;
    box-sizing: border-box;
    container-type: inline-size;
    container-name: track-card;
    transition: background var(--transition-fast, 0.14s ease),
                border-color var(--transition-fast, 0.14s ease),
                box-shadow var(--transition-fast, 0.14s ease);
  }

  .track-card:hover {
    background: var(--card-hover-bg);
    border-color: var(--card-stroke-hover);
    box-shadow: var(--card-shadow-hover);
  }

  .track-card:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }

  /* Note Played Active Glow matching WPF DropShadowEffect */
  .track-card.active-glow {
    border-color: var(--accent);
    box-shadow: 0 0 16px var(--accent-glow);
  }

  .track-card-row {
    display: flex;
    align-items: center;
    padding: 12px 14px;
    gap: 16px;
    width: 100%;
    box-sizing: border-box;
    min-width: 0;
  }

  .track-num {
    font-size: 16px;
    font-weight: 700;
    color: var(--text-primary);
    opacity: 0.3;
    min-width: 24px;
  }

  /* Green Toggle Switch matching WPF ToggleSwitch */
  .track-identity {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 110px;
    flex: 1 1 auto;
    overflow: hidden;
  }

  .fluent-switch {
    width: 40px;
    height: 20px;
    border-radius: 10px;
    background: var(--switch-bg);
    border: 1px solid var(--switch-border);
    position: relative;
    cursor: pointer;
    transition: background var(--transition-fast, 0.18s cubic-bezier(0.1, 0.9, 0.2, 1)),
                border-color var(--transition-fast, 0.18s cubic-bezier(0.1, 0.9, 0.2, 1));
    padding: 0;
    outline: none;
    flex-shrink: 0;
  }

  .fluent-switch:hover {
    background: var(--switch-hover-bg);
    border-color: var(--switch-hover-border);
  }

  .fluent-switch.checked {
    background: var(--accent-color, var(--accent, #1DB954));
    border-color: var(--accent-color, var(--accent, #1DB954));
  }

  .fluent-switch.checked:hover {
    background: var(--accent-color, var(--accent, #1DB954));
    border-color: var(--accent-color, var(--accent, #1DB954));
    filter: brightness(1.06);
  }

  .switch-thumb {
    width: 14px;
    height: 14px;
    position: absolute;
    top: 2px;
    left: 2px;
    transform: translateX(0);
    transition: transform var(--transition-normal, 0.2s cubic-bezier(0.2, 0.9, 0.3, 1));
    will-change: transform;
    pointer-events: none;
  }

  .fluent-switch.checked .switch-thumb {
    transform: translateX(20px);
  }

  /* Inner visual circle that handles the stretch/smear without interrupting translation */
  .switch-thumb::before {
    content: '';
    display: block;
    width: 100%;
    height: 100%;
    border-radius: 7px;
    background: var(--switch-thumb-off, #CECECE);
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.35);
    transform-origin: center center;
    transform: scale(1, 1);
    will-change: transform;
    transition: background-color var(--transition-fast, 0.15s ease);
  }

  .fluent-switch:hover:not(.checked) .switch-thumb::before {
    background: var(--switch-thumb-off-hover, #FFFFFF);
  }

  .fluent-switch.checked .switch-thumb::before {
    background: var(--switch-thumb-checked, #000000);
  }

  /* Pure scale smear keyframes - independent of translation for silky 60/120fps glide */
  @keyframes thumb-smear-on {
    0% {
      transform: scale(1, 1);
    }
    40% {
      transform: scale(1.36, 0.9);
    }
    100% {
      transform: scale(1, 1);
    }
  }

  @keyframes thumb-smear-off {
    0% {
      transform: scale(1, 1);
    }
    40% {
      transform: scale(1.36, 0.9);
    }
    100% {
      transform: scale(1, 1);
    }
  }

  /* Only run the smear stretch animation on user toggle */
  .fluent-switch.interacted.checked .switch-thumb::before {
    animation: thumb-smear-on var(--anim-duration, 0.2s) cubic-bezier(0.2, 0.9, 0.3, 1);
  }

  .fluent-switch.interacted:not(.checked) .switch-thumb::before {
    animation: thumb-smear-off var(--anim-duration, 0.2s) cubic-bezier(0.2, 0.9, 0.3, 1);
  }


  .name-instrument-stack {
    display: flex;
    flex-direction: column;
    justify-content: center;
    min-height: 34px;
    min-width: 0;
    overflow: hidden;
  }

  .track-title {
    font-size: 13.5px;
    line-height: 18px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .track-instrument {
    font-size: 11px;
    line-height: 15px;
    color: var(--text-secondary);
    opacity: 0.7;
    margin-top: 1px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  /* Statistics matching WPF SimpleStackPanel */
  .stats-group {
    display: flex;
    align-items: center;
    gap: 0;
    margin-left: auto;
    flex-shrink: 0;
  }

  .stats-group .stat-notes {
    margin-left: 16px;
  }

  .track-stat {
    display: flex;
    flex-direction: column;
    align-items: center;
    min-width: 50px;
  }

  .stat-label {
    font-size: 10px;
    color: var(--text-primary);
    opacity: 0.6;
    white-space: nowrap;
  }

  .stat-num {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
    margin-top: 2px;
    white-space: nowrap;
  }

  /* Overflow section in accordion details */
  .overflow-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    width: 100%;
    min-height: 36px;
    box-sizing: border-box;
  }

  .overflow-vol-block {
    display: flex;
    align-items: center;
    flex: 1;
    min-width: 160px;
    max-width: 520px;
  }

  .overflow-title-spacer {
    display: flex;
    align-items: center;
  }

  .overflow-stats-block {
    display: flex;
    align-items: center;
    margin-left: auto;
    flex-shrink: 0;
  }

  .overflow-stats-block .track-stat {
    display: flex;
    flex-direction: column;
    align-items: center;
    min-width: 50px;
  }

  .overflow-stats-block .stat-label {
    font-size: 10px;
    color: var(--text-primary);
    opacity: 0.6;
    white-space: nowrap;
  }

  .overflow-stats-block .stat-num {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
    margin-top: 2px;
    white-space: nowrap;
  }

  @container track-card (max-width: 560px) {
    .overflow-row {
      gap: 12px;
    }
  }

  @container track-card (max-width: 480px) {
    .track-card-row {
      padding: 10px 10px;
      gap: 10px;
    }
    .track-identity {
      gap: 8px;
    }
  }


  /* Accordion Slide-Down matching WPF ScaleY + Opacity Storyboards */
  .accordion-track {
    display: grid;
    position: relative;
    margin-top: -4px;
    z-index: 1;
  }

  .accordion-inner {
    min-height: 0;
    overflow: hidden;
    --accordion-mask: transparent;
    -webkit-mask-image: linear-gradient(
      to bottom,
      #000000 0%,
      #000000 calc(100% - 24px),
      var(--accordion-mask, #000000) 100%
    );
    mask-image: linear-gradient(
      to bottom,
      #000000 0%,
      #000000 calc(100% - 24px),
      var(--accordion-mask, #000000) 100%
    );
    -webkit-mask-size: 100% 100%;
    mask-size: 100% 100%;
    -webkit-mask-repeat: no-repeat;
    mask-repeat: no-repeat;
    transition: --accordion-mask var(--transition-slow, 0.25s cubic-bezier(0.1, 0.9, 0.2, 1));
  }

  .accordion-track.expanded .accordion-inner {
    --accordion-mask: #000000;
  }

  .expanded-panel {
    border: 1px solid var(--card-inset-stroke);
    border-top: none;
    border-radius: 0 0 6px 6px;
    padding: 12px 16px 14px 16px;
    background: var(--card-inset-bg);
    box-shadow: var(--card-inset-shadow);
    display: flex;
    flex-direction: column;
    gap: 10px;
    opacity: 0;
    transform: translateY(-8px);
    transition: opacity var(--transition-normal, 0.2s cubic-bezier(0.1, 0.9, 0.2, 1)),
                transform var(--transition-slow, 0.25s cubic-bezier(0.1, 0.9, 0.2, 1));
  }

  .accordion-track.expanded .expanded-panel {
    opacity: 1;
    transform: translateY(0);
  }

  .range-row {
    display: flex;
    align-items: center;
    gap: 12px;
    font-size: 11.5px;
  }

  .range-title {
    width: 90px;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .range-bar-track {
    flex: 1;
    height: 5px;
    border-radius: 3px;
    background: var(--track-groove-bg);
    position: relative;
    overflow: hidden;
  }

  .range-bar-fill {
    position: absolute;
    top: 0;
    bottom: 0;
    background: var(--accent);
    border-radius: 2px;
    left: 0%;
    width: 0%;
    opacity: 0;
    transition: left var(--transition-fast, 0.15s ease),
                width var(--transition-fast, 0.15s ease),
                opacity var(--transition-fast, 0.1s ease);
  }

  .range-bar-fill.pitch {
    background: #00cc99; /* WPF color: #00cc99 mint/teal */
  }

  /* Linear bars animate to move from the left along with the offset */
  .accordion-track.expanded .range-bar-fill {
    left: var(--target-left);
    width: var(--target-width);
    opacity: 1;
    transition: left var(--transition-slow, 0.45s cubic-bezier(0.16, 1, 0.3, 1)),
                width var(--transition-slow, 0.45s cubic-bezier(0.16, 1, 0.3, 1)),
                opacity var(--transition-normal, 0.2s ease);
  }

  .range-time {
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    color: var(--text-secondary);
    min-width: 90px;
    text-align: right;
    flex-shrink: 0;
  }

  .range-avg {
    font-size: 10px;
    opacity: 0.65;
    font-weight: 400;
    margin-left: 2px;
  }

  /* Track Volume Mixer Controls */
  .track-volume-wrap {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 120px;
    max-width: 160px;
    flex-shrink: 0;
  }

  .track-slider-container {
    flex: 1;
    min-width: 60px;
  }

  .range-vol-expanded {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    max-width: 100%;
  }

  .track-vol-btn {
    background: transparent;
    border: none;
    color: var(--text-primary);
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 2px;
    opacity: 0.6;
    border-radius: 4px;
    flex-shrink: 0;
    transition: opacity var(--transition-fast), color var(--transition-fast);
  }

  .track-vol-btn:hover {
    opacity: 1;
    color: var(--accent-color, var(--accent, #1DB954));
  }

  .muted .track-vol-btn {
    color: var(--danger-color);
    opacity: 1;
  }

  .track-vol-pct {
    font-size: 10.5px;
    font-variant-numeric: tabular-nums;
    color: var(--text-secondary);
    min-width: 28px;
    text-align: right;
    flex-shrink: 0;
  }
</style>
