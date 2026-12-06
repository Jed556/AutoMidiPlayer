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
  import { availableDiscoverySorts, discoveryItem, sortDiscoveryItems, type DiscoveryFilterField, type DiscoverySort, type DiscoverySource, type OnlineMidiItem } from '$shared/types/onlineMidi';
  import SortMenu from '../components/Common/SortMenu.svelte';
  import Dropdown from '../components/Common/Dropdown.svelte';
  import CustomScrollViewer from '../components/Common/CustomScrollViewer.svelte';
  import DiscoveryDetails from '../components/Common/DiscoveryDetails.svelte';
  import DiscoverySourceIcon from '../components/Common/DiscoverySourceIcon.svelte';
  import RightSidebar from '../components/Common/RightSidebar.svelte';
  import DiscoveryCard from '../components/Common/DiscoveryCard.svelte';
  import ViewEmptyState from '../components/Common/ViewEmptyState.svelte';
  import ExpandableSearchBox from '../components/Common/ExpandableSearchBox.svelte';
  import DiscoveryReveal from '../components/Common/DiscoveryReveal.svelte';
  import FluentIcon from '../components/Icons/FluentIcon.svelte';

  let sources = $state<DiscoverySource[]>([]);
  let sourceId = $state('');
  let source = $derived(sources.find((s) => s.id === sourceId));
  let query = $state(''),
    submitted = $state('');
  let activeFilter = $state<{ field: DiscoveryFilterField; value: string } | null>(null);
  let submittedField = $state<DiscoveryFilterField | undefined>(undefined);
  let items = $state<OnlineMidiItem[]>([]);
  let cursor = $state<string | null>(null);
  let loading = $state(true),
    error = $state(''),
    failedMore = $state(false);
  let recent = $state(false);
  let stale = $state(false);
  let history = $state<Record<string, OnlineMidiItem[]>>({});
  let busy = $state<string[]>([]);
  let imported = $state<Record<string, string>>({});
  let scrollPane = $state<HTMLDivElement>();
  let toolbar: HTMLDivElement;
  let searchTimer: ReturnType<typeof setTimeout>;
  let selected = $state<OnlineMidiItem | null>(null);
  let detailTarget = $state<{ item: OnlineMidiItem; source: DiscoverySource } | null>(null);
  let detailClearTimer: ReturnType<typeof setTimeout> | undefined;
  const seenCursors = new Set<string>();
  let scrollTop = $state(0);
  let viewportHeight = $state(0);
  let gridWidth = $state(0);
  let headerHeight = $state(0);
  let toolbarHeight = $state(0);
  let filterBarHeight = $state(0);
  let cacheNoticeHeight = $state(0);
  const cardHeight = 116;
  const minCardWidth = 280;
  const gap = 12;
  const rowHeight = cardHeight + gap;
  const columns = $derived(Math.max(1, Math.floor((gridWidth + gap) / (minCardWidth + gap))));
  let revision = 0,
    disposed = false;

  let sort = $state<DiscoverySort>('default');
  const resultItems = $derived(recent ? (history[sourceId] ?? []) : items);
  const sortLabels = {
    default: 'discover.sortDefault', newest: 'discover.newest', oldest: 'discover.oldest',
    likes: 'discover.mostLiked', views: 'discover.mostViewed', downloads: 'discover.sortDownloads', title: 'discover.sortTitle',
  } as const;
  const sortOptions = $derived(availableDiscoverySorts(resultItems).map(value => ({ value, label: t(sortLabels[value]) })));
  const effectiveSort = $derived(sortOptions.some(option => option.value === sort) ? sort : 'default');
  const visible = $derived(sortDiscoveryItems(resultItems, effectiveSort, i18n.currentLocale));
  const slots = $derived(new Map(resultItems.map((item, index) => [item.id, index])));
  let savedPaths = $derived(new Set(libraryStore.songs.map((song) => song.filePath)));
  const key = (id: string) => JSON.stringify([sourceId, id]);

  const gridTop = $derived(
    headerHeight + toolbarHeight + 8 +
    (activeFilter && !recent ? filterBarHeight : 0) +
    (stale && !recent ? cacheNoticeHeight : 0)
  );
  const viewportRows = $derived(Math.max(2, Math.ceil((viewportHeight - toolbarHeight) / rowHeight)));
  const loadedRows = $derived(Math.ceil(visible.length / columns));
  const loadedHeight = $derived(Math.max(0, loadedRows * rowHeight - gap));
  // Reserve the same slots before and during the request, including the rest of a partial row.
  const hasTail = $derived(!recent && !error && (loading || !!cursor));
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
    if (!recent && !loading && !error && cursor && gridWidth && viewportHeight &&
        scrollTop + viewportHeight + viewportRows * rowHeight / 2 >= gridTop + loadedHeight) {
      untrack(() => void list(true));
    }
  });

  function sizeGrid(node: HTMLDivElement) {
    let lastColumns = 0;
    let lastViewport = 0;
    $effect(() => {
      const height = gridHeight;
      const canAnimate = failedMore && !recent && effectiveSort === 'default' &&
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
      const selectedIndex = selected ? visible.findIndex(item => item.id === selected?.id) : -1;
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

  function selectItem(item: OnlineMidiItem) {
    if (selected?.id === item.id && !uiStore.discoverySidebarCollapsed) {
      clearSelection();
      return;
    }
    clearTimeout(detailClearTimer);
    selected = item;
    detailTarget = source ? { item, source } : null;
    uiStore.setDiscoverySidebarCollapsed(false);
  }
  function mergeItemDetails(detail: OnlineMidiItem) {
    items = items.map((entry) => entry.id === detail.id ? detail : entry);
    if (selected?.id === detail.id) selected = detail;
    if (detailTarget?.item.id === detail.id) {
      detailTarget = { ...detailTarget, item: detail };
    }
    discoveryPreviewStore.mergeItem(detail);
    const list = history[sourceId];
    if (list?.some((entry) => entry.id === detail.id)) {
      history[sourceId] = list.map((entry) => entry.id === detail.id ? detail : entry);
    }
  }
  function clearSelection(immediate = false) {
    clearTimeout(detailClearTimer);
    uiStore.setDiscoverySidebarCollapsed(true);
    selected = null;
    if (immediate || animationStore.isOff || animationStore.durationMs <= 0) {
      detailTarget = null;
      return;
    }
    detailClearTimer = setTimeout(() => {
      if (!selected) detailTarget = null;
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
    if (!recent && source && (query.trim() !== submitted || submittedField !== activeFilter?.field || error)) void list();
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
  async function list(more = false) {
    const request = ++revision;
    if (!more) {
      scrollToResults();
      clearSelection();
      seenCursors.clear();
      items = [];
      stale = false;
      cursor = null;
      submitted = activeFilter ? activeFilter.value : query.trim();
      submittedField = activeFilter?.field;
    }
    loading = true;
    error = '';
    failedMore = more;
    try {
      const page = await api.onlineMidi.page(sourceId, submitted, more ? cursor : null, submittedField);
      if (disposed || request !== revision) return;
      // Sorting a new page can insert songs above the viewport. Keep its first song at the same offset.
      const top = scrollPane?.scrollTop ?? 0;
      const row = Math.floor((top + toolbarHeight - gridTop) / rowHeight);
      const anchor = more && !recent && effectiveSort !== 'default' ? visible[row * columns] : undefined;
      items = [...new Map([...items, ...page.items].map((item) => [item.id, item])).values()];
      stale ||= !!page.stale;
      if (cursor) seenCursors.add(cursor);
      cursor = page.nextCursor && !seenCursors.has(page.nextCursor) ? page.nextCursor : null;
      if (anchor) {
        const index = visible.findIndex(item => item.id === anchor.id);
        const delta = (Math.floor(index / columns) - row) * rowHeight;
        if (index >= 0 && delta) void tick().then(() => {
          if (!disposed && request === revision && !recent && scrollPane?.scrollTop === top) {
            scrollTop = scrollPane.scrollTop = top + delta;
          }
        });
      }
    } catch (e) {
      if (request === revision) error = String(e);
    } finally {
      if (request === revision) loading = false;
    }
  }
  async function initialize() {
    loading = true;
    error = '';
    try {
      const [directory, downloads] = await Promise.all([api.onlineMidi.sources(), api.onlineMidi.downloads()]);
      imported = Object.fromEntries(downloads.map(([source, item, path]) => [JSON.stringify([source, item]), path]));
      sources = directory;
      if (disposed) return;
      sourceId = sources[0]?.id ?? '';
      for (const s of sources) {
        try {
          history[s.id] = JSON.parse(localStorage.getItem('discover.recent.' + s.id) ?? '[]')
            .slice(0, 24)
            .map(discoveryItem);
        } catch {
          history[s.id] = [];
        }
      }
      if (sourceId) await list();
      else loading = false;
    } catch (e) {
      loading = false;
      error = String(e);
    }
  }
  async function preview(item: OnlineMidiItem) {
    if (!source) return;
    const togglingSame = discoveryPreviewStore.sourceId === source.id && discoveryPreviewStore.item?.id === item.id;
    if ((!togglingSame || discoveryPreviewStore.paused) && playbackStore.isPlaying) {
      await playbackStore.pause();
    }
    await discoveryPreviewStore.preview(source, item, rememberPreview);
  }
  function rememberPreview(id: string, item: OnlineMidiItem) {
    let existing = history[id] ?? [];
    if (disposed) {
      try {
        const parsed = JSON.parse(localStorage.getItem('discover.recent.' + id) ?? '[]');
        if (Array.isArray(parsed)) {
          existing = parsed.slice(0, 24).map(discoveryItem);
        }
      } catch {
        existing = [];
      }
    }
    const next = [item, ...existing.filter((song) => song.id !== item.id)].slice(0, 24);
    if (!disposed) {
      history[id] = next;
    }
    try {
      localStorage.setItem('discover.recent.' + id, JSON.stringify(next));
    } catch {
      /* In-memory history remains available. */
    }
  }
  let collisionDialogs = Promise.resolve();
  async function add(item: OnlineMidiItem) {
    const token = key(item.id);
    busy = [...busy, token];
    try {
      const source = sourceId;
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
<section class="discovery" class:has-sidebar={!!selected} bind:clientHeight={viewportHeight}>
  <CustomScrollViewer overlayScrollbar bind:scrollContainer={scrollPane}
    ariaLabel={t('nav.discover')} onscroll={(event) => scrollTop = (event.currentTarget as HTMLElement).scrollTop}
    contentStyle="display: block; position: relative; scroll-padding-top: 64px;" fadeTop={false} fadeBottom={false}>
  <header bind:offsetHeight={headerHeight}>
    <div class="hero-icon" aria-hidden="true"><FluentIcon name="GlobeSearch" size={49} /></div>
    <div>
      <h1>{t('nav.discover')}</h1>
      {#if source}<div class="source-line">
          <DiscoverySourceIcon
            sourceId={source.id}
            icon={source.icon}
            size={16}
            radius={4}
            fallback={source.verified ? 'ShieldCheckmark' : 'GlobeSearch'}
          /><span class="source-name">{source.name}</span>{#if source.verified}<span class="dot">·</span><span>{t('discover.verified')}</span>{/if}
        </div>{/if}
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
      {#if source && !recent && source.endpoints.search}
        <form class="search-slot" role="search" onsubmit={(e) => { e.preventDefault(); submitSearch(); }}>
          <ExpandableSearchBox bind:value={() => query, updateQuery}
            expandedWidth="min(240px, max(32px, 100cqi))"
            placeholder={t('discover.searchPlaceholder', { source: source.name })} />
        </form>
      {/if}
      {#if source || sources.length}
        <div class="catalog-controls">
          {#if sources.length}
            <Dropdown
              class="source-selector"
              variant="ghost"
              align="right"
              ariaLabel={t('discover.source')}
              title={t('discover.source')}
              options={sources.map((s) => ({ value: s.id, label: s.name }))}
              value={sourceId}
              onchange={(nextId) => {
                if (!nextId || nextId === sourceId) return;
                clearTimeout(searchTimer);
                discoveryPreviewStore.stop();
                sourceId = String(nextId);
                query = '';
                activeFilter = null;
                void list();
              }}
            />
          {/if}
          {#if source}
            <SortMenu options={sortOptions} value={effectiveSort}
              title={t(recent ? 'discover.sort' : 'discover.sortLoaded')}
              onselect={(value) => { sort = value; scrollToResults(); }} />
          {/if}
        </div>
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
    {#if stale && !recent}<p class="cache-status" bind:offsetHeight={cacheNoticeHeight} role="status">
        {t('discover.cachedResults')} <button onclick={() => list()}>{t('discover.retry')}</button>
      </p>{/if}
    <div class="results" bind:clientWidth={gridWidth}>
      {#if total}
        <div class="spacer" use:sizeGrid aria-busy={!recent && loading}>
          <div class="grid" class:fadeTop={scrollTop + toolbarHeight > gridTop}
            class:fadeBottom={scrollTop + viewportHeight < gridTop + gridHeight}
            style:top={windowTop + 'px'} style:--columns={columns} style:--gap={gap + 'px'}
            style:--discovery-card-height={cardHeight + 'px'}
            style:--mask-top={maskTop + 'px'} style:--mask-bottom={maskBottom + 'px'}>
            {#each Array(Math.max(0, end - start)) as _, offset (visible[start + offset] ? slots.get(visible[start + offset].id) : start + offset)}
              {@const index = start + offset}
              {@const item = visible[index]}
              <DiscoveryReveal pending={!item} {index}>
                {#if item && source}
                  {#key key(item.id)}
                    <DiscoveryCard {item} {source} selected={selected?.id === item.id && !uiStore.discoverySidebarCollapsed}
                      active={discoveryPreviewStore.isPlaying && discoveryPreviewStore.sourceId === sourceId && discoveryPreviewStore.item?.id === item.id}
                      importing={busy.includes(key(item.id))}
                      added={!!imported[key(item.id)] && savedPaths.has(imported[key(item.id)])}
                      onselect={() => selectItem(item)} onpreview={() => preview(item)} onimport={() => add(item)} />
                  {/key}
                {/if}
              </DiscoveryReveal>
            {/each}
          </div>
        </div>
      {:else if recent || (!loading && !error)}
        <div class="empty" style:min-height={Math.max(0, viewportHeight - gridTop) + 'px'}>
          <ViewEmptyState icon={source && recent ? 'Headphones' : 'GlobeSearch'}
            title={t(!source ? 'discover.noSourcesTitle' : recent ? 'discover.noRecentTitle' : 'discover.noResults')}
            description={t(!source ? 'discover.noSources' : recent ? 'discover.noRecent' : submitted ? 'discover.searchHint' : 'discover.emptyCatalogHint')} />
        </div>
      {/if}
      {#if !recent && loading}<p class="sr-only" role="status">{t('discover.loading')}</p>{/if}
      {#if !recent && error}<div class="notice" role="alert">
          {t('discover.loadError')} <small>{error}</small><button
            onclick={() => (source ? list(failedMore) : initialize())}>{t('discover.retry')}</button
          >
        </div>{/if}
    </div>
  </div>
  </CustomScrollViewer>
</section>
<RightSidebar label={t('discover.details')} available={!!selected} collapsed={uiStore.discoverySidebarCollapsed}
  ontoggle={() => uiStore.setDiscoverySidebarCollapsed(!uiStore.discoverySidebarCollapsed)}>
  {#if detailTarget}
    {#key JSON.stringify([detailTarget.source.id, detailTarget.item.id])}
      <DiscoveryDetails
        item={detailTarget.item}
        source={detailTarget.source}
        onfilter={detailTarget.source.endpoints.search ? applyUserFilter : undefined}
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
  .source-line {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 9px;
    font-size: 12px;
    line-height: 1;
    color: var(--text-secondary);
  }
  .source-line span {
    text-box: trim-both cap alphabetic;
  }
  .source-name {
    font-weight: 600;
    color: var(--text-primary);
  }
  .dot {
    opacity: 0.65;
  }
  .content {
    padding: 0 16px 30px;
  }
  .catalog-controls,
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
  .catalog-controls { flex: 0 0 auto; margin-inline-start: auto; }
  .catalog-controls :global(.source-selector) {
    align-self: center;
    max-width: min(100%, 200px);
  }
  .catalog-controls :global(.source-selector .dropdown-trigger) {
    height: 32px;
    padding: 0 8px;
    border-radius: 4px;
    font-size: 12.5px;
    font-weight: 500;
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
  .cache-status {
    margin: 0; padding: 6px 0;
    font-size: 13px;
    color: var(--text-secondary);
  }
  .notice {
    color: var(--text-secondary);
    text-align: center;
    padding: 32px 12px;
  }
  .content.empty-content { padding-bottom: 0; }
  .empty { display: flex; }
  .notice small {
    display: block;
    margin: 8px;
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
