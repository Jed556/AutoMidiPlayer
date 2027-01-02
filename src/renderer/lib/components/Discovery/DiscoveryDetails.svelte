<script lang="ts">
  import type { DiscoveryFilterField, DiscoverySource, DiscoveryTrack, OnlineMidiItem } from '$shared/types/onlineMidi';
  import { onMount } from 'svelte';
  import { api } from '../../backend';
  import { t, i18n } from '../../i18n';
  import { invalidateDiscoveryImage, resolveDiscoveryImage } from '../../utils/discoveryImage';
  import DiscoveryArtwork from './DiscoveryArtwork.svelte';
  import DiscoveryHeaderText from './DiscoveryHeaderText.svelte';
  import DiscoveryReveal from './DiscoveryReveal.svelte';
  import DiscoveryTracks from './DiscoveryTracks.svelte';
  import SourceIcon from '../Common/Sources/SourceIcon.svelte';
  import CustomScrollViewer from '../Common/CustomScrollViewer.svelte';
  import OverflowText from '../Text/OverflowText.svelte';

  let { item, source, downloaded, onfilter, onloaded, ontrackcount }: {
    item: OnlineMidiItem;
    source: DiscoverySource;
    downloaded: boolean;
    onfilter?: (field: DiscoveryFilterField, value: string) => void;
    onloaded?: (source: DiscoverySource, detail: OnlineMidiItem) => void;
    ontrackcount?: (sourceId: string, itemId: string, count: number) => void;
  } = $props();
  let extra = $state<OnlineMidiItem | null>(null);
  let loading = $state(false);
  let failed = $state(false);
  let disposed = false;
  let avatars = $state<Record<string, string>>({});
  const song = $derived(extra ?? item);
  let tracks = $state.raw<DiscoveryTrack[] | null>(null);
  let tracksPending = $state(true);
  let tracksFailed = $state(false);
  let trackRetry = $state(0);

  // Wait for the source's per-song preview permission. A download can make
  // a full MIDI available even when the catalog offers no preview.
  $effect(() => {
    if (source.endpoints.details && !extra && !failed) return;
    downloaded;
    trackRetry;
    let active = true;
    tracksPending = true;
    tracksFailed = false;
    tracks = null;
    const canPreview = !!source.endpoints.preview && song.canPreview;
    api.onlineMidi.tracks(source.id, song.id, canPreview).then(result => {
      if (!active) return;
      tracks = result;
      if (result) ontrackcount?.(source.id, song.id, result.length);
    }).catch(() => {
      if (active) tracksFailed = true;
    }).finally(() => {
      if (active) tracksPending = false;
    });
    return () => { active = false; };
  });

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
      if (disposed || source.id !== origin.id) return;
      if (detail.id !== item.id) {
        failed = true;
        return;
      }
      // Some sources only provide card metadata on the catalog page.
      extra = {
        ...detail,
        instruments: detail.instruments.length ? detail.instruments : item.instruments,
        cardTags: detail.cardTags ?? item.cardTags,
        trackCount: detail.trackCount ?? item.trackCount,
      };
      onloaded?.(origin, extra);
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
    if (['Views', 'Downloads', 'Plays', 'Tracks', 'Likes'].includes(label) && Number.isFinite(Number(value)))
      return Number(value).toLocaleString(i18n.currentLocale);
    return value;
  }
</script>

<div class="song-header">
  <DiscoveryArtwork sourceId={source.id} artwork={song.artwork} size={52} iconSize={22} priority="high" />
  <div class="song-meta">
    <h2><DiscoveryHeaderText text={song.title} /></h2>
    <p class="source">
      <SourceIcon
        sourceId={source.id}
        icon={source.icon}
        size={15}
        radius={3}
        fallback={source.verified ? 'ShieldCheckmark' : 'GlobeSearch'}
      />
      <DiscoveryHeaderText text={source.name} />
    </p>
  </div>
</div>
<CustomScrollViewer overlayScrollbar padding="0 18px 18px">
  <h3>{t('discover.details')}</h3>
  <DiscoveryReveal pending={loading} details={song.details}>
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
                <span class="link-text">
                  <OverflowText text={value} hoverTarget=".detail-row" showTooltip={false} />
                </span>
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
  <DiscoveryTracks {tracks} pending={tracksPending} failed={tracksFailed}
    instruments={song.instruments}
    onretry={() => trackRetry++} />
</CustomScrollViewer>

<style>
  h2, h3, p, dl, dd { margin: 0; }
  .song-header {
    display: flex; align-items: center; gap: 12px; flex: none; min-width: 0;
    margin: 18px 18px 0; padding-bottom: 16px; border-bottom: 1px solid var(--border-subtle);
  }
  .song-meta { flex: 1; min-width: 0; }
  h2 { font-size: 18px; line-height: 1.25; }
  h3 { font-size: 14px; margin: 16px 0 10px; }
  p, dt { font-size: 13px; color: var(--text-secondary); }
  .source { display: flex; align-items: center; gap: 6px; margin-top: 5px; line-height: 17px; }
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
  .detail-filter-btn:hover { color: var(--accent-color); }
  .detail-filter-btn:focus-visible { outline: 2px solid var(--accent-color); outline-offset: 2px; border-radius: 3px; }
  .detail-avatar { width: 18px; height: 18px; flex: none; border-radius: 50%; object-fit: cover; display: block; }
</style>
