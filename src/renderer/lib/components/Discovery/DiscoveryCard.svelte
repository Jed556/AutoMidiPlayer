<script lang="ts">
  import { tick } from 'svelte';
  import { animationStore } from '../../state/animationStore.svelte';
  import type { DiscoverySong } from '../../utils/discoveryPool';
  import { discoveryCardStats, type OnlineMidiItem, type DiscoverySource } from '$shared/types/onlineMidi';
  import { t, i18n } from '../../i18n';
  import DiscoveryArtwork from './DiscoveryArtwork.svelte';
  import SourceIcon from '../Common/Sources/SourceIcon.svelte';
  import OverflowText from '../Text/OverflowText.svelte';
  import PlayPauseIcon from '../Icons/PlayPauseIcon.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';

  let { item, source, variants, nextSource, trackCount, selected, active, importing, added, visibleArtwork, onselect, onpreview, onimport, onswitch }: {
    item: OnlineMidiItem; source: DiscoverySource; selected: boolean; active: boolean;
    trackCount?: number;
    variants: DiscoverySong[]; nextSource: DiscoverySource; onswitch: () => void;
    importing: boolean; added: boolean; visibleArtwork: boolean; onselect: () => void; onpreview: () => void; onimport: () => void;
  } = $props();
  const credit = $derived(['Artist', 'Arranger', 'Uploader'].map(label => item.details.find(d => d.label === label)).find(Boolean));
  const stats = $derived(discoveryCardStats(item, trackCount));
  const icons = { downloads: 'ArrowDownload', tracks: 'Guitar', views: 'Eye', likes: 'Heart' } as const;
  const saveLabel = $derived(t(added ? 'discover.added' : importing ? 'discover.downloading' : 'discover.add'));
  const previewLabel = $derived(t(active ? 'discover.pausePreview' : 'discover.playPreview'));
  const switchLabel = $derived(t('discover.switchSource', { name: nextSource.name }));
  let card: HTMLElement;
  let flipping = $state(false);

  async function flipSource() {
    if (flipping) return;
    const duration = animationStore.durationMs;
    if (!duration || animationStore.isOff || matchMedia('(prefers-reduced-motion: reduce)').matches) {
      onswitch();
      return;
    }
    const node = card;
    const current = item;
    flipping = true;
    const face = (angle: number) => ({ transform: `perspective(800px) rotateY(${angle}deg)` });
    const front = node.animate([face(0), face(90)], { duration, easing: 'ease-in', fill: 'forwards' });
    try {
      await front.finished;
      // Virtualized slots may have been reused during the first half of the flip.
      if (!node.isConnected || item !== current) return;
      onswitch();
      await tick();
      front.cancel();
      if (node.isConnected) await node.animate([face(-90), face(0)], { duration, easing: 'ease-out' }).finished;
    } finally {
      front.cancel();
      flipping = false;
    }
  }
</script>

