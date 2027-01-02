<script lang="ts">
  import { untrack } from 'svelte';
  import { quadIn, quadOut } from 'svelte/easing';
  import { prefersReducedMotion } from 'svelte/motion';
  import type { TransitionConfig } from 'svelte/transition';
  import { animationStore } from '../../state/animationStore.svelte';
  import { discoveryPreviewStore } from '../../state/discoveryPreviewStore.svelte';
  import { converterStore } from '../../state/converterStore.svelte';
  import { playbackStore } from '../../state/playbackStore.svelte';
  import { t } from '../../i18n';
  import { versionName } from '../Converter/presentation';
  import { peekDiscoveryImage, resolveDiscoveryImage } from '../../utils/discoveryImage';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import GradientSweep from '../Common/GradientSweep.svelte';
  import OverflowText from '../Text/OverflowText.svelte';

  let isDiscoverPreviewPlaying = $derived(
    discoveryPreviewStore.isPlaying
  );
  const recording = $derived(!isDiscoverPreviewPlaying && converterStore.playerActive ? converterStore.draft : null);
  const status = $derived(recording ? converterStore.playerStatus : null);
  let holdingCompletion = $state(false);
  const coverProgress = $derived.by(() => {
    if (holdingCompletion) return 100;
    const run = converterStore.operation;
    if (!recording || !converterStore.operationMatchesSelection || !run) return null;
    // Keep the bar through pauses and model reloads, but skip download and upload progress.
    const paused = run.stage === 'paused' || run.stage === 'pausing';
    const resuming = run.fraction > 0 && (run.stage === 'verifying' || run.stage === 'loading');
    if (run.stage !== 'running' && !(run.versionId && (paused || resuming))) return null;
    return Math.max(0, Math.min(1, run.fraction)) * 100;
  });
  const activeBadge = $derived.by(() => {
    if (isDiscoverPreviewPlaying) return 'discover.previewing';
    if (!recording) return null;
    if (status) return status.label;
    return converterStore.version?.status === 'complete' ? 'converter.transcribed' : null;
  });
  let lastBadge = $state('discover.previewing');
  const badge = $derived(activeBadge ?? lastBadge);
  const badgeText = $derived(t(badge));
  const badgePercent = $derived(badge === 'converter.transcribed' ? '100%' : status?.percent);
  type BadgePart = 'badge-label' | 'badge-percent' | 'elapsed';
  const badgeWidths = $state<Partial<Record<BadgePart, number>>>({});

  // Hold the full bar and its percentage together only when the visible run finishes.
  const selectedVersionId = $derived(converterStore.version?.id);
  let previousRunId: string | undefined;
  $effect.pre(() => {
    const finished = activeBadge === 'converter.transcribed' && !!selectedVersionId && previousRunId === selectedVersionId;
    previousRunId = activeBadge === 'converter.transcribing' ? selectedVersionId : undefined;
    holdingCompletion = finished;
    if (!finished) return;
    const timer = setTimeout(() => { holdingCompletion = false; }, 1000);
    return () => clearTimeout(timer);
  });

  // Keep the outgoing icon and label in place while the badge slides away.
  $effect.pre(() => {
    if (activeBadge) lastBadge = activeBadge;
  });

  const elapsedLabel = $derived.by(() => {
    const elapsedMs = badge === 'converter.transcribed' ? converterStore.version?.elapsedMs : status?.elapsedMs;
    if (elapsedMs === undefined) return '';
    const elapsedSeconds = Math.floor(elapsedMs / 1000);
    const hours = Math.floor(elapsedSeconds / 3600);
    const minutes = Math.floor(elapsedSeconds / 60) % 60;
    const seconds = String(elapsedSeconds % 60).padStart(2, '0');
    if (hours) return t('converter.elapsedHours', { hours, minutes, seconds });
    if (minutes) return t('converter.elapsedMinutes', { minutes, seconds });
    return t('converter.elapsedSeconds', { seconds: elapsedSeconds });
  });

  const preview = converterStore.transport;
  let artistWidth = $state(0);
  const waiting = $derived(converterStore.playerTranscribing && preview.playRequested && preview.waiting);
  const reviewLabel = $derived.by(() => {
    const version = converterStore.version;
    if (!version || !preview.versionId || preview.effectiveMidiPercent === 0) return t('converter.original');
    const source = preview.effectiveMidiPercent < 100
      ? t('converter.audio') + ' + MIDI' : 'MIDI';
    const label = preview.extraVersionIds.length ? t('converter.combineTracks') : versionName(version, t);
    return `${label} · ${source}`;
  });
  let displayTitle = $derived(
    recording ? recording.name : isDiscoverPreviewPlaying && discoveryPreviewStore.item
      ? discoveryPreviewStore.item.title
      : (playbackStore.activeSong?.title || t('player.noSongPlaying'))
  );
  let displayArtist = $derived(
    recording ? reviewLabel : isDiscoverPreviewPlaying && discoveryPreviewStore.item
      ? (discoveryPreviewStore.credit || discoveryPreviewStore.sourceName)
      : (playbackStore.activeSong?.artist || t('player.unknownArtist'))
  );

  let readyCoverUrl = $state<string | null>(null);
  let coverToken = 0;

  $effect(() => {
    const token = ++coverToken;
    const isPreview = isDiscoverPreviewPlaying && !!discoveryPreviewStore.item;
    const previewSourceId = isPreview ? discoveryPreviewStore.sourceId : '';
    const previewRawUrl = isPreview ? (discoveryPreviewStore.item?.artwork ?? null) : null;
    const libraryUrl = !isPreview && !recording ? (playbackStore.activeSong?.coverArtUrl ?? null) : null;

    const preloadAndCommit = (url: string | null) => {
      if (token !== coverToken) return;
      if (!url) {
        if (untrack(() => readyCoverUrl) !== null) {
          readyCoverUrl = null;
        }
        return;
      }
      if (url === untrack(() => readyCoverUrl)) {
        return;
      }
      const img = new Image();
      const commit = () => {
        if (token !== coverToken) return;
        readyCoverUrl = url;
      };
      img.onload = () => {
        if (typeof img.decode === 'function') {
          void img.decode().catch(() => {}).finally(commit);
        } else {
          commit();
        }
      };
      img.onerror = () => {
        if (token !== coverToken) return;
        readyCoverUrl = null;
      };
      img.src = url;
    };

    if (isPreview) {
      if (!previewRawUrl) {
        preloadAndCommit(null);
      } else {
        const cached = peekDiscoveryImage(previewSourceId, previewRawUrl);
        if (cached) {
          preloadAndCommit(cached);
        } else {
          void resolveDiscoveryImage(previewSourceId, previewRawUrl, { priority: 'high' })
            .then((resolved) => {
              preloadAndCommit(resolved);
            })
            .catch(() => {
              preloadAndCommit(null);
            });
        }
      }
    } else {
      preloadAndCommit(libraryUrl);
    }

    return () => {
      if (token === coverToken) {
        coverToken++;
      }
    };
  });

  function getBaseTransitionDuration(): number {
    if (animationStore.isOff || animationStore.durationMs <= 0) return 0;
    if (typeof document !== 'undefined' && document.documentElement.classList.contains('no-animations')) {
      return 0;
    }
    if (typeof window !== 'undefined' && window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
      return 0;
    }
    return animationStore.durationMs;
  }

  function getTextSweepDuration(): number {
    const base = getBaseTransitionDuration();
    return base > 0 ? Math.round(base * 1.6) : 0;
  }

  function getCoverTransitionDuration(): number {
    const base = getBaseTransitionDuration();
    return base > 0 ? Math.round(base * 1.25) : 0;
  }

  function coverTransition(
    _node: Element,
    params: { easing: (t: number) => number; zIndex: number }
  ): TransitionConfig {
    const duration = getCoverTransitionDuration();
    if (duration <= 0) {
      return { duration: 0 };
    }
    return {
      duration,
      easing: params.easing,
      css: (value) => `opacity: ${value}; z-index: ${params.zIndex};`,
    };
  }

  function coverIn(node: Element): TransitionConfig {
    return coverTransition(node, { easing: quadOut, zIndex: 2 });
  }

  function coverOut(node: Element): TransitionConfig {
    return coverTransition(node, { easing: quadIn, zIndex: 1 });
  }

  const SWEEP_IN_MASK =
    'linear-gradient(to right, #000 0%, #000 39%, transparent 54%, transparent 100%)';
  const SWEEP_OUT_MASK =
    'linear-gradient(to right, transparent 0%, transparent 43%, #000 58%, #000 100%)';

  function buildSweepCss(mask: string, posPercent: number, extra: string): string {
    const pos = posPercent.toFixed(2);
    return (
      `${extra}` +
      ` -webkit-mask-image: ${mask}; mask-image: ${mask};` +
      ` -webkit-mask-size: 260% 100%; mask-size: 260% 100%;` +
      ` -webkit-mask-repeat: no-repeat; mask-repeat: no-repeat;` +
      ` -webkit-mask-position: ${pos}% 0%; mask-position: ${pos}% 0%;`
    );
  }

  function textSweep(
    _node: Element
  ): (options?: { direction: 'in' | 'out' }) => TransitionConfig {
    let startedIntro = false;

    return (options) => {
      const duration = getTextSweepDuration();
      if (duration <= 0) {
        return { duration: 0 };
      }

      const isOut = options?.direction === 'out';
      if (!isOut) {
        startedIntro = true;
        return {
          duration,
          easing: quadOut,
          css: (_t, u) => buildSweepCss(SWEEP_IN_MASK, u * 100, 'z-index: 2;'),
        };
      }

      // If interrupted mid-intro (rapid song skipping), retract smoothly with the intro mask
      // instead of swapping to the opposite mask mid-sweep.
      if (startedIntro) {
        return {
          duration,
          easing: quadOut,
          css: (_t, u) =>
            buildSweepCss(SWEEP_IN_MASK, u * 100, 'pointer-events: none; z-index: 1;'),
        };
      }

      // Normal outro from resting state: both in (u = 1 - quadOut(p)) and out (t = 1 - quadOut(p))
      // move in exact lockstep from 100% -> 0% in Svelte 5.
      return {
        duration,
        easing: quadOut,
        css: (t) =>
          buildSweepCss(SWEEP_OUT_MASK, t * 100, 'pointer-events: none; z-index: 1;'),
      };
    };
  }
