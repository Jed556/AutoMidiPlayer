<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { api } from '../backend';
  import { t, i18n } from '../i18n';
  import { uiStore } from '../state/uiStore.svelte';
  import { animationStore } from '../state/animationStore.svelte';
  import { libraryStore } from '../state/libraryStore.svelte';
  import { playbackStore } from '../state/playbackStore.svelte';
  import { discoveryPreviewStore } from '../state/discoveryPreviewStore.svelte';
  import { notificationCenter } from '../ui/notificationCenter.svelte';
  import { importMidiFilesWithFeedback } from '../utils/playlistActions';
  import {
    appendDiscoveryPage, createDiscoveryFeeds, discoveryKey, discoverySong, interleaveSources,
    type DiscoveryFeed, type DiscoverySong,
  } from '../utils/discoveryPool';
  import {
    availableDiscoverySorts, discoveryItem, sortDiscoveryItems,
    type DiscoveryFilterField, type DiscoverySort, type DiscoverySource, type OnlineMidiItem,
  } from '$shared/types/onlineMidi';
  import SortMenu from '../components/Common/SortMenu.svelte';
  import CustomScrollViewer from '../components/Common/CustomScrollViewer.svelte';
  import DiscoveryDetails from '../components/Common/DiscoveryDetails.svelte';
  import RightSidebar from '../components/Common/RightSidebar.svelte';
  import DiscoveryCard from '../components/Common/DiscoveryCard.svelte';
  import ViewEmptyState from '../components/Common/ViewEmptyState.svelte';
  import ExpandableSearchBox from '../components/Common/ExpandableSearchBox.svelte';
  import DiscoveryReveal from '../components/Common/DiscoveryReveal.svelte';
  import FluentIcon from '../components/Icons/FluentIcon.svelte';

  type RecentItem = OnlineMidiItem & { previewedAt: number };

  let sources = $state<DiscoverySource[]>([]);
  const canSearch = $derived(sources.some(source => source.endpoints.search));
  let query = $state(''),
    submitted = $state('');
  let activeFilter = $state<{ field: DiscoveryFilterField; value: string } | null>(null);
  let submittedField = $state<DiscoveryFilterField | undefined>(undefined);
  let feeds = $state<DiscoveryFeed[]>([]);
  let loading = $state(true),
    directoryError = $state(''),
    paging = $state(false);
  const nextFeeds = $derived(feeds.filter(feed => feed.cursor && !feed.error));
  const failedFeeds = $derived(feeds.filter(feed => feed.error));
  const staleSources = $derived(feeds.filter(feed => feed.stale).map(feed => feed.source.name));
  const error = $derived(directoryError || failedFeeds.map(feed => `${feed.source.name} · ${feed.error}`).join('\n'));
  let recent = $state(false);
  let history = $state<Record<string, RecentItem[]>>({});
  let busy = $state<string[]>([]);
  let imported = $state<Record<string, string>>({});
  let scrollPane = $state<HTMLDivElement>();
  let toolbar: HTMLDivElement;
  let searchTimer: ReturnType<typeof setTimeout>;
  let selectedKey = $state<string | null>(null);
  let detailTarget = $state<DiscoverySong | null>(null);
  let detailClearTimer: ReturnType<typeof setTimeout> | undefined;
  let scrollTop = $state(0);
  let viewportHeight = $state(0);
  let gridWidth = $state(0);
  let headerHeight = $state(0);
  let toolbarHeight = $state(0);
  let filterBarHeight = $state(0);
  let noticeHeight = $state(0);
  const cardHeight = 116;
  const minCardWidth = 280;
  const gap = 12;
  const rowHeight = cardHeight + gap;
  const columns = $derived(Math.max(1, Math.floor((gridWidth + gap) / (minCardWidth + gap))));
  let revision = 0,
    disposed = false;

  let sort = $state<DiscoverySort>('default');
  const recentItems = $derived(interleaveSources(sources.map(source =>
    (history[source.id] ?? []).map(item => discoverySong(source, item))
  )).sort((a, b) => b.previewedAt - a.previewedAt));
  const resultItems = $derived(recent ? recentItems : interleaveSources(feeds.map(feed => feed.items)));
  const sortLabels = {
    default: 'discover.sortDefault', newest: 'discover.newest', oldest: 'discover.oldest',
    likes: 'discover.mostLiked', views: 'discover.mostViewed', downloads: 'discover.sortDownloads', title: 'discover.sortTitle',
  } as const;
  const sortOptions = $derived(availableDiscoverySorts(resultItems).map(value => ({ value, label: t(sortLabels[value]) })));
  const effectiveSort = $derived(sortOptions.some(option => option.value === sort) ? sort : 'default');
  const visible = $derived(sortDiscoveryItems(resultItems, effectiveSort, i18n.currentLocale));
  const slots = $derived(new Map(resultItems.map((item, index) => [item.key, index])));
  let savedPaths = $derived(new Set(libraryStore.songs.map((song) => song.filePath)));

  const gridTop = $derived(
    headerHeight + toolbarHeight + 8 +
    (activeFilter && !recent ? filterBarHeight : 0) +
    (!recent && (staleSources.length || error) ? noticeHeight : 0)
  );
  const viewportRows = $derived(Math.max(2, Math.ceil((viewportHeight - toolbarHeight) / rowHeight)));
  const loadedRows = $derived(Math.ceil(visible.length / columns));
  const loadedHeight = $derived(Math.max(0, loadedRows * rowHeight - gap));
  // Reserve the same slots before and during the request, including the rest of a partial row.
  const hasTail = $derived(!recent && (loading || nextFeeds.length > 0));
  const total = $derived(hasTail ? (loadedRows + viewportRows) * columns : visible.length);
  const rows = $derived(Math.ceil(total / columns));
  const gridHeight = $derived(Math.max(0, rows * rowHeight - gap));
  const firstRow = $derived(Math.max(0, Math.min(rows - 1, Math.floor((scrollTop + toolbarHeight - gridTop) / rowHeight) - 2)));
  const start = $derived(Math.min(total, firstRow * columns));
  const end = $derived(Math.min(total, Math.max(1, Math.ceil((scrollTop + viewportHeight - gridTop) / rowHeight) + 2) * columns));
  const windowTop = $derived(firstRow * rowHeight);
  const maskTop = $derived(scrollTop + toolbarHeight - gridTop - windowTop);
  const maskBottom = $derived(scrollTop + viewportHeight - gridTop - windowTop);

  $effect(() => {
    if (!recent && !loading && nextFeeds.length && gridWidth && viewportHeight &&
        scrollTop + viewportHeight + viewportRows * rowHeight / 2 >= gridTop + loadedHeight) {
      untrack(() => void loadPages(nextFeeds));
    }
  });

  function sizeGrid(node: HTMLDivElement) {
    let lastColumns = 0;
    let lastViewport = 0;
    $effect(() => {
      const height = gridHeight;
      const canAnimate = paging && !recent && effectiveSort === 'default' &&
        columns === lastColumns && viewportHeight === lastViewport;
      node.classList.toggle('paging', canAnimate);
      node.style.height = height + 'px';
      lastColumns = columns;
      lastViewport = viewportHeight;
    });
  }

  // Keep the same song in view as the sidebars change the number of columns.
  let previousColumns = 0;
  $effect.pre(() => {
    const next = columns;
    const previous = previousColumns;
    previousColumns = next;
    if (!previous || next === previous) return;
    untrack(() => {
      const top = scrollTop + toolbarHeight - gridTop;
      if (top < 0 || !visible.length) return;
      const first = Math.min(visible.length - 1, Math.floor(top / rowHeight) * previous);
      const selectedIndex = selectedKey ? visible.findIndex(item => item.key === selectedKey) : -1;
      const selectedTop = Math.floor(selectedIndex / previous) * rowHeight;
      const index = selectedIndex >= 0 && selectedTop >= top &&
        selectedTop < top + viewportHeight - toolbarHeight ? selectedIndex : first;
      const rowDelta = Math.floor(index / next) - Math.floor(index / previous);
      const target = scrollTop + rowDelta * rowHeight;
      void tick().then(() => {
        if (!disposed && scrollPane && columns === next) scrollTop = scrollPane.scrollTop = target;
      });
    });
  });

  function selectItem(item: DiscoverySong) {
    if (selectedKey === item.key && !uiStore.discoverySidebarCollapsed) {
      clearSelection();
      return;
    }
    clearTimeout(detailClearTimer);
    selectedKey = item.key;
    detailTarget = item;
    uiStore.setDiscoverySidebarCollapsed(false);
  }
  function mergeItemDetails(source: DiscoverySource, detail: OnlineMidiItem) {
    const song = discoverySong(source, detail);
    const feed = feeds.find(feed => feed.source.id === source.id);
    if (feed) feed.items = feed.items.map(entry => entry.id === detail.id ? song : entry);
    if (detailTarget?.key === song.key) detailTarget = song;
    discoveryPreviewStore.mergeItem(source.id, detail);
    const list = history[source.id];
    if (list?.some(entry => entry.id === detail.id)) {
      history[source.id] = list.map(entry =>
        entry.id === detail.id ? { ...detail, previewedAt: entry.previewedAt } : entry
      );
    }
  }
  function clearSelection(immediate = false) {
    clearTimeout(detailClearTimer);
    uiStore.setDiscoverySidebarCollapsed(true);
    selectedKey = null;
    if (immediate || animationStore.isOff || animationStore.durationMs <= 0) {
      detailTarget = null;
      return;
    }
    detailClearTimer = setTimeout(() => {
      if (!selectedKey) detailTarget = null;
    }, Math.round(animationStore.durationMs * 1.35));
  }
  function scrollToResults() {
    if (!scrollPane) return;
    const top = toolbar.getBoundingClientRect().top;
    if (top <= scrollPane.getBoundingClientRect().top + 1) {
      scrollPane.scrollTop = toolbar.parentElement!.offsetTop;
    }
  }
  function submitSearch() {
    clearTimeout(searchTimer);
    if (!recent && sources.length &&
      ((activeFilter?.value ?? query.trim()) !== submitted || submittedField !== activeFilter?.field || error)) void list();
  }
  function updateQuery(value: string) {
    query = value;
    if (value.trim()) activeFilter = null;
    clearTimeout(searchTimer);
    if (!value.trim()) submitSearch();
    else searchTimer = setTimeout(submitSearch, 300);
  }
  function applyUserFilter(field: DiscoveryFilterField, value: string) {
    clearTimeout(searchTimer);
    query = '';
    recent = false;
    activeFilter = { field, value };
    void list();
  }
  function clearUserFilter() {
    activeFilter = null;
    void list();
  }
  function switchTab(toRecent: boolean) {
    scrollToResults();
    if (recent !== toRecent) clearSelection();
    recent = toRecent;
    if (!recent) {
      if (activeFilter) {
        activeFilter = null;
        void list();
      } else {
        submitSearch();
      }
    }
  }
  function list() {
    scrollToResults();
    clearSelection();
    submitted = activeFilter?.value ?? query.trim();
    submittedField = activeFilter?.field;
    feeds = createDiscoveryFeeds(sources, submitted);
    return loadPages(feeds, false);
  }
  async function loadPages(targets: DiscoveryFeed[], more = true) {
    const request = ++revision;
    loading = true;
    paging = more;
    await Promise.all(targets.map(async feed => {
      feed.error = '';
      try {
        const page = await api.onlineMidi.page(feed.source.id, submitted, feed.cursor, submittedField);
        if (disposed || request !== revision) return;
        // A second source or a sorted page can insert songs above the viewport.
        const top = scrollPane?.scrollTop ?? 0;
        const row = Math.floor((top + toolbarHeight - gridTop) / rowHeight);
        const anchor = !recent && row > 0 ? visible[row * columns] : undefined;
        appendDiscoveryPage(feed, page);
        if (anchor) void tick().then(() => {
          if (disposed || request !== revision || recent || !scrollPane || scrollPane.scrollTop !== top) return;
          const index = visible.findIndex(item => item.key === anchor.key);
          const delta = (Math.floor(index / columns) - row) * rowHeight;
          if (index >= 0 && delta) scrollTop = scrollPane.scrollTop = top + delta;
        });
      } catch (e) {
        if (!disposed && request === revision) feed.error = String(e);
      }
    }));
    if (!disposed && request === revision) loading = false;
  }

  function readRecent(sourceId: string): RecentItem[] {
    try {
      const stored = JSON.parse(localStorage.getItem('discover.recent.' + sourceId) ?? '[]');
      return stored.slice(0, 24).map((entry: RecentItem) => ({
        ...discoveryItem(entry),
        // Older histories only recorded the order within each source.
        previewedAt: Number.isFinite(entry.previewedAt) ? entry.previewedAt : 0,
      }));
    } catch {
      return [];
    }
  }
  async function initialize() {
    loading = true;
    directoryError = '';
    try {
      const [directory, downloads] = await Promise.all([api.onlineMidi.sources(), api.onlineMidi.downloads()]);
      if (disposed) return;
      imported = Object.fromEntries(downloads.map(([source, item, path]) => [discoveryKey(source, item), path]));
      sources = directory;
      history = Object.fromEntries(sources.map(source => [source.id, source.auth ? [] : readRecent(source.id)]));
      if (sources.length) await list();
      else loading = false;
    } catch (e) {
      if (disposed) return;
      loading = false;
      directoryError = String(e);
    }
  }
  async function preview(item: DiscoverySong) {
    const source = item.source;
    const togglingSame = discoveryPreviewStore.sourceId === source.id && discoveryPreviewStore.item?.id === item.id;
    if ((!togglingSame || discoveryPreviewStore.paused) && playbackStore.isPlaying) {
      await playbackStore.pause();
    }
    await discoveryPreviewStore.preview(source, item, rememberPreview);
  }
  function rememberPreview(id: string, item: OnlineMidiItem) {
    const privateSource = sources.find(source => source.id === id)?.auth;
    if (disposed && privateSource) return;
    const existing = disposed ? readRecent(id) : history[id] ?? [];
    const entry = { ...discoveryItem(item), previewedAt: Date.now() };
    const next = [entry, ...existing.filter(song => song.id !== item.id)].slice(0, 24);
    if (!disposed) {
      history[id] = next;
    }
    if (privateSource) return;
    try {
      localStorage.setItem('discover.recent.' + id, JSON.stringify(next));
    } catch {
      /* In-memory history remains available. */
    }
  }
  let collisionDialogs = Promise.resolve();
  async function add(item: DiscoverySong) {
    const token = item.key;
    busy = [...busy, token];
    try {
      const source = item.source.id;
      let result = await api.onlineMidi.download(source, item);
      while (result.status === 'conflict') {
        const { path, replaceable } = result;
        const decision = collisionDialogs.then(() => disposed ? 'Cancelled' : uiStore.showActionDialog({
          title: t('discover.nameConflict'), body: path,
          customButton: replaceable ? { text: t('discover.overwrite'), variant: 'danger' } : null,
          cancelButton: { text: t('dialogs.cancel') },
          confirmButton: { text: t('discover.keepBoth') },
        }));
        collisionDialogs = decision.then(() => {}, () => {});
        const answer = await decision;
        if (disposed || (answer !== 'Custom' && answer !== 'Confirmed')) return;
        result = await api.onlineMidi.download(source, item, { path, action: answer === 'Custom' ? 'overwrite' : 'keepBoth' });
      }
      const { path, artworkPath } = result;
      for (const [other, saved] of Object.entries(imported)) {
        if (other !== token && saved === path) delete imported[other];
      }
      imported[token] = path;
      const count = await importMidiFilesWithFeedback([path]);
      let savedSong = libraryStore.songs.find((song) => song.filePath === path);
      if (!savedSong) {
        await libraryStore.reload();
        savedSong = libraryStore.songs.find((song) => song.filePath === path);
      }
      if (savedSong) {
        const artist = ['artist', 'arranger', 'uploader']
          .map((label) => item.details.find((d) => d.label.trim().toLowerCase() === label)?.value?.trim())
          .find(Boolean);
        await api.songs.saveSongMetadata(savedSong.id, {
          title: item.title.trim() || undefined,
          artist,
          imagePath: artworkPath,
        });
        await libraryStore.reload();
      } else if (!count) {
        notificationCenter.info(t('discover.add'), t('discover.importSkipped'));
      }
    } catch (e) {
      notificationCenter.error(t('discover.add'), String(e));
    } finally {
      busy = busy.filter((id) => id !== token);
    }
  }
  onMount(() => {
    void initialize();
    return () => {
      disposed = true;
      clearSelection(true);
      clearTimeout(searchTimer);
      revision++;
    };
  });
