<script lang="ts">
  import type { DiscoveryFilterField, DiscoverySource, OnlineMidiItem } from '$shared/types/onlineMidi';
  import { onMount } from 'svelte';
  import { api } from '../../backend';
  import { t, i18n } from '../../i18n';
  import { invalidateDiscoveryImage, resolveDiscoveryImage } from '../../utils/discoveryImage';
  import DiscoveryArtwork from './DiscoveryArtwork.svelte';
  import DiscoveryReveal from './DiscoveryReveal.svelte';
  import DiscoverySourceIcon from './DiscoverySourceIcon.svelte';
  import CustomScrollViewer from '../Common/CustomScrollViewer.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import OverflowText from '../Text/OverflowText.svelte';

  let { item, source, onfilter, onloaded }: {
    item: OnlineMidiItem;
    source: DiscoverySource;
    onfilter?: (field: DiscoveryFilterField, value: string) => void;
    onloaded?: (source: DiscoverySource, detail: OnlineMidiItem) => void;
  } = $props();
  let extra = $state<OnlineMidiItem | null>(null);
  let loading = $state(false);
  let failed = $state(false);
  let disposed = false;
  let avatars = $state<Record<string, string>>({});
  const song = $derived(extra ?? item);

  $effect(() => {
    let active = true;
    const urls = [...new Set(song.details.map(d => d.avatar).filter((u): u is string => !!u))];
    avatars = {};
    for (const url of urls) {
      void resolveDiscoveryImage(source.id, url, { priority: 'high' }).then((resolved) => {
        if (active && resolved) avatars = { ...avatars, [url]: resolved };
      });
    }
    return () => { active = false; };
  });

  async function load() {
    const origin = source;
    if (!origin.endpoints.details) return;
    loading = true;
    failed = false;
    try {
      const detail = await api.onlineMidi.details(origin.id, item.id);
      if (!disposed && source.id === origin.id && detail.id === item.id) {
        extra = detail;
        onloaded?.(origin, detail);
      }
    } catch {
      if (!disposed) failed = true;
    } finally {
      if (!disposed) loading = false;
    }
  }
  onMount(() => {
    void load();
    return () => { disposed = true; };
  });
  function filterField(label: string): DiscoveryFilterField | null {
    const key = label.trim().toLowerCase();
    return key === 'artist' || key === 'arranger' || key === 'uploader' ? key : null;
  }
  function formatted(label: string, value: string) {
    if (label === 'Size (bytes)' && Number.isFinite(Number(value)))
      return (
        new Intl.NumberFormat(i18n.currentLocale, { maximumFractionDigits: 1 }).format(
          Number(value) / 1024,
        ) + ' KiB'
      );
    if (label === 'Uploaded' && Number.isFinite(Date.parse(value)))
      return new Date(value).toLocaleDateString(i18n.currentLocale);
    if (['Views', 'Downloads'].includes(label) && Number.isFinite(Number(value)))
      return Number(value).toLocaleString(i18n.currentLocale);
    return value;
  }
</script>