</script>

{#snippet badgePart(part: BadgePart, value: string, role?: 'status' | 'timer')}
  <span class="text-sweep-host badge-part" style:width={badgeWidths[part] ? badgeWidths[part] + 'px' : undefined}>
    <span class="badge-measure" data-value={value} aria-hidden="true"
      bind:contentRect={null, (rect: DOMRectReadOnly) => badgeWidths[part] = rect.width}></span>
    {#key value}
      <span {role} class={part} transition:textSweep>{value}</span>
    {/key}
  </span>
{/snippet}

<div class="song-info-control">
  <div class={['cover-box', {
    progress: coverProgress !== null,
    completed: activeBadge === 'converter.transcribed'
  }]}
    role={coverProgress !== null ? 'progressbar' : undefined}
    aria-label={coverProgress !== null ? t(holdingCompletion ? 'converter.transcribed' : 'converter.transcribing') : undefined}
    aria-valuenow={coverProgress !== null ? Math.floor(coverProgress) : undefined}
    style:--cover-progress="{coverProgress ?? 0}%">
    <div class="cover-content">
      <div class={['note-icon-wrap', { hidden: !!readyCoverUrl }]}>
        <FluentIcon name="MusicNote2" size={24} filled={true} />
      </div>
      {#each readyCoverUrl ? [readyCoverUrl] : [] as src (src)}
        <img
          {src}
          alt={displayTitle}
          class="cover-img"
          in:coverIn
          out:coverOut
        />
      {/each}
    </div>
  </div>

  <div class={['info-stack', { 'has-badge': !!activeBadge }]}>
    <div class="text-sweep-host">
      {#key displayTitle}
        <div class="text-sweep-layer" transition:textSweep>
          <div class="title-text">
            <OverflowText
              text={displayTitle}
              hoverBehavior="loop"
              hoverTarget=".song-info-control"
              showTooltip="overflow"
              followCursor={false}
            />
          </div>
        </div>
      {/key}
    </div>
    <div class="text-sweep-host">
      {#key !!recording}
        <div class="text-sweep-layer artist-row" transition:textSweep>
          <div class="text-sweep-host artist-host"
            style:flex-basis={recording && artistWidth ? artistWidth + 'px' : undefined}
            style:--sweep-duration="{getTextSweepDuration()}ms">
            {#if recording}
              <!-- Preserve the fractional width when OverflowText removes its scrolling copy. -->
              <span class="artist-measure" aria-hidden="true"
                bind:contentRect={null, (rect: DOMRectReadOnly) => artistWidth = rect.width}>{displayArtist}</span>
            {/if}
            {#key displayArtist}
              <div class="text-sweep-layer" transition:textSweep>
                <div class="artist-text">
                  <OverflowText
                    text={displayArtist}
                    hoverBehavior="loop"
                    hoverTarget=".song-info-control"
                    showTooltip="overflow"
                    followCursor={false}
                  />
                </div>
              </div>
            {/key}
          </div>
          {#if recording && waiting}
            <span class="waiting" role="status" transition:textSweep>· {t('converter.waitingMidiShort')}</span>
          {/if}
        </div>
      {/key}
    </div>
    <div class="preview-badge-slot" aria-hidden={!activeBadge}>
      <div class="preview-badge-mask">
        <div class={['preview-badge', { interrupted: badge === 'converter.pending' }]}>
          {#if badge === 'discover.previewing'}
            <FluentIcon name="GlobeSearch" size={10} />
          {:else}
            <FluentIcon name="Transcription" size={10} filled />
          {/if}
          <div class="badge-line" style:--sweep-duration="{getTextSweepDuration()}ms">
            {@render badgePart('badge-label', badgeText, 'status')}
            {#if badgePercent}
              <GradientSweep visible={badge !== 'converter.transcribed' || holdingCompletion} reducedMotion={prefersReducedMotion.current}>
                <span class="badge-stat">{@render badgePart('badge-percent', badgePercent)}</span>
              </GradientSweep>
            {/if}
            {#if elapsedLabel}
              <span class="badge-stat">{@render badgePart('elapsed', elapsedLabel, converterStore.playerTranscribing ? 'timer' : undefined)}</span>
            {/if}
          </div>
        </div>
      </div>
    </div>
  </div>
</div>

<style>
  .song-info-control {
    display: flex;
    align-items: center;
    /* The status can use the gap before the transport without moving either column. */
    width: calc(100% + var(--player-column-gap, 0px));
    min-width: 0;
    overflow: hidden;
    user-select: none;
  }

  .cover-box {
    --cover-size: 56px;
    --cover-duration: var(--anim-slow);
    position: relative;
    width: var(--cover-size);
    height: var(--cover-size);
    min-width: 0;
    border-radius: 4px;
    background: var(--control-fill);
    border: none;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
    flex-shrink: 0;
    transition: width var(--cover-duration) cubic-bezier(0.4, 0, 0.2, 1), background-color var(--transition-normal);
  }

  .cover-box.completed {
    /* Match the percentage's GradientSweep duration, including its 120ms minimum. */
    --cover-duration: max(120ms, var(--anim-normal));
  }

  .cover-box.progress {
    width: 5px;
    background-color: var(--border-medium);
  }

  /* Drain across the whole expanding cover before resetting the entrance offset. */
  .cover-box::after {
    content: '';
    position: absolute;
    inset: auto 0 0;
    height: var(--cover-progress);
    border-radius: inherit;
    background: var(--accent-color);
    transform: translateY(100%);
    transition: height var(--cover-duration) ease-in-out, transform 0s var(--cover-duration);
  }

  .cover-box:where(.progress)::after {
    transform: translateY(0);
    /* Delay only the entrance. New progress values should respond immediately. */
    transition: height var(--transition-normal),
      transform var(--transition-normal) calc(var(--anim-slow) * 0.7);
  }

  /* Fade the artwork and fallback icon together without squeezing either. */
  .cover-content {
    position: relative;
    z-index: 1;
    width: var(--cover-size);
    height: 100%;
    flex-shrink: 0;
    display: grid;
    place-items: center;
    transition: opacity var(--transition-fast) calc(var(--cover-duration) * 0.55);
  }

  :where(.progress) .cover-content {
    opacity: 0;
    transition-delay: 0s;
  }

  .cover-img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    pointer-events: none;
  }

  .note-icon-wrap {
    color: var(--text-primary);
    opacity: 0.4;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: opacity var(--transition-slow, 0.25s ease);
  }

  .note-icon-wrap.hidden {
    opacity: 0;
  }

  .info-stack {
    display: flex;
    flex-direction: column;
    justify-content: center;
    margin-left: 14px;
    min-width: 0;
    flex: 1;
    overflow: hidden;
    position: relative;
    padding-right: 2px;
  }

  .text-sweep-host {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    width: 100%;
    min-width: 0;
    position: relative;
  }

  .info-stack > .text-sweep-host {
    max-width: calc(100% - var(--player-column-gap, 0px));
  }

  .artist-row {
    display: flex;
    align-items: center;
    gap: 4px;
    margin-top: 2px;
    font-size: 12px;
    line-height: 1.25;
  }

  .artist-measure, .badge-measure {
    position: absolute;
    width: max-content;
    visibility: hidden;
    white-space: nowrap;
  }

  .artist-host {
    max-width: 100%;
    transition: flex-basis var(--sweep-duration) cubic-bezier(0.3333, 0.6667, 0.6667, 1);
  }

  .waiting {
    flex-shrink: 0;
    white-space: nowrap;
  }

  .text-sweep-layer {
    grid-area: 1 / 1;
    width: 100%;
    min-width: 0;
    position: relative;
  }

  /* Anchor song info tooltips to the visible text, not the container */
  .title-text,
  .artist-text {
    width: fit-content;
    max-width: 100%;
  }

  .info-stack :global(.overflow-text) {
    width: fit-content;
  }

  .title-text {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-primary);
    line-height: 1.25;
  }

  .artist-text, .waiting {
    opacity: 0.6;
    color: var(--text-primary);
  }

  .preview-badge-slot {
    display: grid;
    grid-template-rows: 0fr;
    transition: grid-template-rows var(--transition-slow, 0.28s cubic-bezier(0.22, 1, 0.36, 1));
  }

  .has-badge .preview-badge-slot {
    grid-template-rows: 1fr;
  }

  .preview-badge-mask {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    min-height: 0;
    overflow: hidden;
    --preview-mask-bottom: transparent;
    -webkit-mask-image: linear-gradient(to bottom, #000 0%, #000 45%, var(--preview-mask-bottom) 100%);
    mask-image: linear-gradient(to bottom, #000 0%, #000 45%, var(--preview-mask-bottom) 100%);
    transition: --preview-mask-bottom var(--transition-slow, 0.28s cubic-bezier(0.22, 1, 0.36, 1));
  }

  .has-badge .preview-badge-mask {
    --preview-mask-bottom: #000;
  }

  .preview-badge {
    --badge-gap: 4px;
    display: flex;
    align-items: center;
    width: max-content;
    gap: var(--badge-gap);
    padding: 4px 0 2px;
    color: var(--accent-color, #1DB954);
    font-size: 9.5px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    line-height: 1;
    opacity: 0;
    transform: translateY(100%);
    transition:
      transform var(--transition-slow, 0.28s cubic-bezier(0.22, 1, 0.36, 1)),
      color var(--transition-normal),
      opacity var(--transition-normal, 0.22s ease);
  }

  .preview-badge.interrupted {
    color: var(--danger-color);
  }

  .has-badge .preview-badge {
    opacity: 1;
    transform: translateY(0);
  }

  .preview-badge span {
    text-box: trim-both cap alphabetic;
  }

  .badge-line {
    min-width: 0;
    display: flex;
    align-items: center;
  }

  .badge-part {
    width: auto;
    /* Clip the sweep horizontally without cutting off taller glyphs. */
    overflow-x: clip;
    transition: width var(--sweep-duration) cubic-bezier(0.3333, 0.6667, 0.6667, 1);
  }

  /* Measure only the incoming value, even while the old one is sweeping out. */
  .badge-measure::before { content: attr(data-value); }

  .badge-part > span:not(.badge-measure) {
    grid-area: 1 / 1;
    min-width: 0;
    white-space: nowrap;
  }

  .badge-stat {
    display: flex;
    align-items: center;
    flex-shrink: 0;
    gap: var(--badge-gap);
    padding-inline-start: var(--badge-gap);
    text-transform: none;
    letter-spacing: normal;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .badge-stat::before {
    content: '•';
  }

  @media (prefers-reduced-motion: reduce) {
    .artist-host,
    .badge-part,
    .cover-box,
    .cover-box::after,
    .cover-content,
    .note-icon-wrap,
    .preview-badge-slot,
    .preview-badge-mask,
    .preview-badge {
      transition: none;
    }
  }

  :global(.no-animations) .artist-host,
  :global(.no-animations) .badge-part,
  :global(.no-animations) .cover-box,
  :global(.no-animations) .cover-box::after,
  :global(.no-animations) .cover-content,
  :global(.no-animations) .note-icon-wrap,
  :global(.no-animations) .preview-badge-slot,
  :global(.no-animations) .preview-badge-mask,
  :global(.no-animations) .preview-badge {
    transition: none;
  }
</style>
