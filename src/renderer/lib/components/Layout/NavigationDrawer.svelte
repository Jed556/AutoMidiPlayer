<script lang="ts">
  import type { MidiFile } from '$shared/types/midi';
  import { searchOverflow } from '../../actions/searchOverflow';
  import { portal } from '../../actions/portal';
  import { converterStore } from '../../state/converterStore.svelte';
  import { playbackStore } from '../../state/playbackStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import { createFrameResizeObserver } from '../../utils/frameResizeObserver';
  import { formatPlaylistTooltip } from '../../utils/playlistTooltip';
  import { ALL_SONGS_PLAYLIST_ID, libraryStore, type PlaylistInfo } from '../../state/libraryStore.svelte';
  import { sortLibrarySongs } from '../../utils/libraryOrdering';
  import { createSearch } from '../../utils/search';
  import { confirmAndDeletePlaylist } from '../../utils/playlistActions';
  import { computeContextMenuPosition } from '../../utils/contextMenu';
  import { popupScaleIn, popupScaleOut } from '../../utils/transitions';
  import { t } from '../../i18n';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import CustomScrollViewer from '../Common/CustomScrollViewer.svelte';
  import GameSelectorButton from './GameSelectorButton.svelte';

  interface Props {
    isResizing?: boolean;
  }

  let { isResizing = false }: Props = $props();

  let searchQuery = $state('');
  const id = $props.id();
  const queueCount = $derived(playbackStore.queue.length);
  const badgeWidth = $derived(Math.max(16, 8 + String(queueCount).length * 7));

  // Primary page navigation
  const converting = $derived(uiStore.activeTab !== 'converter' && converterStore.operation?.draftId
    ? Math.floor(converterStore.operation.fraction * 100) + '%' : null);

  let navItems = $derived([
    { id: 'tracks', icon: 'Layer', labelKey: 'nav.tracks' },
    { id: 'studio', icon: 'CalendarMonth', labelKey: 'nav.studio' },
    { id: 'converter', icon: 'ArrowSync', labelKey: 'nav.converter' },
    { id: 'sheet', icon: 'ReadingList', labelKey: 'nav.sheet' },
    { id: 'instrument', icon: 'Guitar', labelKey: 'nav.instrument' },
    { id: 'queue', icon: 'TextBulletListSquare', labelKey: 'nav.queue', badge: true },
    { id: 'discover', icon: 'GlobeSearch', labelKey: 'nav.discover' },
  ]);

  let pageList = $state<HTMLDivElement>();

  // A drop can open Transcription while its button is outside the scrolled list.
  // Only reveal the current page on navigation or resize, never on user scroll.
  $effect(() => {
    const list = pageList;
    if (!list || !uiStore.activeTab) return;
    const observer = createFrameResizeObserver(() => {
      list.querySelector('[aria-current="page"]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    });
    observer.observe(list);
    return () => observer.disconnect();
  });

  function selectTab(id: string) {
    uiStore.activeTab = id;
  }

  function selectPlaylist(playlist: PlaylistInfo) {
    libraryStore.selectedPlaylistId = playlist.id;
    uiStore.activeTab = 'songs';
  }

  function getPlaylistSongs(playlist: PlaylistInfo): MidiFile[] {
    return playlist.id === ALL_SONGS_PLAYLIST_ID || playlist.id === 'all-songs'
      ? libraryStore.songs
      : libraryStore.songsByPlaylist[playlist.id] ?? [];
  }

  function getPlaylistOrderedSongs(playlist: PlaylistInfo): MidiFile[] {
    const isAllSongs = playlist.id === ALL_SONGS_PLAYLIST_ID || playlist.id === 'all-songs';
    return sortLibrarySongs(
      getPlaylistSongs(playlist),
      uiStore.songsSortMode,
      uiStore.songsSortDirection,
      isAllSongs
    );
  }

  function startPlaylistPlayback(playlist: PlaylistInfo) {
    libraryStore.selectedPlaylistId = playlist.id;
    uiStore.activeTab = 'songs';
    const songs = getPlaylistOrderedSongs(playlist);
    if (songs.length > 0) {
      void playbackStore.playPlaylist(songs, playlist.id);
    }
  }

  function playPlaylist(e: MouseEvent, playlist: PlaylistInfo) {
    e.stopPropagation();
    startPlaylistPlayback(playlist);
  }

  let playlistMenuState = $state<{ key: number; playlistId: string; pos: { x: number; y: number } } | null>(null);
  let playlistMenuKey = $state(0);

  let activePlaylistMenu = $derived.by(() => {
    if (!playlistMenuState) return null;
    const playlist = libraryStore.playlists.find((pl) => pl.id === playlistMenuState!.playlistId);
    if (!playlist) return null;
    return { key: playlistMenuState.key, playlist, pos: playlistMenuState.pos };
  });

  function handlePlaylistContextMenu(e: MouseEvent, playlist: PlaylistInfo) {
    e.preventDefault();
    e.stopPropagation();
    playlistMenuKey += 1;
    playlistMenuState = { key: playlistMenuKey, playlistId: playlist.id, pos: { x: e.clientX, y: e.clientY } };
  }

  function closePlaylistMenu() {
    playlistMenuState = null;
  }

  function applyPlaylistMenuLayout(node: HTMLElement, anchor: { x: number; y: number }) {
    const width = node.offsetWidth || 180;
    const height = node.offsetHeight || 120;
    const layout = computeContextMenuPosition(
      anchor,
      { width, height },
      { width: window.innerWidth, height: window.innerHeight }
    );
    node.style.left = `${layout.left}px`;
    node.style.top = `${layout.top}px`;
    node.style.transformOrigin = `${layout.originX}px ${layout.originY}px`;
  }

  function positionPlaylistMenu(node: HTMLElement, anchor: { x: number; y: number }) {
    const mounted = portal(node, document.body);
    applyPlaylistMenuLayout(node, anchor);
    return {
      update(nextAnchor: { x: number; y: number }) {
        applyPlaylistMenuLayout(node, nextAnchor);
      },
      destroy() {
        mounted.destroy();
      }
    };
  }

  function getInitialPlaylistMenuStyle(anchor: { x: number; y: number }): string {
    const viewport = typeof window !== 'undefined'
      ? { width: window.innerWidth, height: window.innerHeight }
      : { width: 1280, height: 720 };
    const layout = computeContextMenuPosition(anchor, { width: 180, height: 120 }, viewport);
    return `position: fixed; left: ${layout.left}px; top: ${layout.top}px; transform-origin: ${layout.originX}px ${layout.originY}px;`;
  }

  function prefersReducedMotion(): boolean {
    return typeof window !== 'undefined'
      && typeof window.matchMedia === 'function'
      && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  }

  function playlistMenuIn(node: Element) {
    return prefersReducedMotion() ? { duration: 0 } : popupScaleIn(node);
  }

  function playlistMenuOut(node: Element) {
    return activePlaylistMenu !== null || prefersReducedMotion() ? { duration: 0 } : popupScaleOut(node);
  }

  let isSettingsActive = $derived((uiStore.activeTab || '').toLowerCase() === 'settings');

  const search = $derived(createSearch(searchQuery));
  let filteredPlaylists = $derived(
    libraryStore.playlists.filter(pl => search.matches(pl.title) || search.matches(pl.subtitle))
  );

</script>

{#snippet queueBadge(iconSize = 0)}
  <svg class="queue-badge" class:compact={iconSize > 0} width={badgeWidth} height="16" aria-hidden="true">
    <defs>
      <mask id="{id}-count">
        <rect width={badgeWidth} height="16" fill="white" />
        <text x={badgeWidth / 2} y="12" text-anchor="middle" fill="black">{queueCount}</text>
      </mask>
      {#if iconSize}
        <!-- Clear the icon underneath the pill so the digits always reveal the drawer. -->
        <mask id="{id}-icon" maskUnits="userSpaceOnUse" x="0" y="0" width={iconSize} height={iconSize}>
          <rect width={iconSize} height={iconSize} fill="white" />
          <rect x={iconSize + 9 - badgeWidth} y="-7" width={badgeWidth + 2} height="18" rx="9" fill="black" />
        </mask>
      {/if}
    </defs>
    <rect width={badgeWidth} height="16" rx="8" fill="var(--accent)" mask="url(#{id}-count)" />
  </svg>
{/snippet}

{#snippet newPlaylistButton()}
  <button
    type="button"
    class="new-playlist-button"
    class:selected={uiStore.activeDialog === 'playlist' && uiStore.dialogData?.mode === 'create'}
    aria-label={t('playlists.newPlaylist')}
    title={t('playlists.newPlaylist')}
    data-tooltip-position="right"
    data-tooltip-follow="false"
    onclick={() => uiStore.openDialog('playlist', { mode: 'create' })}
  >
    <span class="new-playlist-icon"><FluentIcon name="Add" size={uiStore.libraryMode === 'compressed' ? 24 : 18} /></span>
  </button>
{/snippet}

<svelte:window
  onclick={closePlaylistMenu}
  onkeydown={(e) => { if (e.key === 'Escape' && playlistMenuState) closePlaylistMenu(); }}
/>

<aside
  class="nav-drawer"
  class:compressed={uiStore.libraryMode === 'compressed'}
  class:expanded={uiStore.libraryMode !== 'compressed'}
  class:two-column={uiStore.libraryMode === 'two-column'}
  class:three-column={uiStore.libraryMode === 'three-column'}
  class:is-resizing={isResizing}
  style="width: {uiStore.libraryWidth}px;"
  style:--page-count={navItems.length}
  style:--page-rows={Math.ceil(navItems.length / 2)}
  oncontextmenu={(e) => e.preventDefault()}
>
  {#if uiStore.libraryMode === 'compressed'}
    <!-- COMPRESSED MODE (Original 80px Width, Clean Vertical Layout) -->
    <div class="nav-top">
      <CustomScrollViewer
        bind:scrollContainer={pageList}
        persistenceKey="navigation:compressed"
        showScrollbar={false}
        fadeHeight={16}
        contentStyle="align-items: center; padding: 4px 0 0;"
      >
        {#each navItems as item (item.id)}
          {@const isActive = (uiStore.activeTab || '').toLowerCase() === item.id}
          {@const progress = item.id === 'converter' ? converting : null}
          {@const label = t(item.labelKey)}
          {@const hasCount = item.badge && queueCount > 0}
          {@const iconSize = isActive ? 28 : 24}
          <button
            class="nav-item"
            class:active={isActive}
            class:converting={!!progress}
            style:--job-progress={progress}
            aria-current={isActive ? 'page' : undefined}
            onclick={() => selectTab(item.id)}
            aria-label={hasCount ? `${label} (${queueCount})` : progress ? `${label} · ${progress}` : label}
          >
            <div class="item-inner">
              <div class="icon-wrap" class:active={isActive}>
                <span class="icon-art" style:mask={hasCount ? `url(#${id}-icon)` : undefined}>
                  <FluentIcon name={item.icon} size={iconSize} filled={isActive} />
                </span>
                {#if hasCount}{@render queueBadge(iconSize)}{/if}
              </div>

              <div class="content-grid" class:collapsed={isActive}>
                <span class="nav-label" class:long={label.length > 10}>
                  {label}
                  {#if progress}<span class="job-percent">{progress}</span>{/if}
                </span>
              </div>
            </div>
          </button>
        {/each}
      </CustomScrollViewer>
    </div>

    <!-- Middle: Scrollable Playlists List (Spotify-style Collapsed Sidebar) -->
    <div class="compressed-playlists-wrapper">
      <CustomScrollViewer
        persistenceKey="playlists:compressed"
        contentClass="compressed-playlists-scroll"
        contentStyle="align-items: center; padding: 0 0 16px;"
        showScrollbar={false}
        fadeHeight={16}
        onscroll={closePlaylistMenu}
      >
        {#each libraryStore.playlists as playlist (playlist.id)}
          {@const isSelected = libraryStore.selectedPlaylistId === playlist.id && uiStore.activeTab === 'songs'}
          <button
            type="button"
            class="compressed-playlist-item"
            class:selected={isSelected}
            data-playlist-id={playlist.id}
            onclick={() => selectPlaylist(playlist)}
            ondblclick={(e) => playPlaylist(e, playlist)}
            oncontextmenu={(e) => handlePlaylistContextMenu(e, playlist)}
            title={formatPlaylistTooltip(playlist.title, getPlaylistSongs(playlist), t)}
            aria-label={playlist.title}
            data-tooltip-position="right"
            data-tooltip-follow="false"
          >
            <div class="compressed-thumb" style="background: {playlist.gradient};">
              <FluentIcon class="playlist-cover-icon" name={playlist.icon} filled={isSelected} />
            </div>
          </button>
        {/each}
        {@render newPlaylistButton()}
      </CustomScrollViewer>
    </div>

    <!-- Bottom Navigation Items (Pinned at the bottom, Fixed) -->
    <div class="nav-bottom">
      <GameSelectorButton variant="collapsed" />

      <button
        class="nav-item"
        class:active={isSettingsActive}
        onclick={() => selectTab('settings')}
        aria-label={t('nav.settings')}
      >
        <div class="item-inner">
          <div class="icon-wrap" class:active={isSettingsActive}>
            <FluentIcon
              name="Settings"
              size={isSettingsActive ? 28 : 24}
              filled={isSettingsActive}
            />
          </div>
          <div class="content-grid" class:collapsed={isSettingsActive}>
            <span class="nav-label">{t('nav.settings')}</span>
          </div>
        </div>
      </button>
    </div>
  {:else}
    <!-- EXPANDED MODE (2-COLUMN & 3-COLUMN MODES) -->
    <div class="expanded-header">
      <div class="header-title-wrap">
        <FluentIcon name="ReadingList" size={20} class="library-header-icon" />
        <span class="header-title-text">Your Library</span>
      </div>

      <div class="header-controls">
        <!-- Collapse Arrow Button (NO 2-col/3-col chips as requested) -->
        <button
          class="collapse-icon-btn theme-ghost-button"
          onclick={() => uiStore.setLibraryMode('compressed')}
          title="Collapse to compact sidebar"
          aria-label="Collapse"
          data-tooltip-position="bottom"
        >
          <FluentIcon name="ChevronLeft" size={16} />
        </button>
      </div>
    </div>

    <!-- Page Navigation Section:
         - 2-Column Mode: 1 long row with icon on left and name on right
         - 3-Column Mode: 2 items per row side-by-side
    -->
    <div class="nav-pages-wrapper">
      <CustomScrollViewer bind:scrollContainer={pageList} persistenceKey={`navigation:${uiStore.libraryMode}`} showScrollbar={false} fadeHeight={16}>
        <nav class="nav-pages-section" class:two-column={uiStore.libraryMode === 'two-column'} class:three-column={uiStore.libraryMode === 'three-column'} aria-label="Main Navigation" data-tooltip-disabled="true">
          {#each navItems as item (item.id)}
            {@const isActive = (uiStore.activeTab || '').toLowerCase() === item.id}
            {@const progress = item.id === 'converter' ? converting : null}
            {@const label = t(item.labelKey)}
            <button
              class="nav-page-row"
              class:active={isActive}
              class:converting={!!progress}
              style:--job-progress={progress}
              aria-current={isActive ? 'page' : undefined}
              aria-label={item.badge && queueCount > 0 ? `${label} (${queueCount})` : undefined}
              onclick={() => selectTab(item.id)}
            >
              <div class="page-row-icon" class:active={isActive}>
                <FluentIcon
                  name={item.icon}
                  size={uiStore.libraryMode === 'three-column' ? 18 : 20}
                  filled={isActive}
                />
              </div>
              <span class="page-row-label">
                {label}
                {#if progress}<span class="job-percent">{progress}</span>{/if}
              </span>
              {#if item.badge && queueCount > 0}{@render queueBadge()}{/if}
            </button>
          {/each}
        </nav>
      </CustomScrollViewer>
    </div>

    <!-- Playlists Search Header -->
    <div class="playlists-section-header">
      <div class="playlists-search-bar">
        <FluentIcon name="Search" size={14} class="search-ico" />
        <input
          type="text"
          placeholder="Search playlists..."
          bind:value={searchQuery}
          use:searchOverflow={{ value: searchQuery, placeholder: 'Search playlists...' }}
          class="library-search-input"
        />
        {#if searchQuery}
          <button class="clear-query-btn" onclick={() => searchQuery = ''} aria-label="Clear">
            <FluentIcon name="Dismiss" size={12} />
          </button>
        {/if}
      </div>
      {@render newPlaylistButton()}
    </div>

    <!-- Below all this: Playlists / Grid Section with OG Scroll Edge Fade -->
    <div class="library-scroll-wrapper">
      <CustomScrollViewer
        contentClass="library-grid-scroll"
        persistenceKey={`playlists:${uiStore.libraryMode}`}
        fadeHeight={32}
        onscroll={closePlaylistMenu}
      >
        <div class="cards-grid {uiStore.libraryMode}" data-tooltip-disabled="true">
          {#each filteredPlaylists as playlist (playlist.id)}
            {@const isSelected = libraryStore.selectedPlaylistId === playlist.id && uiStore.activeTab === 'songs'}
            <div
              class="playlist-card"
              class:selected={isSelected}
              data-playlist-id={playlist.id}
              role="button"
              tabindex="0"
              onclick={() => selectPlaylist(playlist)}
              oncontextmenu={(e) => handlePlaylistContextMenu(e, playlist)}
              onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') selectPlaylist(playlist); }}
            >
              <!-- Thumbnail Box -->
              <div class="card-thumb" style="background: {playlist.gradient};">
                <FluentIcon class="playlist-cover-icon" name={playlist.icon} filled={true} />

                <!-- Spotify-Style Hover Play Button -->
                <button
                  type="button"
                  class="hover-play-btn"
                  onclick={(e) => playPlaylist(e, playlist)}
                  title="Play {playlist.title}"
                  data-tooltip-disabled="false"
                >
                  <FluentIcon name="Play" size={uiStore.libraryMode === 'three-column' ? 14 : 16} filled={true} />
                </button>
              </div>

              <!-- Card Metadata -->
              <div class="card-meta">
                <div class="card-title" class:active-text={isSelected}>{playlist.title}</div>
                <div class="card-sub">{playlist.subtitle}</div>
              </div>
            </div>
          {/each}
        </div>
      </CustomScrollViewer>
    </div>

    <!-- Pinned Bottom Controls (Always at the bottom of the drawer) -->
    <div class="expanded-bottom">
      <!-- Active Game Row -->
      <GameSelectorButton variant="expanded" />

      <!-- Settings Row -->
      <button
        class="nav-page-row"
        class:active={isSettingsActive}
        onclick={() => selectTab('settings')}
      >
        <div class="page-row-icon" class:active={isSettingsActive}>
          <FluentIcon
            name="Settings"
            size={uiStore.libraryMode === 'three-column' ? 18 : 20}
            filled={isSettingsActive}
          />
        </div>
        <span class="page-row-label">{t('nav.settings')}</span>
      </button>
    </div>
  {/if}
</aside>

{#each activePlaylistMenu ? [activePlaylistMenu] : [] as menu (menu.key)}
  <div
    class="playlist-context-menu"
    style={getInitialPlaylistMenuStyle(menu.pos)}
    role="menu"
    tabindex="-1"
    use:positionPlaylistMenu={menu.pos}
    in:playlistMenuIn
    out:playlistMenuOut
    onclick={(e) => e.stopPropagation()}
    oncontextmenu={(e) => e.preventDefault()}
    onkeydown={(e) => { if (e.key === 'Escape') closePlaylistMenu(); }}
  >
    <button
      type="button"
      class="playlist-context-item"
      onclick={() => { const pl = menu.playlist; closePlaylistMenu(); startPlaylistPlayback(pl); }}
    >
      <FluentIcon name="Play" size={14} />
      <span>{t('player.play')}</span>
    </button>
    {#if !menu.playlist.isBuiltIn}
      <button
        type="button"
        class="playlist-context-item"
        onclick={() => { const pl = menu.playlist; closePlaylistMenu(); uiStore.openDialog('playlist', { mode: 'edit', playlist: pl }); }}
      >
        <FluentIcon name="Edit" size={14} />
        <span>{t('playlists.editPlaylist')}</span>
      </button>
      <button
        type="button"
        class="playlist-context-item danger"
        onclick={() => { const pl = menu.playlist; closePlaylistMenu(); void confirmAndDeletePlaylist(pl); }}
      >
        <FluentIcon name="Delete" size={14} />
        <span>{t('playlists.deletePlaylist')}</span>
      </button>
    {/if}
  </div>
{/each}

<style>
  .new-playlist-button {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    min-height: 48px;
    margin: 8px 10px;
    width: calc(100% - 20px);
    padding: 10px;
    border: 1px dashed var(--card-bg);
    border-radius: 8px;
    background: transparent;
    color: var(--text-secondary);
    font: inherit;
    cursor: pointer;
    flex-shrink: 0;
    transition: background var(--transition-fast), transform 0.1s ease;
  }

  .compressed .new-playlist-button {
    width: 48px;
    height: 48px;
    min-height: 48px;
    aspect-ratio: 1 / 1;
    margin: 8px 6px;
  }

  .new-playlist-button:hover,
  .new-playlist-button.selected {
    background: var(--bg-hover);
    color: var(--accent-color);
  }

  .new-playlist-icon {
    display: flex;
    transition: transform var(--transition-fast);
  }

  .new-playlist-button:hover .new-playlist-icon {
    transform: scale(1.06);
  }

  .new-playlist-button:active {
    transform: scale(0.96);
  }

  .expanded .new-playlist-button {
    width: 30px;
    height: 30px;
    min-height: 30px;
    margin: 0;
    padding: 4px;
    border: none;
  }

  .new-playlist-button:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }

  .nav-drawer {
    background: var(--surface-color, #121212);
    border-radius: 8px;
    display: flex;
    flex-direction: column;
    user-select: none;
    z-index: 50;
    flex-shrink: 0;
    height: 100%;
    min-height: 0;
    overflow: hidden;
    position: relative;
    transition: width var(--transition-normal, 0.22s cubic-bezier(0, 0, 0.2, 1));
  }

  .nav-drawer.is-resizing {
    transition: none !important;
  }

  /* COMPRESSED MODE (80px width, original comfortable padding) */
  .nav-drawer.compressed {
    justify-content: flex-start;
    padding: 0 10px 8px 10px;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    height: 100%;
    box-sizing: border-box;
  }

  .nav-drawer.compressed::-webkit-scrollbar {
    display: none;
  }

  .converting { position: relative; }
  .converting::after {
    content: '';
    position: absolute;
    left: 10%;
    bottom: 1px;
    height: 2px;
    width: max(3px, calc(var(--job-progress) * 0.8));
    border-radius: 1px;
    background: var(--accent-color);
  }

  .nav-item, .nav-page-row {
    scroll-margin-block: 16px;
  }

  .nav-top {
    display: flex;
    flex-direction: column;
    align-items: center;
    width: 100%;
    min-height: 0;
    flex: 0 1 calc(4px + 66px * var(--page-count));
    overflow: hidden;
  }

  .nav-bottom {
    margin-top: auto;
    display: flex;
    flex-direction: column;
    align-items: center;
    width: 100%;
    flex-shrink: 0;
    padding-top: 4px;
  }

  /* Compressed Mode Playlists Scroll Section (Middle Blue Area) */
  .compressed-playlists-wrapper {
    position: relative;
    /* Keep two 66px playlist slots clear of the padding and lower fade. */
    flex: 1 0 148px;
    min-height: 148px;
    display: flex;
    flex-direction: column;
    width: 100%;
    margin: 0 0 4px;
    overflow: hidden;
  }

  .compressed-playlists-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    scrollbar-width: none;
    -ms-overflow-style: none;
    display: flex;
    flex-direction: column;
    align-items: center;
    width: 100%;
    padding: 4px 0;
  }

  .compressed-playlists-scroll::-webkit-scrollbar {
    display: none;
  }

  .compressed-playlist-item {
    position: relative;
    width: 60px;
    height: 60px;
    min-width: 60px;
    min-height: 60px;
    aspect-ratio: 1 / 1;
    margin: 2px 0 4px 0;
    padding: 6px;
    border-radius: 8px;
    background: transparent;
    border: none;
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: background var(--transition-fast), transform 0.1s ease;
    outline: none;
    box-sizing: border-box;
    flex-shrink: 0;
  }

  .compressed-playlist-item:hover {
    background: var(--bg-hover);
  }

  .compressed-playlist-item:active {
    transform: scale(0.96);
  }

  .compressed-playlist-item.selected {
    background: var(--card-bg, #1F1F1F);
  }

  .compressed-playlist-item.selected:hover {
    background: var(--card-highlight, #3F3F3F);
  }

  .compressed-thumb {
    width: 46px;
    height: 46px;
    min-width: 46px;
    min-height: 46px;
    aspect-ratio: 1 / 1;
    border-radius: 6px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: #ffffff;
    box-shadow: 0 4px 10px rgba(0, 0, 0, 0.25);
    transition: transform var(--transition-fast);
    overflow: hidden;
  }

  .compressed-playlist-item:hover .compressed-thumb {
    transform: scale(1.06);
  }

  .compressed-playlist-item.selected .compressed-thumb {
    box-shadow: 0 4px 12px rgba(0, 0, 0, 0.4);
  }

  /* SquareLeftFluentNavigationViewItemTemplate */
  .nav-item {
    position: relative;
    width: 60px;
    min-width: 60px;
    min-height: 60px;
    height: 60px;
    flex-shrink: 0;
    aspect-ratio: 1 / 1;
    margin: 2px 0 4px 0;
    padding: 4px;
    border-radius: 8px;
    background: transparent;
    border: none;
    color: var(--text-secondary);
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: background var(--transition-fast), color var(--transition-fast);
    outline: none;
  }

  .nav-item:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .nav-item.active {
    background: var(--card-bg, #1F1F1F);
    color: var(--accent);
  }

  .nav-item.active:hover {
    background: var(--card-highlight, #3F3F3F);
    color: var(--accent);
  }

  .item-inner {
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    position: relative;
  }

  .icon-wrap {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    color: inherit;
  }

  .content-grid {
    height: 14px;
    opacity: 1;
    overflow: hidden;
    display: flex;
    align-items: flex-start;
    justify-content: center;
    transition: height var(--transition-normal), opacity var(--transition-normal);
  }

  .content-grid.collapsed {
    height: 0;
    opacity: 0;
    pointer-events: none;
  }

  .nav-label {
    font-size: 11px;
    font-weight: 500;
    line-height: 1.1;
    color: inherit;
    margin-top: -2px;
    white-space: nowrap;
  }

  .nav-label.long {
    font-size: 10px;
    letter-spacing: -0.02em;
  }

  .converting .content-grid {
    height: 24px;
  }

  .job-percent {
    display: block;
    font-variant-numeric: tabular-nums;
  }

  .two-column .job-percent { display: inline; }
  .two-column .job-percent::before { content: '· '; }

  .icon-art { display: flex; }

  .queue-badge {
    flex: none;
    margin-left: auto;
    pointer-events: none;
    font: 700 11px var(--font-family);
    font-variant-numeric: tabular-nums;
  }

  .queue-badge.compact {
    position: absolute;
    top: -6px;
    right: -10px;
  }

  /* EXPANDED MODE (2-COLUMN & 3-COLUMN) */
  .expanded-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 14px 8px 14px;
    flex-shrink: 0;
  }

  .header-title-wrap {
    display: flex;
    align-items: center;
    gap: 10px;
    color: var(--text-primary);
  }

  :global(.library-header-icon) {
    color: var(--text-primary);
    flex-shrink: 0;
  }

  .header-title-text {
    font-size: 14px;
    font-weight: 700;
    letter-spacing: -0.01em;
    white-space: nowrap;
  }

  .header-controls {
    display: flex;
    align-items: center;
  }

  .collapse-icon-btn {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  /* Page Navigation Section */
  .nav-pages-wrapper {
    display: flex;
    flex-direction: column;
    flex: 0 1 calc(17px + 41px * var(--page-count));
    min-height: 150px;
    overflow: hidden;
  }

  .three-column .nav-pages-wrapper {
    flex-basis: calc(14px + 42px * var(--page-rows));
    min-height: 108px;
  }

  .nav-pages-section {
    padding: 4px 10px 16px;
    flex-shrink: 0;
  }

  /* 2-column mode: 1 long row with icon on left and name on right */
  .nav-pages-section.two-column {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  /* 3-column mode: 2 items per row side-by-side */
  .nav-pages-section.three-column {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 6px;
  }

  .nav-page-row {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 38px;
    flex-shrink: 0;
    padding: 0 12px;
    border-radius: 6px;
    background: transparent;
    border: none;
    color: var(--text-secondary);
    cursor: pointer;
    text-align: left;
    width: 100%;
    outline: none;
    transition: background var(--transition-fast), color var(--transition-fast);
    min-width: 0;
    box-sizing: border-box;
  }

  .three-column .nav-page-row {
    height: 36px;
    padding: 0 10px;
    gap: 8px;
  }

  .nav-page-row:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .nav-page-row.active {
    background: var(--card-bg, #1F1F1F);
    color: var(--accent);
    font-weight: 600;
  }

  .nav-page-row.active:hover {
    background: var(--card-highlight, #3F3F3F);
  }

  .page-row-icon {
    display: flex;
    align-items: center;
    justify-content: center;
    color: inherit;
    flex-shrink: 0;
    width: 22px;
  }

  .page-row-label {
    font-size: 13.5px;
    font-weight: 500;
    color: inherit;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    flex: 1;
    min-width: 0;
  }

  .three-column .page-row-label {
    font-size: 12px;
  }

  /* Playlists Section Header & Search */
  .playlists-section-header {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px 8px 10px;
    flex-shrink: 0;
  }

  .playlists-search-bar {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    background: rgba(255, 255, 255, 0.07);
    border: none;
    border-radius: 16px;
    height: 30px;
    padding: 0 10px;
    gap: 6px;
    width: 100%;
    box-sizing: border-box;
    transition: background var(--transition-fast);
  }

  .playlists-search-bar:focus-within {
    background: rgba(255, 255, 255, 0.12);
  }

  :global(.light) .playlists-search-bar {
    background: rgba(0, 0, 0, 0.05);
  }

  :global(.light) .playlists-search-bar:focus-within {
    background: rgba(0, 0, 0, 0.08);
  }

  :global(.search-ico) {
    opacity: 0.6;
    flex-shrink: 0;
  }

  .library-search-input {
    min-width: 0;
    padding: 0;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 12px;
    font-family: inherit;
    width: 100%;
  }

  .library-search-input::placeholder {
    color: var(--text-tertiary);
  }

  .clear-query-btn {
    flex-shrink: 0;
    background: transparent;
    border: none;
    color: var(--text-secondary);
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 2px;
  }

  .clear-query-btn:hover {
    color: var(--text-primary);
  }

  /* Playlists Grid Scroll Area with OG-Style Edge Fade */
  .library-scroll-wrapper {
    position: relative;
    flex: 1 1 72px;
    display: flex;
    flex-direction: column;
    min-height: 0;
    overflow: hidden;
  }

  .library-grid-scroll {
    flex: 1;
    overflow-y: auto;
    overflow-x: hidden;
    padding-top: 2px;
    padding-bottom: 12px;
    scrollbar-width: thin;
    scrollbar-color: var(--control-fill-hover) transparent;
  }

  .library-grid-scroll::-webkit-scrollbar {
    width: 6px;
  }

  .library-grid-scroll::-webkit-scrollbar-thumb {
    background: var(--control-fill-hover);
    border-radius: 3px;
  }

  .cards-grid {
    display: grid;
    padding: 0 10px;
  }

  .cards-grid.two-column {
    grid-template-columns: repeat(2, 1fr);
    gap: 10px;
  }

  .cards-grid.three-column {
    grid-template-columns: repeat(3, 1fr);
    gap: 6px;
  }

  .cards-grid.three-column .playlist-card {
    padding: 6px;
  }

  .cards-grid.three-column .hover-play-btn {
    width: 28px;
    height: 28px;
    bottom: 6px;
    right: 6px;
  }

  .cards-grid.three-column .card-title {
    font-size: 12px;
  }

  .cards-grid.three-column .card-sub {
    font-size: 10.5px;
  }

  /* Playlist Card */
  .playlist-card {
    display: flex;
    flex-direction: column;
    padding: 8px;
    border-radius: 8px;
    background: transparent;
    border: none;
    cursor: pointer;
    text-align: left;
    transition: background var(--transition-fast), transform 0.1s ease;
    user-select: none;
    outline: none;
    min-width: 0;
    box-sizing: border-box;
  }

  .playlist-card:hover {
    background: var(--bg-hover);
  }

  .playlist-card:active {
    transform: scale(0.98);
  }

  .playlist-card.selected {
    background: var(--card-bg, #1F1F1F);
  }

  .playlist-card.selected:hover {
    background: var(--card-highlight, #3F3F3F);
  }

  /* Card Thumbnail */
  .card-thumb {
    width: 100%;
    aspect-ratio: 1 / 1;
    border-radius: 6px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: #ffffff;
    position: relative;
    overflow: hidden;
    flex-shrink: 0;
    box-shadow: 0 4px 10px rgba(0, 0, 0, 0.25);
  }

  /* Floating play button on playlist hover */
  .hover-play-btn {
    position: absolute;
    bottom: 8px;
    right: 8px;
    width: 34px;
    height: 34px;
    border-radius: 50%;
    background: var(--accent);
    color: #000000;
    border: none;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    box-shadow: 0 8px 16px rgba(0, 0, 0, 0.4);
    opacity: 0;
    transform: translateY(6px);
    transition: opacity var(--transition-fast), transform var(--transition-fast), background var(--transition-fast);
    padding: 0;
    z-index: 5;
  }

  .playlist-card:hover .hover-play-btn {
    opacity: 1;
    transform: translateY(0);
  }

  .playlist-card .hover-play-btn:hover {
    transform: translateY(0) scale(1.08);
  }

  /* Card Metadata */
  .card-meta {
    margin-top: 8px;
    min-width: 0;
  }

  .card-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    line-height: 1.25;
  }

  .card-title.active-text {
    color: var(--accent);
  }

  .card-sub {
    font-size: 11px;
    color: var(--text-secondary);
    margin-top: 3px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    line-height: 1.2;
    opacity: 0.8;
  }

  /* PINNED BOTTOM DOCKED CONTROLS IN EXPANDED MODE */
  .expanded-bottom {
    margin-top: auto;
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px 10px 8px 10px;
    flex-shrink: 0;
    background: var(--surface-color, #121212);
  }

  .playlist-context-menu {
    position: fixed;
    z-index: 2147483646;
    will-change: transform, opacity;
    background: var(--bg-dialog, #282828);
    border: 1px solid var(--border-subtle, rgba(255, 255, 255, 0.1));
    border-radius: 6px;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.6);
    padding: 4px;
    min-width: 170px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .playlist-context-item {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border-radius: 4px;
    background: transparent;
    border: none;
    color: var(--text-primary);
    font-family: inherit;
    font-size: 12.5px;
    cursor: pointer;
    text-align: left;
    width: 100%;
    transition: background 0.12s ease;
    user-select: none;
  }

  .playlist-context-item:hover {
    background: var(--bg-hover, rgba(255, 255, 255, 0.1));
  }

  .playlist-context-item.danger {
    color: #ff5252;
  }

  .playlist-context-item.danger:hover {
    background: rgba(255, 82, 82, 0.15);
  }
</style>