<CustomScrollViewer overlayScrollbar padding="18px">
  <div class="song-header">
    <DiscoveryArtwork sourceId={source.id} artwork={song.artwork} size={52} iconSize={22} priority="high" />
    <div class="song-meta">
      <h2>{song.title}</h2>
      <p class="source">
        <DiscoverySourceIcon
          sourceId={source.id}
          icon={source.icon}
          size={15}
          radius={3}
          fallback={source.verified ? 'ShieldCheckmark' : 'GlobeSearch'}
        />
        <span class="source-label">{source.name}</span>
      </p>
    </div>
  </div>
  {#if song.tags.length || song.instruments.length}
    <div class="chips">
      {#each song.instruments as instrument}<span title={t('discover.instruments')}><FluentIcon name="MusicNote2" size={13} />{instrument}</span>{/each}
      {#each song.tags as tag}<span>{tag}</span>{/each}
    </div>
  {/if}
  <h3>{t('discover.details')}</h3>
  <DiscoveryReveal pending={loading} details>
    {#if failed}
      <p role="alert">{t('discover.detailError')} <button class="theme-ghost-button" onclick={load}>{t('discover.retry')}</button></p>
    {/if}
    <dl>
      {#each song.details as detail}
        {const field = $derived(filterField(detail.label))}
        {const value = $derived(formatted(detail.label, detail.value))}
        {const avatar = $derived(detail.avatar ? avatars[detail.avatar] : undefined)}
        <div class="detail-row">
          <dt data-shape="label"><OverflowText text={detail.label} hoverTarget=".detail-row" /></dt>
          <dd data-shape="value">
            {#if field && onfilter}
              <button
                type="button"
                class="detail-filter-btn"
                title={t('discover.filterByUser', { value: detail.value })}
                onclick={() => onfilter(field, detail.value)}
              >
                {#if avatar}
                  <img class="detail-avatar" src={avatar} alt="" draggable="false"
                    onerror={() => { invalidateDiscoveryImage(source.id, detail.avatar); const next = { ...avatars }; if (detail.avatar) delete next[detail.avatar]; avatars = next; }} />
                {/if}
                <OverflowText text={value} hoverTarget=".detail-row" showTooltip={false} />
              </button>
            {:else}
              <span class="detail-value">
                {#if avatar}
                  <img class="detail-avatar" src={avatar} alt="" draggable="false"
                    onerror={() => { invalidateDiscoveryImage(source.id, detail.avatar); const next = { ...avatars }; if (detail.avatar) delete next[detail.avatar]; avatars = next; }} />
                {/if}
                <OverflowText text={value} hoverTarget=".detail-row" />
              </span>
            {/if}
          </dd>
        </div>
      {/each}
    </dl>
    {#if !failed && !song.details.length}<p>{t('discover.noDetails')}</p>{/if}
  </DiscoveryReveal>
</CustomScrollViewer>

<style>
  h2, h3, p, dl, dd { margin: 0; }
  .song-header { display: flex; align-items: center; gap: 12px; min-width: 0; }
  .song-meta { flex: 1; min-width: 0; }
  h2 { font-size: 18px; line-height: 1.25; overflow-wrap: anywhere; }
  h3 { font-size: 14px; border-top: 1px solid var(--border-subtle); padding-top: 16px; margin: 16px 0 10px; }
  p, dt { font-size: 13px; color: var(--text-secondary); }
  .source { display: inline-flex; align-items: center; gap: 6px; margin-top: 5px; line-height: 1; max-width: 100%; }
  .source-label { text-box: trim-both cap alphabetic; overflow-wrap: anywhere; }
  .chips { display: flex; flex-wrap: wrap; gap: 5px; margin-top: 12px; }
  .chips span { border-radius: var(--radius-sm); background: var(--control-fill); padding: 3px 7px; font-size: 12px; overflow-wrap: anywhere; max-width: 100%; }
  .chips span :global(svg) { vertical-align: middle; margin-right: 4px; }
  .detail-row { display: flex; justify-content: space-between; align-items: center; gap: 12px; padding: 6px 0; font-size: 13px; line-height: 18px; min-width: 0; }
  dt { flex: 0 0 auto; max-width: 50%; min-width: 0; }
  dd { display: flex; align-items: center; flex: 0 1 auto; min-width: 0; max-width: 100%; }
  .detail-value, .detail-filter-btn {
    display: flex; align-items: center; gap: 6px; max-width: 100%; min-width: 0;
  }
  .detail-filter-btn {
    background: transparent; border: 0; padding: 0; font: inherit;
    color: var(--text-primary); cursor: pointer; text-align: end;
    transition: color var(--transition-fast);
  }
  .detail-filter-btn:hover { color: var(--accent-color); text-decoration: underline; }
  .detail-filter-btn:focus-visible { outline: 2px solid var(--accent-color); outline-offset: 2px; border-radius: 3px; }
  .detail-avatar { width: 18px; height: 18px; flex: none; border-radius: 50%; object-fit: cover; display: block; }
</style>