</script>

<div class="discovery-layout">
<section class="discovery" class:has-sidebar={!!selectedKey} bind:clientHeight={viewportHeight}>
  <CustomScrollViewer overlayScrollbar bind:scrollContainer={scrollPane}
    ariaLabel={t('nav.discover')} onscroll={(event) => scrollTop = (event.currentTarget as HTMLElement).scrollTop}
    contentStyle="display: block; position: relative; scroll-padding-top: 64px;" fadeTop={false} fadeBottom={false}>
  <header bind:offsetHeight={headerHeight}>
    <div class="hero-icon" aria-hidden="true"><FluentIcon name="GlobeSearch" size={49} /></div>
    <div>
      <h1>{t('nav.discover')}</h1>
      {#if sources.length || (!loading && !directoryError)}
        <p class="source-count">{t(sources.length === 1 ? 'discover.activeSource' : 'discover.activeSources', { count: sources.length })}</p>
      {/if}
    </div>
  </header>
  <div class="content" class:empty-content={!total && (recent || (!loading && !error))}>
    <div class="toolbar" bind:this={toolbar} bind:offsetHeight={toolbarHeight}>
      <div class="tabs" role="group" aria-label={t('nav.discover')}>
        <button class:selected={!recent} aria-pressed={!recent} onclick={() => switchTab(false)}
          >{t('discover.browse')}</button
        >
        <button class:selected={recent} aria-pressed={recent} onclick={() => switchTab(true)}
          >{t('discover.recent')}</button
        >
      </div>
      {#if !recent && canSearch}
        <form class="search-slot" role="search" onsubmit={(e) => { e.preventDefault(); submitSearch(); }}>
          <ExpandableSearchBox bind:value={() => query, updateQuery}
            expandedWidth="min(240px, max(32px, 100cqi))"
            placeholder={t('discover.searchPlaceholder')} />
        </form>
      {/if}
      {#if sources.length}
        <SortMenu options={sortOptions} value={effectiveSort}
          title={t(recent ? 'discover.sort' : 'discover.sortLoaded')}
          onselect={(value) => { sort = value; scrollToResults(); }} />
      {/if}
    </div>
    {#if activeFilter && !recent}
      <div class="active-filter-wrap" bind:offsetHeight={filterBarHeight}>
        <div class="active-filter">
          <span>{t(`discover.filter_${activeFilter.field}`)}: <strong>{activeFilter.value}</strong></span>
          <button type="button" class="clear-filter theme-ghost-button" onclick={clearUserFilter}
            aria-label={t('common.clearSearch')} title={t('common.clearSearch')}>
            <FluentIcon name="Dismiss" size={12} />
          </button>
        </div>
      </div>
    {/if}
    {#if !recent && (staleSources.length || error)}
      <div class="catalog-notices" bind:offsetHeight={noticeHeight}>
        {#if staleSources.length}
          <p role="status">{t('discover.cachedResults', { sources: staleSources.join(', ') })}
            <button disabled={loading} onclick={list}>{t('discover.retry')}</button>
          </p>
        {/if}
        {#if error}
          <p role="alert">{t('discover.loadError')} <small>{error}</small>
            <button disabled={loading} onclick={() => directoryError ? initialize() : loadPages(failedFeeds)}>{t('discover.retry')}</button>
          </p>
        {/if}
      </div>
    {/if}
    <div class="results" bind:clientWidth={gridWidth}>
      {#if total}
        <div class="spacer" use:sizeGrid aria-busy={!recent && loading}>
          <div class="grid" class:fadeTop={scrollTop + toolbarHeight > gridTop}
            class:fadeBottom={scrollTop + viewportHeight < gridTop + gridHeight}
            style:top={windowTop + 'px'} style:--columns={columns} style:--gap={gap + 'px'}
            style:--discovery-card-height={cardHeight + 'px'}
            style:--mask-top={maskTop + 'px'} style:--mask-bottom={maskBottom + 'px'}>
            {#each Array(Math.max(0, end - start)) as _, offset (visible[start + offset] ? slots.get(visible[start + offset].key) : start + offset)}
              {@const index = start + offset}
              {@const item = visible[index]}
              <DiscoveryReveal pending={!item} {index}>
                {#if item}
                  {#key item.key}
                    <DiscoveryCard {item} source={item.source} selected={selectedKey === item.key && !uiStore.discoverySidebarCollapsed}
                      active={discoveryPreviewStore.isPlaying && discoveryPreviewStore.sourceId === item.source.id && discoveryPreviewStore.item?.id === item.id}
                      importing={busy.includes(item.key)}
                      added={!!imported[item.key] && savedPaths.has(imported[item.key])}
                      onselect={() => selectItem(item)} onpreview={() => preview(item)} onimport={() => add(item)} />
                  {/key}
                {/if}
              </DiscoveryReveal>
            {/each}
          </div>
        </div>
      {:else if recent || (!loading && !error)}
        <div class="empty" style:min-height={Math.max(0, viewportHeight - gridTop) + 'px'}>
          <ViewEmptyState icon={sources.length && recent ? 'Headphones' : 'GlobeSearch'}
            title={t(!sources.length ? 'discover.noSourcesTitle' : recent ? 'discover.noRecentTitle' : 'discover.noResults')}
            description={t(!sources.length ? 'discover.noSources' : recent ? 'discover.noRecent' : submitted ? 'discover.searchHint' : 'discover.emptyCatalogHint')} />
        </div>
      {/if}
      {#if !recent && loading}<p class="sr-only" role="status">{t('discover.loading')}</p>{/if}
    </div>
  </div>
  </CustomScrollViewer>
</section>
<RightSidebar label={t('discover.details')} available={!!selectedKey} collapsed={uiStore.discoverySidebarCollapsed}
  ontoggle={() => uiStore.setDiscoverySidebarCollapsed(!uiStore.discoverySidebarCollapsed)}>
  {#if detailTarget}
    {#key detailTarget.key}
      <DiscoveryDetails
        item={detailTarget}
        source={detailTarget.source}
        onfilter={canSearch ? applyUserFilter : undefined}
        onloaded={mergeItemDetails}
      />
    {/key}
  {/if}
</RightSidebar>
</div>

<style>
  .discovery-layout { display: flex; height: 100%; min-height: 0; }
  .discovery {
    flex: 1; min-width: 0; display: flex;
    height: 100%;
    position: relative;
    overflow: hidden;
    color: var(--text-primary);
    background: var(--bg-primary);
    border-radius: var(--radius-md) 0 0 var(--radius-md);
    container-type: inline-size;
  }
  .discovery.has-sidebar { border-radius: var(--radius-md); }
  header {
    display: flex;
    align-items: center;
    gap: 20px;
    padding: 32px 16px 24px;
    background: linear-gradient(180deg, var(--accent-subtle), transparent);
  }
  .hero-icon {
    height: 82px;
    width: 82px;
    flex-shrink: 0;
    border-radius: var(--radius-xl);
    display: grid;
    place-items: center;
    background: var(--accent-subtle);
    color: var(--text-primary);
  }
  h1 {
    font-size: clamp(32px, 5cqw, 54px);
    letter-spacing: -0.04em;
    margin: 0;
    line-height: 1.08;
    font-weight: 750;
  }
  .source-count {
    margin: 9px 0 0;
    font-size: 12px;
    line-height: 1;
    color: var(--text-secondary);
  }
  .content {
    padding: 0 16px 30px;
  }
  .toolbar,
  .tabs,
  form {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .toolbar {
    justify-content: space-between;
    flex-wrap: nowrap;
    position: sticky;
    top: 0;
    z-index: 2;
    background: var(--bg-primary);
    margin: 0 0 8px;
    padding: 8px 0 10px;
  }
  .tabs {
    flex: 0 0 auto;
  }
  .search-slot {
    flex: 1 1 0;
    min-width: 32px;
    justify-content: flex-end;
    container-type: inline-size;
    overflow: clip;
    overflow-clip-margin: 4px;
  }
  button {
    border: 1px solid var(--control-stroke);
    font: inherit;
    font-size: 13px;
    border-radius: var(--radius-md);
    background: var(--control-fill);
    color: var(--text-primary);
    padding: 7px 12px;
    cursor: pointer;
  }
  button:hover {
    background: var(--control-fill-hover);
  }
  button:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }
  .tabs button {
    border-radius: 99px;
    white-space: nowrap;
  }
  .tabs button.selected {
    background: var(--text-primary);
    color: var(--bg-primary);
    border-color: transparent;
    font-weight: 600;
  }
  .sr-only {
    position: absolute; width: 1px; height: 1px; overflow: hidden;
    clip-path: inset(50%); white-space: nowrap;
  }
  .spacer { position: relative; overflow-anchor: none; overflow: clip; }
  @media (prefers-reduced-motion: no-preference) {
    .spacer:global(.paging) { transition: height var(--transition-normal); }
  }
  .grid {
    position: absolute; inset-inline: 0;
    display: grid; grid-template-columns: repeat(var(--columns), minmax(0, 1fr)); gap: var(--gap);
    --fade-start: -20px;
    --fade-end: calc(100% + 20px);
  }
  .grid.fadeTop { --fade-start: var(--mask-top); }
  .grid.fadeBottom { --fade-end: var(--mask-bottom); }
  .fadeTop, .fadeBottom {
    mask-image: linear-gradient(to bottom, transparent var(--fade-start), black calc(var(--fade-start) + 16px),
      black calc(var(--fade-end) - 16px), transparent var(--fade-end));
  }
  .active-filter-wrap {
    padding-bottom: 8px;
  }
  .active-filter {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    padding: 4px 6px 4px 10px;
    border-radius: 99px;
    background: var(--control-fill);
    border: 1px solid var(--control-stroke);
    font-size: 12px;
    color: var(--text-secondary);
  }
  .active-filter span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .active-filter strong {
    color: var(--text-primary);
    font-weight: 600;
  }
  .clear-filter {
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    flex: none;
  }
  .catalog-notices p {
    margin: 0; padding: 6px 0;
    font-size: 13px;
    color: var(--text-secondary);
  }
  .content.empty-content { padding-bottom: 0; }
  .empty { display: flex; }
  .catalog-notices small {
    display: block;
    margin-block: 4px;
    white-space: pre-line;
    overflow-wrap: anywhere;
  }
  @container (max-width:580px) {
    header {
      padding: 22px 12px 18px;
      gap: 14px;
    }
    .hero-icon {
      width: 60px;
      height: 60px;
    }
    .content {
      padding: 0 12px 20px;
    }

  }
</style>
