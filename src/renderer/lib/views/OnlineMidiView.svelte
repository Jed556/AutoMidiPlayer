<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { Tween } from 'svelte/motion';
  import { cubicOut } from 'svelte/easing';
  import { api } from '../backend';
  import { t, i18n } from '../i18n';
  import { uiStore } from '../state/uiStore.svelte';
  import { animationStore } from '../state/animationStore.svelte';
  import { libraryStore } from '../state/libraryStore.svelte';
  import { settingsStore } from '../state/settingsStore.svelte';
  import { playbackStore } from '../state/playbackStore.svelte';
  import { discoveryPreviewStore } from '../state/discoveryPreviewStore.svelte';
  import { notificationCenter } from '../ui/notificationCenter.svelte';
  import {
    createDiscoveryCellPool, discoveryAnchorShift, discoveryCells, discoveryScrollBuffer,
    discoverySidebarLayout, rebaseDiscoveryLayout, retainDiscoveryRows, type DiscoverySidebarReflow,
  } from '../utils/discoveryReflow';
  import { importMidiFilesWithFeedback } from '../utils/playlistActions';
  import {
    appendDiscoveryPage, createDiscoveryFeeds, discoveryKey, discoverySong, groupDiscoverySongs, interleaveSources,
    type DiscoveryFeed, type DiscoveryGroup, type DiscoverySong,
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
  import DiscoveryCardSkeleton from '../components/Common/DiscoveryCardSkeleton.svelte';
  import DiscoveryGridPlaceholder from '../components/Common/DiscoveryGridPlaceholder.svelte';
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
  let sourceChoices = $state<Record<string, string>>({});
  let scrollPane = $state<HTMLDivElement>();
  let toolbar: HTMLDivElement;
  let searchTimer: ReturnType<typeof setTimeout>;
  let selectedKey = $state<string | null>(null);
  let detailTarget = $state<DiscoverySong | null>(null);
  let detailClearTimer: ReturnType<typeof setTimeout> | undefined;
  let scrollTop = $state(0);
  let scrollStepRows = $state(0);
  let viewportHeight = $state(0);
  let gridWidth = $state(0);
  let hostWidth = $state(0);
  let results: HTMLDivElement;
  let headerHeight = $state(0);
  let toolbarHeight = $state(0);
  let filterBarHeight = $state(0);
  let noticeHeight = $state(0);
  const cardHeight = 116;
  const minCardWidth = 280;
  const gap = 12;
  const rowHeight = cardHeight + gap;
  const overscanRows = 2;
  function columnCount(width: number) { return Math.max(1, Math.floor((width + gap) / (minCardWidth + gap))); }
  const layout = new Tween({ span: 1, origin: 0 }, { easing: cubicOut });
  let sidebarReflow = $state.raw<DiscoverySidebarReflow | null>(null);
  const columns = $derived(sidebarReflow?.endColumns ?? columnCount(gridWidth));
  const sliding = $derived(sidebarReflow ? discoverySidebarLayout(sidebarReflow, gridWidth, gap) : null);
  const span = $derived(sliding?.span ?? layout.current.span);
  const origin = $derived(sliding?.origin ?? layout.current.origin);
  const cardPitch = $derived(sliding?.cardPitch ?? (gridWidth + gap) / span);
  const canScaleGrid = typeof CSS !== 'undefined' && CSS.supports('transform', 'scaleX(calc(1cqi / 1px))');
  const availableWidth = '(100% - 2 * var(--gutter) + var(--gap))';
  const stripWidth = $derived(canScaleGrid ? cardPitch + 'px' : `calc(${availableWidth} / ${span})`);
  // The container can resize before ResizeObserver runs. Scale the strip to
  // the live width in CSS so even that frame fills both edges of the viewport.
  const stripTransform = $derived(canScaleGrid
    ? `scaleX(calc((100cqi - 2 * var(--gutter) + var(--gap)) / ${span * cardPitch}px))` : null);

  function cardTransform(column: number) {
    return canScaleGrid ? `translateX(${column * cardPitch}px)` : `translateX(${column * 100}%)`;
  }
  let revision = 0,
    disposed = false;

  let sort = $state<DiscoverySort>('default');
  const recentItems = $derived(interleaveSources(sources.map(source =>
    (history[source.id] ?? []).map(item => discoverySong(source, item))
  )).sort((a, b) => b.previewedAt - a.previewedAt));
  const resultItems = $derived(groupDiscoverySongs(
    recent ? recentItems : interleaveSources(feeds.map(feed => feed.items)), sources,
  ));
  const sortLabels = {
    default: 'discover.sortDefault', newest: 'discover.newest', oldest: 'discover.oldest',
    likes: 'discover.mostLiked', views: 'discover.mostViewed', downloads: 'discover.sortDownloads', title: 'discover.sortTitle',
  } as const;
  const sortOptions = $derived(availableDiscoverySorts(resultItems).map(value => ({ value, label: t(sortLabels[value]) })));
  const effectiveSort = $derived(sortOptions.some(option => option.value === sort) ? sort : 'default');
  const visible = $derived(sortDiscoveryItems(resultItems, effectiveSort, i18n.currentLocale));
  let savedPaths = $derived(new Set(libraryStore.songs.map((song) => song.filePath)));
  const savedHashes = $derived(new Set(libraryStore.songs.map(song => song.fileHash).filter(Boolean)));

  const gridTop = $derived(
    headerHeight + toolbarHeight + 8 +
    (activeFilter && !recent ? filterBarHeight : 0) +
    (!recent && (staleSources.length || error) ? noticeHeight : 0)
  );
  const viewportRows = $derived(Math.max(2, Math.ceil((viewportHeight - toolbarHeight) / rowHeight)));
  const firstVisibleRow = $derived(Math.max(0, Math.floor((scrollTop + toolbarHeight - gridTop) / rowHeight)));
  const endVisibleRow = $derived(Math.max(0, Math.ceil((scrollTop + viewportHeight - gridTop) / rowHeight)));
  const spareRows = $derived(Math.min(viewportRows, Math.max(1, Math.floor(48 / columns))));
  const loadedRows = $derived(Math.max(0, Math.ceil((visible.length - origin) / span)));
  const loadedHeight = $derived(Math.max(0, loadedRows * rowHeight - gap));
  // Reserve the same slots before and during the request, including the rest of a partial row.
  const hasTail = $derived(!recent && (loading || nextFeeds.length > 0));
  const rows = $derived(loadedRows + (hasTail ? viewportRows : 0));
  const total = $derived(hasTail ? Math.max(0, Math.ceil(origin + rows * span)) : visible.length);
  const gridHeight = $derived(Math.max(0, rows * rowHeight - gap));
  const firstRow = $derived(Math.max(0, Math.min(rows - 1, firstVisibleRow - overscanRows)));
  const endRow = $derived(Math.min(rows, Math.max(1, endVisibleRow + overscanRows)));
  const reflowing = $derived(!!sidebarReflow || span !== columns || origin !== 0);
  const buffer = $derived(discoveryScrollBuffer(spareRows, reflowing ? 0 : scrollStepRows));
  // Cache song slots so changing the number of columns keeps the same cards mounted.
  let cached = $state.raw({ first: 0, end: 0 });
  const cachedRows = $derived({
    first: Math.max(0, Math.min(rows, Math.floor((cached.first - origin) / span))),
    end: Math.max(0, Math.min(rows, Math.ceil((cached.end - origin) / span))),
  });
  const mounted = $derived(reflowing
    ? retainDiscoveryRows(cachedRows, firstRow, endRow, rows, Math.max(endRow - firstRow, cachedRows.end - cachedRows.first))
    : cachedRows);
  const assignCells = createDiscoveryCellPool();
  const positions = $derived(discoveryCells(mounted.first, mounted.end, span, total, origin));
  const cells = $derived.by(() => {
    const focused = scrollPane?.ownerDocument.activeElement?.closest<HTMLElement>('[data-discovery-song]');
    return assignCells(reflowing ? positions.filter(cell => cell.edge === null) : positions,
      index => visible[index]?.key, focused?.dataset.discoverySong);
  });
  const edges = $derived(reflowing ? positions.filter(cell => cell.edge !== null && cell.row >= firstRow && cell.row < endRow) : []);
  const windowTop = $derived(mounted.first * rowHeight);
  const windowHeight = $derived(Math.max(0, (mounted.end - mounted.first) * rowHeight - gap));

  function handleScroll(event: Event) {
    const next = (event.currentTarget as HTMLElement).scrollTop;
    const delta = next - scrollTop;
    if (reflowing && Math.abs(delta) > rowHeight) {
      sidebarReflow = null;
      void layout.set({ span: columnCount(gridWidth), origin: 0 }, { duration: 0 });
    }
    if (delta) scrollStepRows = Math.sign(delta) * Math.ceil(Math.abs(delta) / rowHeight);
    scrollTop = next;
  }

  $effect.pre(() => {
    if (reflowing) return;
    const first = firstRow, end = endRow;
    const ahead = spareRows;
    const capacity = viewportRows + 1 + 2 * (overscanRows + ahead);
    const requiredFirst = Math.max(0, first - buffer.before);
    const requiredEnd = Math.max(end, Math.min(loadedRows, end + buffer.after));
    const count = columns;
    const current = untrack(() => cachedRows);
    let range = retainDiscoveryRows(current, requiredFirst, requiredEnd, rows, capacity);
    function cacheRange() {
      cached = { first: range.first * count, end: range.end * count };
    }
    if (range.first !== current.first || range.end !== current.end) cacheRange();
    if (loading || first >= loadedRows || first === end || typeof requestIdleCallback !== 'function') return;

    // Once scrolling settles, prepare nearby songs one idle row at a time.
    // Visible rows and their overscan are always mounted synchronously above.
    const min = Math.max(0, first - ahead);
    const max = Math.min(loadedRows, end + ahead);
    if (range.end - range.first >= capacity || (range.first <= min && range.end >= max)) return;
    function prepareRow(deadline: IdleDeadline) {
      if (deadline.timeRemaining() >= 4) {
        const forward = range.end < max && (range.first <= min || range.end - end <= first - range.first);
        range = forward ? { ...range, end: range.end + 1 } : { ...range, first: range.first - 1 };
        cacheRange();
      }
      if (range.end - range.first < capacity && (range.first > min || range.end < max)) idle = requestIdleCallback(prepareRow);
    }
    let idle: number | undefined;
    const quiet = window.setTimeout(() => { idle = requestIdleCallback(prepareRow); }, 120);
    return () => {
      clearTimeout(quiet);
      if (idle !== undefined) cancelIdleCallback(idle);
    };
  });

  $effect(() => {
    const prefetchRows = scrollStepRows > 0 ? Math.max(buffer.after, viewportRows / 2) : viewportRows / 2;
    if (!recent && !loading && nextFeeds.length && gridWidth && viewportHeight &&
        scrollTop + viewportHeight + prefetchRows * rowHeight >= gridTop + loadedHeight) {
      untrack(() => void loadPages(nextFeeds));
    }
  });

  function sizeGrid(node: HTMLDivElement) {
    let lastColumns = 0;
    let lastViewport = 0;
    $effect(() => {
      const height = gridHeight;
      const canAnimate = paging && !recent && effectiveSort === 'default' &&
        !reflowing && columns === lastColumns && viewportHeight === lastViewport;
      node.classList.toggle('paging', canAnimate);
      node.style.height = height + 'px';
      lastColumns = span;
      lastViewport = viewportHeight;
    });
  }

  let measured = false;
  function anchorShift(next: number) {
    const top = scrollTop + toolbarHeight - gridTop;
    if (!measured || top < 0) return 0;
    const row = Math.floor(top / rowHeight);
    const first = Math.max(0, Math.min(visible.length - 1, Math.ceil(origin + row * span - 0.5)));
    let anchor = first;
    if (!hasTail && scrollPane && scrollPane.scrollHeight - scrollPane.clientHeight - scrollTop <= 1) {
      anchor = Math.max(0, visible.length - 1);
    } else if (selectedKey) {
      const end = Math.ceil(origin + endVisibleRow * span);
      const offset = visible.slice(first, end).findIndex(group => group.variants.some(item => item.key === selectedKey));
      if (offset >= 0) anchor += offset;
    }
    return Math.max(-row, discoveryAnchorShift(anchor, { span, origin }, next));
  }

  function followAnchor(shift: number) {
    if (!shift || !scrollPane) return;
    const target = layout.target;
    const anchoredTop = scrollTop + shift * rowHeight;
    scrollTop = anchoredTop;
    void tick().then(() => {
      if (disposed || !scrollPane || layout.target !== target) return;
      scrollPane.scrollTop = anchoredTop;
      scrollTop = scrollPane.scrollTop;
    });
  }

  function interruptSidebarReflow() {
    void layout.set({ span, origin }, { duration: 0 });
    sidebarReflow = null;
  }

  function mirrorCard(node: HTMLElement, songKey: () => string) {
    // Only the live half of a wrapping song needs controls, observers and artwork requests.
    $effect(() => {
      const key = CSS.escape(songKey());
      const card = node.closest('.row-window')?.querySelector(`[data-discovery-song="${key}"] article`);
      if (card) node.replaceChildren(card.cloneNode(true));
      else node.replaceChildren();
    });
  }

  function startSidebarReflow(event: TransitionEvent) {
    const panel = event.target;
    if (event.propertyName !== 'width' || !(panel instanceof HTMLElement) || !panel.classList.contains('right-sidebar') ||
        !measured || !gridWidth || !scrollPane || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    // Use the sidebar's actual CSS destination so restoring or reversing it
    // drives the same wrap as opening it for the first time.
    const transition = panel.getAnimations?.().find(a => 'transitionProperty' in a && a.transitionProperty === 'width');
    if (typeof KeyframeEffect === 'undefined' || !(transition?.effect instanceof KeyframeEffect)) return;
    const endWidth = parseFloat(String(transition.effect.getKeyframes().at(-1)?.width));
    if (!Number.isFinite(endWidth)) return;
    const endGridWidth = hostWidth - endWidth - (scrollPane.clientWidth - results.clientWidth);
    if (Math.abs(endGridWidth - gridWidth) < 1 || endGridWidth <= 0) return;
    const endColumns = columnCount(endGridWidth);
    if (span === endColumns && origin === 0) return;
    const shift = anchorShift(endColumns);
    const motion = { hostWidth, startWidth: gridWidth, endWidth: endGridWidth, endColumns,
      start: rebaseDiscoveryLayout({ span, origin }, shift) };
    sidebarReflow = motion;
    void layout.set({ span: endColumns, origin: 0 }, { duration: 0 });
    followAnchor(shift);
    void transition.finished.then(() => {
      if (sidebarReflow === motion) sidebarReflow = null;
    }, () => {
      if (sidebarReflow === motion && !disposed) interruptSidebarReflow();
    });
  }

  $effect.pre(() => {
    if (sidebarReflow) {
      if (hostWidth !== sidebarReflow.hostWidth) untrack(interruptSidebarReflow);
      return;
    }
    const next = columns;
    if (!gridWidth) return;
    untrack(() => {
      if (measured && next === layout.target.span && !layout.target.origin) return;
      const shift = anchorShift(next);
      const duration = measured && !matchMedia('(prefers-reduced-motion: reduce)').matches ? animationStore.durationMs : 0;
      // Rebase the current layout into the destination row coordinates before
      // interpolating. Distance travelled now depends only on the visible rows.
      const target = { span: next, origin: 0 };
      void layout.set(rebaseDiscoveryLayout({ span, origin }, shift), { duration: 0 });
      void layout.set(target, { duration });
      measured = true;
      followAnchor(shift);
    });
  });

  function currentItem(group: DiscoveryGroup) {
    const choice = sourceChoices[group.key];
    return group.variants.find(item => item.key === choice)
      ?? group.variants.find(item => item.key === selectedKey)
      ?? group.variants[0];
  }
  function switchSource(group: DiscoveryGroup, next: DiscoverySong) {
    sourceChoices[group.key] = next.key;
    if (selectedKey) {
      selectedKey = next.key;
      detailTarget = next;
    }
  }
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
    const feed = feeds.find(feed => feed.source.id === source.id);
    const entry = feed?.items.find(item => item.id === detail.id);
    const list = history[source.id];
    const knownHash = entry?.fileHash ?? list?.find(item => item.id === detail.id)?.fileHash;
    if (!detail.fileHash && knownHash) detail = { ...detail, fileHash: knownHash };
    const song = discoverySong(source, detail);
    if (entry) Object.assign(entry, detail, { artwork: detail.artwork });
    if (detailTarget?.key === song.key) detailTarget = song;
    discoveryPreviewStore.mergeItem(source.id, detail);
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
    sourceChoices = {};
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
        const anchor = !recent && row > 0 ? visible[Math.ceil(origin + row * span)] : undefined;
        appendDiscoveryPage(feed, page);
        if (anchor) void tick().then(() => {
          if (disposed || request !== revision || recent || !scrollPane || scrollPane.scrollTop !== top) return;
          const index = visible.findIndex(item => item.key === anchor.key);
          const delta = (Math.floor((index + 0.5 - origin) / span) - row) * rowHeight;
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
  function rememberHash(source: string, id: string, fileHash?: string) {
    if (!fileHash || disposed) return;
    const entry = feeds.find(feed => feed.source.id === source)?.items.find(item => item.id === id);
    if (entry) entry.fileHash = fileHash;
    const previous = history[source]?.find(item => item.id === id);
    if (previous) previous.fileHash = fileHash;
  }
  function rememberPreview(id: string, item: OnlineMidiItem) {
    rememberHash(id, item.id, item.fileHash);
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
      const { path, artworkPath, fileHash } = result;
      rememberHash(source, item.id, fileHash);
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
      if (savedSong && settingsStore.settings.fetchSongDetailsFromSources) {
        const artist = ['artist', 'arranger', 'uploader']
          .map((label) => item.details.find((d) => d.label.trim().toLowerCase() === label)?.value?.trim())
          .find(Boolean);
        await api.songs.saveSongMetadata(savedSong.id, {
          title: item.title.trim() || undefined,
          artist,
          album: item.details.find(d => d.label.trim().toLowerCase() === 'album')?.value.trim(),
          imagePath: artworkPath,
        });
        await libraryStore.reload();
      } else if (!savedSong && !count) {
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
      void layout.set(layout.target, { duration: 0 });
      clearSelection(true);
      clearTimeout(searchTimer);
      revision++;
    };
  });
</script>

<div class="discovery-layout" bind:clientWidth={hostWidth} ontransitionrun={startSidebarReflow}>
<section class="discovery" class:has-sidebar={!!selectedKey} bind:clientHeight={viewportHeight}>
  <CustomScrollViewer overlayScrollbar bind:scrollContainer={scrollPane} contentClass="discovery-viewport"
    ariaLabel={t('nav.discover')} onscroll={handleScroll}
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
    <div class="toolbar" bind:this={toolbar} bind:offsetHeight={toolbarHeight}
      class:fade-top={total > 0 && scrollTop + toolbarHeight > gridTop}>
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
    <div class="results" bind:this={results} bind:clientWidth={gridWidth}>
      {#if total && gridWidth}
        <div class="spacer" use:sizeGrid aria-busy={!recent && loading}
          class:fade-bottom={scrollTop + viewportHeight < gridTop + gridHeight}>
          {#if !reflowing && rows > viewportRows + overscanRows}
            <DiscoveryGridPlaceholder count={total} {columns} width={gridWidth} {cardHeight} {gap} />
          {/if}
          <div class="grid" class:reflowing style:top={reflowing ? windowTop + 'px' : null} style:--gap={gap + 'px'}
            style:height={reflowing ? windowHeight + 'px' : null}
            style:--discovery-card-height={cardHeight + 'px'}>
            <div class="row-window" style:top={reflowing ? -windowTop + 'px' : null}
              style:transform={stripTransform} style:width={stripWidth}>
              {#each cells as { index, row, column, slot } (slot)}
                {@const group = visible[index]}
                {@const item = group && currentItem(group)}
                <div class="cell" data-discovery-song={group?.key}
                  style:transform={cardTransform(column)}
                  style:top={row * rowHeight + 'px'}>
                  <DiscoveryReveal pending={!item} {index}>
                    {#if item}
                      {@const variants = group.variants}
                      {@const next = variants[(variants.indexOf(item) + 1) % variants.length]}
                      <DiscoveryCard {item} source={item.source} selected={selectedKey === item.key && !uiStore.discoverySidebarCollapsed}
                        {variants} nextSource={next.source} onswitch={() => switchSource(group, next)}
                        active={discoveryPreviewStore.isPlaying && discoveryPreviewStore.sourceId === item.source.id && discoveryPreviewStore.item?.id === item.id}
                        visibleArtwork={row >= firstVisibleRow && row < endVisibleRow}
                        importing={variants.some(v => busy.includes(v.key))}
                        added={!!group.fileHash && savedHashes.has(group.fileHash) || variants.some(v => savedPaths.has(imported[v.key]))}
                        onselect={() => selectItem(item)} onpreview={() => preview(item)} onimport={() => add(item)} />
                    {/if}
                  </DiscoveryReveal>
                </div>
              {/each}
              {#each edges as { index, row, column, edge } (edge)}
                {@const item = visible[index]}
                {@const liveRow = Math.floor((index + 0.5 - origin) / span)}
                <div class="cell" inert aria-hidden="true" style:transform={cardTransform(column)}
                  style:top={row * rowHeight + 'px'}>
                  {#if item && liveRow >= mounted.first && liveRow < mounted.end}
                    <div use:mirrorCard={() => item.key}></div>
                  {:else}
                    <DiscoveryCardSkeleton {index} height={cardHeight} shimmer={false} />
                  {/if}
                </div>
              {/each}
            </div>
          </div>
        </div>
      {:else if !total && (recent || (!loading && !error))}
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
  @media (prefers-reduced-motion: reduce) {
    .discovery-layout :global(.right-sidebar) { transition: none; }
  }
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
  .discovery :global(.discovery-viewport) {
    background: var(--bg-primary);
    will-change: transform;
  }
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
    --gutter: 16px;
    padding: 0 var(--gutter) 30px;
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
    margin: 0 calc(-1 * var(--gutter)) 8px;
    padding: 8px var(--gutter) 10px;
  }
  .toolbar.fade-top::after {
    content: ''; position: absolute; inset-inline: 0; top: 100%; height: 16px;
    background: linear-gradient(to bottom, var(--bg-primary), transparent); pointer-events: none;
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
  .spacer {
    position: relative; display: flex; flex-direction: column;
    margin-inline: calc(-1 * var(--gutter)); overflow-anchor: none; overflow: clip;
  }
  .spacer::after {
    content: ''; position: sticky; z-index: 1; flex: 0 0 16px; pointer-events: none; visibility: hidden;
  }
  .spacer::after { bottom: 0; margin-top: auto; background: linear-gradient(to top, var(--bg-primary), transparent); }
  .spacer.fade-bottom::after { visibility: visible; }
  @media (prefers-reduced-motion: no-preference) {
    .spacer:global(.paging) { transition: height var(--transition-normal); }
  }
  .grid { position: absolute; inset-inline: 0; top: 0; z-index: 0; }
  .grid.reflowing::before, .grid.reflowing::after {
    content: ''; position: absolute; inset-block: 0; width: var(--gutter); z-index: 1; pointer-events: none;
  }
  .grid.reflowing::before { left: 0; background: linear-gradient(to right, var(--bg-primary), transparent); }
  .grid.reflowing::after { right: 0; background: linear-gradient(to left, var(--bg-primary), transparent); }
  /* One column plus its gap is the coordinate system for every card in the window. */
  .row-window { position: relative; margin-inline-start: var(--gutter); transform-origin: top left; }
  .cell {
    position: absolute; width: 100%; padding-right: var(--gap); box-sizing: border-box;
    contain: layout paint; overflow-clip-margin: 4px;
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
      --gutter: 12px;
      padding: 0 var(--gutter) 20px;
    }

  }
</style>
