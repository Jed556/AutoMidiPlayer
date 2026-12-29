<script lang="ts">
  import { untrack } from 'svelte';
  import { quadIn, quadOut } from 'svelte/easing';
  import type { TransitionConfig } from 'svelte/transition';
  import { animationStore } from '../../state/animationStore.svelte';
  import { discoveryPreviewStore } from '../../state/discoveryPreviewStore.svelte';
  import { converterStore } from '../../state/converterStore.svelte';
  import { playbackStore } from '../../state/playbackStore.svelte';
  import { t } from '../../i18n';
  import { peekDiscoveryImage, resolveDiscoveryImage } from '../../utils/discoveryImage';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import OverflowText from '../Common/OverflowText.svelte';

  let isDiscoverPreviewPlaying = $derived(
    discoveryPreviewStore.isPlaying
  );
  const recording = $derived(converterStore.playerActive ? converterStore.draft : null);
  const status = $derived(converterStore.playerStatus);
  let infoWidth = $state(0);
  let artistWidth = $state(0);
  const compact = $derived(infoWidth > 0 && infoWidth < 260);
  const statusText = $derived((compact && status?.brief) || status?.label || '');
  // Sweep between messages, but let a running clock update in place.
  const statusKey = $derived(statusText.replace(/\d+/g, '#'));
  const showBadge = $derived(isDiscoverPreviewPlaying || converterStore.playerTranscribing);
  let transcriptionBadge = $state(false);

  // Keep the outgoing icon and label in place while the badge slides away.
  $effect.pre(() => {
    if (showBadge) transcriptionBadge = converterStore.playerTranscribing;
  });

  const preview = converterStore.transport;
  const reviewLabel = $derived.by(() => {
    const version = converterStore.version;
    if (!version || !preview.versionId || preview.effectiveMidiPercent === 0) return t('converter.original');
    const source = preview.effectiveMidiPercent < 100
      ? t('converter.audio') + ' + MIDI' : 'MIDI';
    const label = preview.extraVersionIds.length ? t('converter.combineTracks') : `V${version.number}`;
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

<div class="song-info-control">
  <div class="cover-box">
    <div class="note-icon-wrap" class:hidden={!!readyCoverUrl}>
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

  <div class="info-stack" class:has-badge={showBadge} bind:clientWidth={infoWidth}>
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
        <div class="text-sweep-layer artist-row" class:tight={recording && infoWidth > 0 && infoWidth < 200} transition:textSweep>
          <div class="text-sweep-host artist-host"
            style:flex-basis={recording && artistWidth ? artistWidth + 'px' : undefined}
            style:--sweep-duration="{getTextSweepDuration()}ms">
            {#if recording}
              <!-- Match the incoming label exactly. Rounding can resize OverflowText again
                   when it removes its scrolling copy at the end of a transcription sweep. -->
              <span class="artist-measure" aria-hidden="true"
                bind:contentRect={null, rect => artistWidth = rect.width}>{displayArtist}</span>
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
          {#if status}
            <div class="preview-status" role="status" transition:textSweep>
              {#if status.percent}<span class="percent">{status.percent}</span>{/if}
              {#if statusText}
                <span class="status-label">
                  {#key statusKey}
                    <span class="status-copy" transition:textSweep>
                      <OverflowText text={statusText} showTooltip={false} />
                    </span>
                  {/key}
                </span>
              {/if}
            </div>
          {/if}
        </div>
      {/key}
    </div>
    <div class="preview-badge-slot" aria-hidden={!showBadge}>
      <div class="preview-badge-mask">
        <div class="preview-badge">
          <FluentIcon name={transcriptionBadge ? 'ArrowSync' : 'GlobeSearch'} size={10} />
          <span>{transcriptionBadge ? t('converter.transcribing') : t('discover.previewing')}</span>
        </div>
      </div>
    </div>
  </div>
</div>

<style>
  .song-info-control {
    display: flex;
    align-items: center;
    width: 100%;
    min-width: 0;
    overflow: hidden;
    user-select: none;
  }

  .cover-box {
    position: relative;
    width: 56px;
    height: 56px;
    min-width: 56px;
    min-height: 56px;
    aspect-ratio: 1 / 1;
    border-radius: 4px;
    background: var(--control-fill);
    border: none;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
    flex-shrink: 0;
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

  .artist-row {
    display: flex;
    align-items: center;
    gap: 5px;
    margin-top: 2px;
    font-size: 12px;
    line-height: 1.25;
  }

  .artist-measure {
    position: absolute;
    width: max-content;
    visibility: hidden;
    white-space: nowrap;
  }

  /* Only measured source labels interpolate. Library artists retain their full, automatic basis. */
  .artist-host {
    max-width: 100%;
    transition: flex-basis var(--sweep-duration) cubic-bezier(0.3333, 0.6667, 0.6667, 1);
  }

  .artist-host:has(+ .preview-status) { max-width: 64%; }

  .artist-row.tight {
    font-size: 11px;
    gap: 3px;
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

  .preview-status {
    display: flex;
    align-items: center;
    gap: inherit;
    flex-shrink: 0;
    max-width: 64%;
    min-width: 0;
    font-variant-numeric: tabular-nums;
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .preview-status::before { content: '·'; }
  .percent { color: var(--accent-color); font-weight: 600; }
  .status-label { min-width: 0; display: grid; grid-template-columns: minmax(0, 1fr); }
  .status-copy { grid-area: 1 / 1; min-width: 0; display: flex; align-items: center; }

  .artist-text {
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
    display: flex;
    align-items: center;
    gap: 4px;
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
      opacity var(--transition-normal, 0.22s ease);
  }

  .has-badge .preview-badge {
    opacity: 1;
    transform: translateY(0);
  }

  .preview-badge span {
    text-box: trim-both cap alphabetic;
  }

  @media (prefers-reduced-motion: reduce) {
    .artist-host,
    .note-icon-wrap,
    .preview-badge-slot,
    .preview-badge-mask,
    .preview-badge {
      transition: none;
    }
  }

  :global(.no-animations) .artist-host,
  :global(.no-animations) .note-icon-wrap,
  :global(.no-animations) .preview-badge-slot,
  :global(.no-animations) .preview-badge-mask,
  :global(.no-animations) .preview-badge {
    transition: none;
  }
</style>
