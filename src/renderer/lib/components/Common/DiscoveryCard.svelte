<script lang="ts">
  import { tick } from 'svelte';
  import { animationStore } from '../../state/animationStore.svelte';
  import type { DiscoverySong } from '../../utils/discoveryPool';
  import type { OnlineMidiItem, DiscoverySource } from '$shared/types/onlineMidi';
  import { t, i18n } from '../../i18n';
  import DiscoveryArtwork from './DiscoveryArtwork.svelte';
  import DiscoverySourceIcon from './DiscoverySourceIcon.svelte';
  import OverflowText from './OverflowText.svelte';
  import PlayPauseIcon from '../Icons/PlayPauseIcon.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';

  let { item, source, variants, nextSource, selected, active, importing, added, visibleArtwork, onselect, onpreview, onimport, onswitch }: {
    item: OnlineMidiItem; source: DiscoverySource; selected: boolean; active: boolean;
    variants: DiscoverySong[]; nextSource: DiscoverySource; onswitch: () => void;
    importing: boolean; added: boolean; visibleArtwork: boolean; onselect: () => void; onpreview: () => void; onimport: () => void;
  } = $props();
  const credit = $derived(['Artist', 'Arranger', 'Uploader'].map(label => item.details.find(d => d.label === label)).find(Boolean));
  const bpm = $derived(item.details.find(d => d.label === 'BPM')?.value);
  const downloads = $derived(item.details.find(d => d.label === 'Downloads')?.value);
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

<article bind:this={card} class:selected class:flipping>
  <svg class="outline" aria-hidden="true"><rect x="1" y="1" pathLength="1" /></svg>
  <div class="card-head">
    <DiscoveryArtwork sourceId={source.id} artwork={item.artwork} size={44} iconSize={18} dataShape="artwork"
      priority={visibleArtwork ? 'visible' : 'normal'} />
    <div class="heading">
      <h3 data-shape="title"><OverflowText text={item.title} hoverTarget="article" /></h3>
      {#if credit}<p data-shape="credit"><OverflowText text={credit.value} hoverTarget="article" /></p>{/if}
    </div>
  </div>
  <footer>
    <div class="meta">
      {#if item.instruments.length || item.tags.length}
        <div class="chips">
          {#each item.instruments.slice(0, 3) as instrument}<span data-shape="chip"><FluentIcon name="MusicNote2" size={11}/>{instrument}</span>{/each}
          {#each item.tags.slice(0, 3) as tag}<span data-shape="chip">{tag}</span>{/each}
        </div>
      {/if}
      <div class="stats">
        <button class="select" onclick={onselect} aria-label={[item.title, source.name, t('discover.details')].join(' · ')} aria-pressed={selected}>
          {#each variants.slice(0, variants.length > 2 ? 1 : 2) as variant (variant.source.id)}
            {@const provider = variant.source}
            <span class="source-icon" class:chosen={variants.length === 2 && provider.id === source.id}
              data-shape="source-icon" title={provider.name}>
              <DiscoverySourceIcon sourceId={provider.id} icon={provider.icon} size={16}
                fallback={provider.verified ? 'ShieldCheckmark' : 'GlobeSearch'} />
            </span>
          {/each}
          {#if variants.length > 2}
            <span class="source-count" title={variants.slice(1).map(v => v.source.name).join(', ')}>+{variants.length - 1}</span>
          {/if}
        </button>
        {#if downloads}<span data-shape="stat"><FluentIcon name="ArrowDownload" size={12} />{Number.isFinite(Number(downloads)) ? Number(downloads).toLocaleString(i18n.currentLocale) : downloads}</span>{/if}
        {#if bpm}<span data-shape="stat">{bpm} BPM</span>{/if}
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
        <button class="preview" class:active data-shape="preview" aria-label={previewLabel + ' · ' + item.title}
          title={previewLabel} onclick={onpreview}><PlayPauseIcon playing={active} size={16} /></button>
      {/if}
    </div>
  </footer>
</article>

<style>
  article {
    position: relative; display: flex; flex-direction: column; box-sizing: border-box;
    min-width: 0; height: var(--discovery-card-height); padding: 13px 15px;
    background: var(--card-bg); border: 1px solid var(--card-stroke); border-radius: var(--radius-lg);
    box-shadow: var(--card-shadow); color: var(--text-primary);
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
  .flipping { pointer-events: none; will-change: transform; }
  .outline { position: absolute; inset: -1px; width: calc(100% + 2px); height: calc(100% + 2px); pointer-events: none; z-index: 2; }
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
  .card-head { display: flex; align-items: center; gap: 11px; min-width: 0; }
  .heading { flex: 1; min-width: 0; }
  h3, p { margin: 0; max-width: 100%; width: fit-content; }
  h3 { font-size: 16px; line-height: 21px; }
  p { margin-top: 3px; font-size: 13px; line-height: 17px; color: var(--text-secondary); }
  footer, .actions, .stats, .chips, .stats span, .chips span { display: flex; align-items: center; }
  footer { margin-top: auto; gap: 6px; justify-content: space-between; }
  .meta { flex: 1; min-width: 0; overflow: hidden; }
  .chips, .stats { gap: 5px; white-space: nowrap; overflow: hidden; font-size: 12px; line-height: 16px; color: var(--text-secondary); }
  .stats { gap: 8px; }
  .chips + .stats:not(:empty) { margin-top: 3px; }
  .chips span, .stats span { gap: 3px; flex: none; }
  .chips span { background: var(--control-fill); border-radius: var(--radius-sm); padding: 2px 5px; }
  .actions { position: relative; z-index: 2; gap: 4px; }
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
