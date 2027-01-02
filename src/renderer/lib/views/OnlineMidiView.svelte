<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { api } from '../backend';
  import { t, i18n } from '../i18n';
  import { uiStore } from '../state/uiStore.svelte';
  import { animationStore } from '../state/animationStore.svelte';
  import { libraryStore } from '../state/libraryStore.svelte';
  import { settingsStore } from '../state/settingsStore.svelte';
  import { pendingVerification, readHealth } from '../state/sourceHealthStore';
  import { playbackStore } from '../state/playbackStore.svelte';
  import { discoveryPreviewStore } from '../state/discoveryPreviewStore.svelte';
  import { notificationCenter } from '../ui/notificationCenter.svelte';
  import {
    createDiscoveryCellPool, discoveryAnchorShift, discoveryLayoutAt,
    discoveryScrollBuffer, discoverySlide, rebaseDiscoveryLayout, retainDiscoveryRows,
    type DiscoveryLayout, type DiscoveryReflow,
  } from '../utils/discoveryReflow';
  import { importMidiFilesWithFeedback } from '../utils/playlistActions';
  import {
    appendDiscoveryPage, countSourcesNeedingAttention, createDiscoveryFeeds, discoveryKey, discoverySong,
    groupDiscoverySongs, interleaveSources, staleDiscoveryCursor,
    type DiscoveryFeed, type DiscoveryGroup, type DiscoverySong,
  } from '../utils/discoveryPool';
  import {
    availableDiscoverySorts, defaultDiscoverySort, discoveryItem, sortDiscoveryItems,
    type DiscoveryFilterField, type DiscoverySort, type DiscoverySource, type OnlineMidiItem,
  } from '$shared/types/onlineMidi';
  import SortMenu from '../components/Common/SortMenu.svelte';
  import CustomScrollViewer from '../components/Common/CustomScrollViewer.svelte';
  import DiscoveryDetails from '../components/Discovery/DiscoveryDetails.svelte';
  import RightSidebar from '../components/Sidebar/RightSidebar.svelte';
  import DiscoveryCard from '../components/Discovery/DiscoveryCard.svelte';
  import DiscoveryCardSkeleton from '../components/Discovery/DiscoveryCardSkeleton.svelte';
  import DiscoveryGridPlaceholder from '../components/Discovery/DiscoveryGridPlaceholder.svelte';
  import SkeletonText from '../components/Text/SkeletonText.svelte';
  import ViewEmptyState from '../components/Common/ViewEmptyState.svelte';
  import InlineLink from '../components/Common/InlineLink.svelte';
  import SearchBox from '../components/Common/SearchBox.svelte';
  import DiscoveryReveal from '../components/Discovery/DiscoveryReveal.svelte';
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
    retrying = $state(false),
    directoryError = $state(''),
    paging = $state(false);
  const sourcesLoading = $derived(loading && !sources.length);
  const nextFeeds = $derived(feeds.filter(feed => feed.cursor && !feed.error));
  const retryFeeds = $derived(feeds.filter(feed => feed.error || feed.stale));
  const attentionCount = $derived(countSourcesNeedingAttention(settingsStore.settings.midiSources, sources, feeds, pendingVerification));
  let recent = $state(false);
  const unavailable = $derived(!recent && (!!directoryError || retryFeeds.length > 0));
  let history = $state<Record<string, RecentItem[]>>({});
  let busy = $state<string[]>([]);
  let imported = $state<Record<string, string>>({});
  // Reuse counts from Details and playback across searches without opening MIDIs for the grid.
  let trackCounts = $state<Record<string, number>>({});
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
  let hostWidth = $state(0);
  let panelWidth = $state(0);
  function gutter(width: number) { return width <= 580 ? 12 : 16; }
  const contentWidth = $derived(hostWidth - panelWidth);
  const gridWidth = $derived(Math.max(0, contentWidth - 2 * gutter(contentWidth)));
  let host: HTMLDivElement;
  let headerHeight = $state(0);
  let toolbarHeight = $state(0);
  let filterBarHeight = $state(0);
  const cardHeight = 116;
  const minCardWidth = 280;
  const gap = 12;
  const rowHeight = cardHeight + gap;
  const overscanRows = 2;
  function columnCount(width: number) { return Math.max(1, Math.floor((width + gap) / (minCardWidth + gap))); }
  type GridMotion = DiscoveryReflow & {
    fromPanel?: number; hostWidth: number; timing: KeyframeAnimationOptions;
    transition: Animation; animations: Animation[];
  };
  let motion = $state.raw<GridMotion | null>(null);
  const columns = $derived(columnCount(gridWidth));
  const wrapping = $derived(!!motion);
  const sliding = $derived(motion?.fromPanel !== undefined);
  let resizing = $state(false);
  const reflowing = $derived(wrapping || resizing);
  let previousColumns = 0;
  let lastHostWidth = 0;
  $effect.pre(() => {
    const previous = lastHostWidth;
    lastHostWidth = hostWidth;
    if (!previous || !hostWidth || animationStore.isOff) {
      resizing = false;
      return;
    }
    resizing = true;
    const settle = setTimeout(() => { resizing = false; }, 80);
    return () => clearTimeout(settle);
  });

  function cardTransform(row: number, column: number) {
    return `translate(${column * 100}%, ${row * rowHeight}px)`;
  }
  let revision = 0,
    disposed = false;

  let sort = $state<DiscoverySort>(defaultDiscoverySort);
  const recentItems = $derived(interleaveSources(sources.map(source =>
    (history[source.id] ?? []).map(item => discoverySong(source, item))
  )).sort((a, b) => b.previewedAt - a.previewedAt));
  const resultItems = $derived(groupDiscoverySongs(
    recent ? recentItems : interleaveSources(feeds.map(feed => feed.items)), sources,
  ));
  const sortLabels = {
    newest: 'discover.newest', oldest: 'discover.oldest',
    likes: 'discover.mostLiked', views: 'discover.mostViewed', downloads: 'discover.sortDownloads', title: 'discover.sortTitle',
  } as const;
  const sortOptions = $derived(availableDiscoverySorts(resultItems).map(value => ({ value, label: t(sortLabels[value]) })));
  const effectiveSort = $derived(sortOptions.some(option => option.value === sort) ? sort : defaultDiscoverySort);
  const visible = $derived(sortDiscoveryItems(resultItems, effectiveSort, i18n.currentLocale));
  let savedPaths = $derived(new Set(libraryStore.songs.map((song) => song.filePath)));
  const savedHashes = $derived(new Set(libraryStore.songs.map(song => song.fileHash).filter(Boolean)));

  const gridTop = $derived(
    headerHeight + toolbarHeight + 8 +
    (activeFilter && !recent ? filterBarHeight : 0)
  );
  const viewportRows = $derived(Math.max(2, Math.ceil((viewportHeight - toolbarHeight) / rowHeight)));
  const firstVisibleRow = $derived(Math.max(0, Math.floor((scrollTop + toolbarHeight - gridTop) / rowHeight)));
  const endVisibleRow = $derived(Math.max(0, Math.ceil((scrollTop + viewportHeight - gridTop) / rowHeight)));
  const spareRows = $derived(Math.min(viewportRows, Math.max(1, Math.floor(48 / columns))));
  const loadedRows = $derived(Math.ceil(visible.length / columns));
  const loadedHeight = $derived(Math.max(0, loadedRows * rowHeight - gap));
  // Reserve the same slots before and during the request, including the rest of a partial row.
  const hasTail = $derived(!recent && (loading || nextFeeds.length > 0));
  const rows = $derived(loadedRows + (hasTail ? viewportRows : 0));
  const total = $derived(hasTail ? rows * columns : visible.length);
  const gridHeight = $derived(Math.max(0, rows * rowHeight - gap));
  const firstRow = $derived(Math.max(0, Math.min(rows - 1, firstVisibleRow - overscanRows)));
  const endRow = $derived(Math.min(rows, Math.max(1, endVisibleRow + overscanRows)));
  const buffer = $derived(discoveryScrollBuffer(spareRows, reflowing ? 0 : scrollStepRows));
  // Cache song slots so changing the number of columns keeps the same cards mounted.
  let cached = $state.raw({ first: 0, end: 0 });
  const cachedRows = $derived({
    first: Math.min(rows, Math.floor(cached.first / columns)),
    end: Math.min(rows, Math.ceil(cached.end / columns)),
  });
  const slide = $derived(motion
    ? discoverySlide(motion, firstVisibleRow, endVisibleRow, total, gap, rowHeight) : null);
  const availableWidth = '(100% - 2 * var(--gutter) + var(--gap))';
  // Percentage translations track window drags between ResizeObserver
  // notifications, while the card's text and controls use real CSS pixels.
  const stripWidth = $derived(slide && motion
    ? sliding ? slide.pitch + 'px' : `calc(${availableWidth} * ${slide.pitch / (motion.endWidth + gap)})`
    : `calc(${availableWidth} / ${columns})`);
  const mounted = $derived(slide
    ? retainDiscoveryRows(cached, slide.first, slide.end, total, cached.end - cached.first)
    : { first: cachedRows.first * columns, end: Math.min(total, cachedRows.end * columns) });
  const startIndex = $derived(mounted.first);
  const endIndex = $derived(mounted.end);
  const assignCells = createDiscoveryCellPool();
  const cells = $derived.by(() => {
    const focused = scrollPane?.ownerDocument.activeElement?.closest<HTMLElement>('[data-discovery-song]');
    return assignCells(startIndex, endIndex,
      index => visible[index]?.key, focused?.dataset.discoverySong);
  });
  const windowTop = $derived(firstRow * rowHeight);
  const windowHeight = $derived(Math.max(0, (endRow - firstRow) * rowHeight - gap));
  let warmRows = $state(Infinity);
  const paintFirst = $derived(firstRow - Math.max(warmRows, buffer.before));
  const paintEnd = $derived(endRow + Math.max(warmRows, buffer.after));
  // Re-enable the offscreen cache gradually. A final layout of every cached
  // title and control at once can stall the last frame of the animation.
  $effect.pre(() => {
    if (reflowing) {
      warmRows = 0;
      scrollStepRows = 0;
      return;
    }
    if (untrack(() => warmRows) === Infinity) return;
    if (typeof requestIdleCallback !== 'function') {
      warmRows = Infinity;
      return;
    }
    const count = spareRows;
    let idle = requestIdleCallback(prepare);
    function prepare(deadline: IdleDeadline) {
      if (deadline.timeRemaining() >= 4) warmRows++;
      if (warmRows < count) idle = requestIdleCallback(prepare);
      else warmRows = Infinity;
    }
    return () => cancelIdleCallback(idle);
  });

  function handleScroll(event: Event) {
    const next = (event.currentTarget as HTMLElement).scrollTop;
    const delta = next - scrollTop;
    if (motion && Math.abs(delta) > rowHeight) finishSlide(motion);
    if (delta) scrollStepRows = Math.sign(delta) * Math.ceil(Math.abs(delta) / rowHeight);
    scrollTop = next;
  }

  $effect.pre(() => {
    // A drag can expose new rows before it stops, especially when the
    // header switches height. Only defer preparation of offscreen rows.
    if (wrapping) return;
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
    if (resizing || loading || first >= loadedRows || first === end || typeof requestIdleCallback !== 'function') return;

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
    if (!recent && !loading && !retrying && nextFeeds.length && gridWidth && viewportHeight &&
        scrollTop + viewportHeight + prefetchRows * rowHeight >= gridTop + loadedHeight) {
      untrack(() => void loadPages(nextFeeds));
    }
  });

  function sizeGrid(node: HTMLDivElement) {
    let lastColumns = 0;
    let lastViewport = 0;
    $effect(() => {
      const height = gridHeight;
      const canAnimate = paging && !recent && effectiveSort === defaultDiscoverySort &&
        !reflowing && columns === lastColumns && viewportHeight === lastViewport;
      node.toggleAttribute('data-paging', canAnimate);
      node.style.height = height + 'px';
      lastColumns = columns;
      lastViewport = viewportHeight;
    });
  }

  function anchorShift({ span, origin }: DiscoveryLayout, next: number) {
    const top = scrollTop + toolbarHeight - gridTop;
    if (top < 0) return 0;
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
    const target = columns;
    const anchoredTop = scrollTop + shift * rowHeight;
    scrollTop = anchoredTop;
    void tick().then(() => {
      if (disposed || !scrollPane || columns !== target) return;
      scrollPane.scrollTop = anchoredTop;
      scrollTop = scrollPane.scrollTop;
    });
  }

  function finishSlide(current: GridMotion) {
    if (motion !== current) return;
    motion = null;
    for (const animation of current.animations) animation.cancel();
  }

  function animateCard(node: HTMLElement, getCard: () => { index: number; key?: string; path?: Keyframe[] }) {
    $effect(() => {
      if (!motion || !slide) return;
      const { index, key, path } = getCard();
      if (!path) return;

      // The first children of the strip are the live cells in song order.
      // Copy only the painted article, without its controls or observers.
      if (node.inert && key) {
        const cell = node.parentElement?.children[index - startIndex];
        const card = cell?.getAttribute('data-discovery-song') === key && cell.querySelector('article');
        if (card) node.firstElementChild?.replaceChildren(card.cloneNode(true));
      }

      const { timing, transition } = motion;
      const animations: Animation[] = [];
      function play(element: Element, frames: Keyframe[]) {
        const animation = element.animate(frames, timing);
        // Rows added mid-wrap must join the existing timeline.
        if (transition.startTime !== null) animation.startTime = transition.startTime;
        animations.push(animation);
      }
      play(node, path);
      const face = node.querySelector('.face');
      if (face) {
        play(face, slide.face);
        const outline = node.querySelector('.selected .outline');
        if (outline) play(outline, slide.outline);
      } else if (node.firstElementChild) {
        play(node.firstElementChild, slide.outline);
      }
      return () => {
        for (const animation of animations) animation.cancel();
      };
    });
  }

  function startReflow(panel?: HTMLElement) {
    const endPanel = panel?.offsetWidth ?? panelWidth;
    if (panel && endPanel === panelWidth) return;

    let startPanel = panelWidth;
    let startWidth = gridWidth;
    let layout = { span: previousColumns, origin: 0 };
    if (motion) {
      const progress = motion.transition.effect!.getComputedTiming().progress ?? 0;
      layout = discoveryLayoutAt(motion, progress, gap);
      if (panel && motion.fromPanel !== undefined) {
        startPanel += (motion.fromPanel - startPanel) * (1 - progress);
        startWidth = motion.startWidth + (motion.endWidth - motion.startWidth) * progress;
      }
      finishSlide(motion);
    }

    panelWidth = endPanel;
    previousColumns = columns;
    if (!layout.span || !gridWidth) return;
    const shift = anchorShift(layout, columns);
    followAnchor(shift);
    if (!scrollPane || animationStore.isOff || matchMedia('(prefers-reduced-motion: reduce)').matches) return;

    // Slide the right edge and scrollbar together. Counter-translate the
    // left-aligned controls and card strip so their origin stays fixed.
    const timing = {
      duration: animationStore.durationMs * (panel ? 1.25 : 1),
      easing: panel ? 'cubic-bezier(0.1, 0.9, 0.2, 1)' : 'cubic-bezier(0.215, 0.61, 0.355, 1)',
      fill: 'both' as const,
    };
    const animations: Animation[] = [];
    const endWidth = gridWidth;
    if (panel) {
      if (Math.abs(startPanel - endPanel) < 1 || !startWidth) return;
      const move = (node: Element, direction: number, pseudoElement?: string) => animations.push(node.animate(
        [startPanel, endPanel].map(x => ({ transform: `translateX(${x * direction}px)` })),
        { ...timing, pseudoElement },
      ));
      move(panel, -1);
      move(host.querySelector('.discovery')!, -1);
      if (scrollTop < headerHeight + rowHeight) move(host.querySelector('header')!, 1);
      for (const el of host.querySelectorAll('.tabs, .active-filter-wrap')) move(el, 1);

      // Both gutters change at the narrow layout breakpoint. Interpolate
      // their actual widths along with the panel, including on reversal.
      const strip = host.querySelector('.row-window');
      if (strip) {
        const translate = (panel: number, width: number) => panel + (hostWidth - panel - width) / 2 - gutter(hostWidth);
        animations.push(strip.animate(
          [translate(startPanel, startWidth), translate(endPanel, endWidth)].map(x => ({ transform: `translateX(${x}px)` })),
          timing,
        ));
      }
      const grid = host.querySelector('.grid');
      if (grid) move(grid, 1, '::before');
    } else {
      // A resize has no panel animation to use as the common clock.
      animations.push(host.animate([], timing));
    }
    const transition = animations[0];
    const current = {
      fromPanel: panel ? startPanel : undefined, hostWidth, startWidth, endWidth,
      endColumns: columns, transition, animations, timing,
      start: rebaseDiscoveryLayout(layout, shift),
    };
    motion = current;
    void transition.finished.then(() => finishSlide(current), () => finishSlide(current));
  }

  const panelState = $derived(!selectedKey ? 'hidden' : uiStore.discoverySidebarCollapsed ? 'collapsed' : 'open');
  $effect(() => {
    panelState;
    untrack(() => startReflow(host.querySelector<HTMLElement>('.right-sidebar')!));
  });

  $effect.pre(() => {
    const next = columns, width = hostWidth;
    if (!gridWidth) return;
    untrack(() => {
      if (next !== previousColumns || (motion?.fromPanel !== undefined && width !== motion.hostWidth)) startReflow();
    });
  });

  function currentItem(group: DiscoveryGroup) {
    if (group.variants.length === 1) return group.variants[0];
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
      ((activeFilter?.value ?? query.trim()) !== submitted || submittedField !== activeFilter?.field)) void list();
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
  const retryInterval = 15_000;
  let retryDelay = retryInterval;
  $effect(() => {
    if (loading || retrying || !unavailable) return;
    const timer = setTimeout(() => {
      retryDelay = Math.min(120_000, retryDelay * 2);
      if (directoryError) void initialize();
      else void loadPages(retryFeeds, 'retry');
    }, retryDelay);
    return () => clearTimeout(timer);
  });

  function list() {
    retryDelay = retryInterval;
    scrollToResults();
    clearSelection();
    sourceChoices = {};
    submitted = activeFilter?.value ?? query.trim();
    submittedField = activeFilter?.field;
    feeds = createDiscoveryFeeds(sources, submitted);
    return loadPages(feeds, 'first');
  }
  async function loadPages(targets: DiscoveryFeed[], mode: 'first' | 'more' | 'retry' = 'more') {
    const request = ++revision;
    retrying = mode === 'retry';
    loading = !retrying;
    paging = mode === 'more';
    await Promise.all(targets.map(async feed => {
      const stale = retrying && !feed.error ? staleDiscoveryCursor(feed) : undefined;
      const cursor = stale === undefined ? feed.cursor : stale;
      try {
        const page = await api.onlineMidi.page(feed.source.id, submitted, cursor, submittedField);
        if (disposed || request !== revision) return;
        // A second source or a sorted page can insert songs above the viewport.
        const top = scrollPane?.scrollTop ?? 0;
        const row = Math.floor((top + toolbarHeight - gridTop) / rowHeight);
        const anchor = !recent && row > 0 ? visible[row * columns] : undefined;
        feed.error = '';
        appendDiscoveryPage(feed, page, cursor);
        if (anchor) void tick().then(() => {
          if (disposed || request !== revision || recent || !scrollPane || scrollPane.scrollTop !== top) return;
          const index = visible.findIndex(item => item.key === anchor.key);
          const delta = (Math.floor(index / columns) - row) * rowHeight;
          if (index >= 0 && delta) scrollTop = scrollPane.scrollTop = top + delta;
        });
      } catch (e) {
        if (!disposed && request === revision && stale === undefined) feed.error = String(e);
      }
      if (!disposed && request === revision &&
          (!checkedVerification.has(feed.source.id) || pendingVerification.has(feed.source.id) || feed.error || feed.stale)) {
        checkVerification(feed.source);
      }
    }));
    if (!disposed && request === revision) {
      loading = retrying = false;
      if (!retryFeeds.length) retryDelay = retryInterval;
    }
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
  const checkedVerification = new Set<string>();
  function checkVerification(source: DiscoverySource) {
    if (!source.cloudflare || !source.endpoints.health) return;
    checkedVerification.add(source.id);
    void readHealth(source.id).catch(() => checkedVerification.delete(source.id));
  }

  async function initialize() {
    loading = true;
    directoryError = '';
    try {
      const [directory, downloads] = await Promise.all([api.onlineMidi.sources(), api.onlineMidi.downloads()]);
      if (disposed) return;
      imported = Object.fromEntries(downloads.map(([source, item, path]) => [discoveryKey(source, item), path]));
      sources = directory;
      // Browse sources get checked after their first page, even if it came from cache.
      for (const source of sources) if (!source.endpoints.browse) checkVerification(source);
      history = Object.fromEntries(sources.map(source => [source.id, source.auth ? [] : readRecent(source.id)]));
      for (const [sourceId, entries] of Object.entries(history)) {
        for (const item of entries) {
          if (item.trackCount != null) rememberTrackCount(sourceId, item.id, item.trackCount);
        }
      }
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
  function rememberTrackCount(sourceId: string, itemId: string, count: number) {
    trackCounts[discoveryKey(sourceId, itemId)] = count;
  }
  function rememberPreview(id: string, item: OnlineMidiItem) {
    rememberHash(id, item.id, item.fileHash);
    if (!disposed && item.trackCount != null) rememberTrackCount(id, item.id, item.trackCount);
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
      if (motion) finishSlide(motion);
      clearSelection(true);
      clearTimeout(searchTimer);
      revision++;
    };
  });
</script>

<div class={['discovery-layout', { sliding }]} bind:this={host} bind:clientWidth={hostWidth}>
<section class={['discovery', { 'has-sidebar': !!selectedKey }]} bind:clientHeight={viewportHeight}
  style:margin-right={sliding ? null : panelWidth + 'px'}>
  <CustomScrollViewer overlayScrollbar bind:scrollContainer={scrollPane} contentClass="discovery-viewport"
    ariaLabel={t('nav.discover')} onscroll={handleScroll}
    contentStyle="display: block; position: relative; scroll-padding-top: 64px;" fadeTop={false} fadeBottom={false}>
  <header bind:offsetHeight={headerHeight}>
    <div class="hero-icon" aria-hidden="true"><FluentIcon name="GlobeSearch" size={49} /></div>
    <div>
      <h1>{t('nav.discover')}</h1>
      <p class="source-count">
        {#if sources.length || !directoryError}
          <SkeletonText loading={sourcesLoading} width="10ch">
            {t(sources.length === 1 ? 'discover.activeSource' : 'discover.activeSources', { count: sources.length })}
          </SkeletonText>
          {#if !sourcesLoading && attentionCount > 0}
            <span class="source-attention">
              <span aria-hidden="true">•</span>
              <InlineLink title={t('settings.midiSources')} onclick={() => uiStore.openMidiSourceSettings()}>
                {t(attentionCount === 1 ? 'discover.sourceNeedsAttention' : 'discover.sourcesNeedAttention', { count: attentionCount })}
              </InlineLink>
            </span>
          {/if}
        {/if}
      </p>
    </div>
  </header>
  <div class={['content', { 'empty-content': !total && (recent || !loading) }]} style:--gutter={gutter(sliding ? hostWidth : contentWidth) + 'px'}>
    <div class={['toolbar', { 'fade-top': total > 0 && scrollTop + toolbarHeight > gridTop }]} bind:this={toolbar} bind:offsetHeight={toolbarHeight}>
      <div class="tabs" role="group" aria-label={t('nav.discover')}>
        <button class={{ selected: !recent }} aria-pressed={!recent} onclick={() => switchTab(false)}
          >{t('discover.browse')}</button
        >
        <button class={{ selected: recent }} aria-pressed={recent} onclick={() => switchTab(true)}
          >{t('discover.recent')}</button
        >
      </div>
      {#if !recent && canSearch}
        <form class="search-slot" role="search" onsubmit={(e) => { e.preventDefault(); submitSearch(); }}>
          <SearchBox bind:value={() => query, updateQuery}
            width="min(240px, max(32px, 100cqi))"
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
    <div class="results">
      {#if total && gridWidth}
        <div class={['spacer', { 'fade-bottom': scrollTop + viewportHeight < gridTop + gridHeight }]}
          {@attach sizeGrid} aria-busy={!recent && loading}>
          {#if !reflowing && rows > viewportRows + overscanRows}
            <DiscoveryGridPlaceholder count={total} {columns} width={gridWidth} {cardHeight} {gap} />
          {/if}
          <div class={['grid', { wrapping, resizing }]} style:top={wrapping ? windowTop + 'px' : null} style:--gap={gap + 'px'}
            style:height={wrapping ? windowHeight + 'px' : null}
            style:--discovery-card-height={cardHeight + 'px'}>
            <div class="row-window" style:top={wrapping ? -windowTop + 'px' : null}
              style:width={stripWidth}>
              {#each cells as { index, slot } (slot)}
                {const group = $derived(visible[index])}
                {const item = $derived(group && currentItem(group))}
                {const row = $derived(Math.floor(index / columns))}
                {const inView = $derived(slide ? slide.live.has(index) : row >= firstVisibleRow && row < endVisibleRow)}
                {const parked = $derived(slide ? !inView : row < paintFirst || row >= paintEnd)}
                <div class={['cell', { parked, 'in-view': inView }]} data-discovery-song={group?.key}
                  {@attach node => animateCard(node, () => ({ index, key: group?.key, path: slide?.live.get(index) }))}
                  style:transform={parked || slide ? null : cardTransform(row, index % columns)}>
                  <DiscoveryReveal pending={!item} {index}>
                    {#if item}
                      {const variants = $derived(group.variants)}
                      {const next = $derived(variants[(variants.indexOf(item) + 1) % variants.length])}
                      <DiscoveryCard {item} source={item.source} selected={selectedKey === item.key && !uiStore.discoverySidebarCollapsed}
                        trackCount={trackCounts[item.key]}
                        {variants} nextSource={next.source} onswitch={() => switchSource(group, next)}
                        active={discoveryPreviewStore.isPlaying && discoveryPreviewStore.sourceId === item.source.id && discoveryPreviewStore.item?.id === item.id}
                        visibleArtwork={inView}
                        importing={variants.some(v => busy.includes(v.key))}
                        added={!!group.fileHash && savedHashes.has(group.fileHash) || variants.some(v => savedPaths.has(imported[v.key]))}
                        onselect={() => selectItem(item)} onpreview={() => preview(item)} onimport={() => add(item)} />
                    {/if}
                  </DiscoveryReveal>
                </div>
              {/each}
              {#each slide?.copies ?? [] as { index, frames }}
                {const item = $derived(visible[index])}
                <div class="cell" inert aria-hidden="true" {@attach node => animateCard(node, () => ({ index, key: item?.key, path: frames }))}>
                  {#if item}
                    <div></div>
                  {:else}
                    <DiscoveryCardSkeleton {index} height={cardHeight} shimmer={false} />
                  {/if}
                </div>
              {/each}
            </div>
          </div>
        </div>
      {:else if !total && (recent || !loading)}
        <div class="empty" style:min-height={Math.max(0, viewportHeight - gridTop) + 'px'}>
          <ViewEmptyState icon={sources.length && recent ? 'Headphones' : 'GlobeSearch'}
            title={t(unavailable ? 'discover.loadError' : !sources.length ? 'discover.noSourcesTitle' : recent ? 'discover.noRecentTitle' : 'discover.noResults')}
            description={t(unavailable ? 'discover.retrying' : !sources.length ? 'discover.noSources' : recent ? 'discover.noRecent' : submitted ? 'discover.searchHint' : 'discover.emptyCatalogHint')} />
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
        downloaded={!!imported[detailTarget.key]}
        onfilter={canSearch ? applyUserFilter : undefined}
        onloaded={mergeItemDetails}
        ontrackcount={rememberTrackCount}
      />
    {/key}
  {/if}
</RightSidebar>
</div>

<style>
  .discovery-layout { display: flex; height: 100%; min-height: 0; position: relative; overflow: clip; }
  .discovery-layout :global(.right-sidebar) { position: absolute; top: 0; right: 0; z-index: 3; transition: none; }
  .sliding { border-radius: var(--radius-md) 0 0 var(--radius-md); }
  .sliding :global(.right-sidebar) { left: 100%; right: auto; overflow: visible; }
  .sliding :global(.sidebar-container) { min-width: 280px; }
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
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    column-gap: 0.25em;
    min-height: 1lh;
    margin: 9px 0 0;
    font-size: 12px;
    line-height: 1;
    color: var(--text-secondary);
  }
  .content {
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
  .source-attention {
    white-space: nowrap;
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
    .spacer:global([data-paging]) { transition: height var(--transition-normal); }
  }
  .grid { position: absolute; inset-inline: 0; top: 0; z-index: 0; }
  .grid.wrapping::before, .grid.wrapping::after {
    content: ''; position: absolute; inset-block: 0; width: var(--gutter); z-index: 1; pointer-events: none;
  }
  .grid.wrapping::before { left: 0; background: linear-gradient(to right, var(--bg-primary), transparent); }
  .grid.wrapping::after { right: 0; background: linear-gradient(to left, var(--bg-primary), transparent); }
  /* One column plus its gap is the coordinate system for every card in the window. */
  .row-window { position: relative; margin-inline-start: var(--gutter); transform-origin: top left; }
  .cell {
    position: absolute; width: 100%; padding-right: var(--gap); box-sizing: border-box;
    height: var(--discovery-card-height); contain: strict; overflow-clip-margin: 4px; transform-origin: top left;
  }
  /* Keep the visible layers ready without promoting the entire scroll cache. */
  @media (prefers-reduced-motion: no-preference) {
    :global(html:not(.no-animations)) .cell.in-view,
    :global(html:not(.no-animations)) .cell.in-view :global(.face), .wrapping .cell[inert],
    .row-window, .discovery, .tabs, .discovery-layout :global(.right-sidebar) { will-change: transform; }
  }
  .wrapping .cell { pointer-events: none; }
  .wrapping .cell > :global(*) { transform-origin: right center; }
  .cell.parked { content-visibility: hidden; transform: translateY(-100%); }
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
  .content.empty-content { padding-bottom: 0; }
  .empty { display: flex; }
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
      padding: 0 var(--gutter) 20px;
    }

  }
</style>