<article bind:this={card} class={{ selected, flipping }}>
  <svg class="outline" aria-hidden="true"><rect x="1" y="1" pathLength="1" /></svg>
  <div class="face">
    <div class="card-head">
      <DiscoveryArtwork sourceId={source.id} artwork={item.artwork} size={44} iconSize={18} dataShape="artwork"
        priority={visibleArtwork ? 'visible' : 'normal'} />
      <div class="heading">
        <h3 data-shape="title"><OverflowText text={item.title} hoverTarget="article" /></h3>
        <p data-shape="credit" hidden={!credit}>
          {#if credit}<OverflowText text={credit.value} hoverTarget="article" />{/if}
        </p>
      </div>
    </div>
    <div class="stats">
      <button class="select" onclick={onselect} aria-label={[item.title, source.name, t('discover.details')].join(' · ')} aria-pressed={selected}>
        {#each variants.slice(0, variants.length > 2 ? 1 : 2) as variant (variant.source.id)}
          {const provider = $derived(variant.source)}
          <span class={['source-icon', { chosen: variants.length === 2 && provider.id === source.id }]}
            data-shape="source-icon" title={provider.name}>
            <SourceIcon sourceId={provider.id} icon={provider.icon} size={16}
              fallback={provider.verified ? 'ShieldCheckmark' : 'GlobeSearch'} />
          </span>
        {/each}
        {#if variants.length > 2}
          <span class="source-count" title={variants.slice(1).map(v => v.source.name).join(', ')}>+{variants.length - 1}</span>
        {/if}
      </button>
      {#each stats as { tag, count } (tag)}
        {const value = $derived(count.toLocaleString(i18n.currentLocale))}
        <span data-shape="stat" role="img" aria-label={t(`discover.card.${tag}`, { count: value })}>
          {#if tag === 'plays'}
            <i class="play-outline" aria-hidden="true"></i>
          {:else}
            <FluentIcon name={icons[tag]} size={12} />
          {/if}
          {value}
        </span>
      {/each}
    </div>
  </div>
  <div class="actions">
    {#if variants.length > 1}
      <button type="button" class="switch-source theme-ghost-button" aria-label={switchLabel} title={switchLabel}
        aria-busy={flipping} onclick={flipSource}><span aria-hidden="true"></span></button>
    {/if}
    {#if source.endpoints.download && item.canDownload}
      <button class="save theme-ghost-button" data-shape="save" disabled={importing || added}
        aria-label={saveLabel + ' · ' + item.title} title={saveLabel} onclick={onimport}>
        <FluentIcon name={added ? 'Checkmark' : 'ArrowDownload'} size={16} />
      </button>
    {/if}
    {#if source.endpoints.preview && item.canPreview}
      <button class={['preview', { active }]} data-shape="preview" aria-label={previewLabel + ' · ' + item.title}
        title={previewLabel} onclick={onpreview}><PlayPauseIcon playing={active} size={16} /></button>
    {/if}
  </div>
</article>

<style>
  /* The frame follows the right edge. The painted face slides inside it
     so the labels, artwork and controls keep their natural dimensions. */
  article {
    position: relative; display: grid; grid-template-columns: minmax(0, 1fr) auto;
    grid-template-rows: 1fr auto; align-items: center;
    min-width: 0; height: var(--discovery-card-height);
    overflow: clip; border-radius: var(--radius-lg); color: var(--text-primary);
    pointer-events: none;
  }
  .face {
    position: relative; display: grid; grid-area: 1 / 1 / -1 / -1; align-self: stretch;
    grid-template-columns: subgrid; grid-template-rows: subgrid; align-items: center;
    background: var(--card-bg); border-radius: var(--radius-lg);
    box-shadow: inset 0 0 0 1px var(--card-stroke); pointer-events: auto;
  }
  .select { display: flex; padding: 0; border: 0; background: transparent; color: inherit; cursor: pointer; }
  .select::before { content: ''; position: absolute; inset: 0; z-index: 1; border-radius: var(--radius-lg); }
  .select:hover::before { background: var(--control-fill); }
  .select:focus-visible { outline: none; }
  .select:focus-visible::before { outline: 2px solid var(--accent-color); outline-offset: -2px; }
  .source-icon { position: relative; z-index: 2; }
  .select { gap: 4px; align-items: center; }
  .source-icon.chosen { box-shadow: 0 0 0 1px var(--accent-color); border-radius: 4px; }
  .stats .source-count {
    position: relative; z-index: 2; justify-content: center; min-width: 16px; height: 16px;
    border-radius: 4px; background: var(--control-fill-hover); font-size: 10px; font-weight: 600;
  }
  .switch-source span { width: 16px; height: 16px; background: currentColor; mask: url('@fluentui/svg-icons/icons/arrow_swap_16_regular.svg') center / contain no-repeat; }
  .flipping { will-change: transform; }
  .flipping .face, .flipping .actions { pointer-events: none; }
  .outline { position: absolute; inset: 0; width: 100%; height: 100%; transform-origin: right center; pointer-events: none; z-index: 3; }
  rect {
    width: calc(100% - 2px); height: calc(100% - 2px); rx: var(--radius-lg); fill: none;
    stroke: var(--accent-color); stroke-width: 2; stroke-linecap: round;
    stroke-dasharray: 1.02 1.04; stroke-dashoffset: 1.02; opacity: 0;
    transition:
      stroke-dashoffset calc(var(--anim-duration, 0.2s) * 1.6) cubic-bezier(0.4, 0, 0.2, 1),
      opacity calc(var(--anim-duration, 0.2s) * 0.3) ease-in calc(var(--anim-duration, 0.2s) * 1.3);
  }
  .selected rect {
    stroke-dashoffset: 0;
    opacity: 1;
    transition:
      stroke-dashoffset calc(var(--anim-duration, 0.2s) * 1.8) cubic-bezier(0.4, 0, 0.2, 1),
      opacity calc(var(--anim-duration, 0.2s) * 0.35) ease-out 0s;
  }
  @media (prefers-reduced-motion: reduce) { rect, .selected rect, .preview { transition: none; } }
  :global(.no-animations) rect, :global(.no-animations) .selected rect, :global(.no-animations) .preview { transition: none; }
  .card-head {
    grid-area: 1 / 1 / 2 / -1; align-self: start; margin: 14px 16px 0;
    display: flex; align-items: center; gap: 11px; min-width: 0;
  }
  /* Reserve the credit row so the title stays aligned with the loading bar. */
  .heading { flex: 1; min-width: 0; min-height: 41px; }
  h3, p { margin: 0; max-width: 100%; width: fit-content; }
  h3 { font-size: 16px; line-height: 21px; }
  p { margin-top: 3px; font-size: 13px; line-height: 17px; color: var(--text-secondary); }
  .actions, .stats, .stats span { display: flex; align-items: center; }
  .stats {
    grid-area: 2 / 1; min-width: 0; min-height: 32px; margin: 0 6px 14px 16px;
    gap: 8px; white-space: nowrap; overflow: hidden; font-size: 12px; line-height: 16px; color: var(--text-secondary);
  }
  .stats span { gap: 3px; flex: none; }
  .play-outline {
    width: 12px; height: 12px; background: currentColor;
    mask: url('@fluentui/svg-icons/icons/play_12_regular.svg') center / contain no-repeat;
  }
  .actions {
    grid-area: 2 / 2; margin: 0 16px 14px 0; position: relative; z-index: 2; pointer-events: auto;
  }
  /* Match the 11px inset of the swap glyph inside its 32px hit area. */
  .actions button + .preview { margin-left: 11px; }
  /* The face slides under the fixed right edge. Keep both covers on the
     same surface as the face, including the translucent selection hover. */
  :global(.wrapping) article:has(.select:hover) {
    --wrap-surface: linear-gradient(var(--control-fill), var(--control-fill)), var(--card-bg);
  }
  :global(.wrapping) article::after, :global(.wrapping) .actions::before {
    content: ''; position: absolute; pointer-events: none;
    background: var(--wrap-surface, var(--card-bg));
  }
  :global(.wrapping) article::after {
    right: 0; top: 14px; height: 44px; width: 40px;
    mask-image: linear-gradient(to left, #000 16px, transparent);
  }
  :global(.wrapping) .actions::before {
    left: -6px; right: -16px; height: 42px; top: calc(50% - 21px); z-index: -1;
  }
  .actions button { padding: 0; width: 32px; height: 32px; display: grid; place-items: center; border: 0; border-radius: 50%; cursor: pointer; }
  button:focus-visible { outline: 2px solid var(--accent-color); outline-offset: -2px; }
  .save:disabled { opacity: .55; cursor: default; }
  .preview {
    background: var(--text-primary);
    color: var(--bg-primary);
    transition:
      transform var(--transition-fast, 0.14s ease),
      background var(--transition-fast, 0.14s ease),
      color var(--transition-fast, 0.14s ease),
      filter var(--transition-fast, 0.14s ease);
  }
  .preview:is(:hover, :focus-visible) { transform: scale(1.06); }
  .preview:active { transform: scale(0.96); }
  .preview:focus-visible { outline-offset: 2px; }
  .preview.active { background: var(--accent-color); color: var(--bg-app); }
  .preview.active:is(:hover, :focus-visible) { filter: brightness(1.08); }
</style>
