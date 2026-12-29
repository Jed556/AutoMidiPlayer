<script lang="ts">
  import { onMount, onDestroy, untrack } from 'svelte';
  import { playbackStore } from '../state/playbackStore.svelte';
  import { ALL_SONGS_PLAYLIST_ID, ALL_SONGS_THEME, isBuiltInPlaylist, libraryStore } from '../state/libraryStore.svelte';
  import { uiStore } from '../state/uiStore.svelte';
  import { animationStore } from '../state/animationStore.svelte';
  import { notificationCenter } from '../ui/notificationCenter.svelte';
  import { settingsStore } from '../state/settingsStore.svelte';
  import { confirmAndDeletePlaylist, importMidiFilesWithFeedback } from '../utils/playlistActions';
  import { isTauri } from '../backend';
  import { filterMidiFilePaths } from '../utils/midiImport';
  import { createSearch } from '../utils/search';
  import { t } from '../i18n';
  import type { MidiFile } from '$shared/types/midi';
  import { sortLibrarySongs } from '../utils/libraryOrdering';
  import SortMenu from '../components/Common/SortMenu.svelte';
  import FluentIcon from '../components/Icons/FluentIcon.svelte';
  import ExpandableSearchBox from '../components/Common/ExpandableSearchBox.svelte';
  import PlayPauseIcon from '../components/Icons/PlayPauseIcon.svelte';
  import SongListTable from '../components/Common/SongListTable.svelte';
  import CustomScrollViewer from '../components/Common/CustomScrollViewer.svelte';
  import GradientSweep from '../components/Common/GradientSweep.svelte';
  import OverflowText from '../components/Common/OverflowText.svelte';

  let isInitialMount = $state(true);

  onMount(() => {
    // Keep transition duration 0s for initial frames so the view renders immediately with target color
    let frameId2: number;
    const frameId1 = requestAnimationFrame(() => {
      frameId2 = requestAnimationFrame(() => {
        isInitialMount = false;
      });
    });
    return () => {
      cancelAnimationFrame(frameId1);
      if (frameId2) cancelAnimationFrame(frameId2);
    };
  });

  // Calculate transition duration tied directly to user animation settings (e.g. 0.20s -> 0.60s)
  let gradientTransitionDuration = $derived.by(() => {
    if (isInitialMount || animationStore.isOff) return 0;
    return Math.round(animationStore.timing * 3.0 * 100) / 100;
  });

  let searchQuery = $state('');
  let selectedSongId = $state<string | null>(null);
  let selectedSongIds = $state<string[]>([]);

  // Follow a conversion receipt without loading or starting the song.
  $effect(() => {
    const id = uiStore.requestedSongId;
    if (!id || uiStore.activeTab !== 'songs') return;
    const song = libraryStore.songs.find(s => s.id === id);
    if (!song) return;
    uiStore.requestedSongId = undefined;
    libraryStore.selectedPlaylistId = ALL_SONGS_PLAYLIST_ID;
    searchQuery = song.title;
    selectedSongId = song.id;
    selectedSongIds = [song.id];
  });

  // Filter / Sort flyout state
  let sortMenuOpen = $state(false);
  let sortMenuExiting = $state(false);

  let sortOptions = $derived([
    { value: 'custom', label: t('songs.sortCustom') },
    { value: 'title', label: t('songs.sortTitle') },
    { value: 'artist', label: t('songs.sortArtist') },
    { value: 'duration', label: t('songs.sortDuration') },
    { value: 'dateAdded', label: t('songs.sortDateAdded') }
  ] as const);

  let currentPlaylist = $derived(
    libraryStore.playlists.find(p => p.id === libraryStore.selectedPlaylistId) || libraryStore.playlists[0]
  );

  const playlistTitle = $derived(currentPlaylist?.title || t('nav.songs'));
  let isCustomPlaylist = $derived(Boolean(currentPlaylist && !isBuiltInPlaylist(currentPlaylist.id)));

  const activeBannerColor = $derived(currentPlaylist?.bannerColor || ALL_SONGS_THEME.bannerColor);
  const activeGradient = $derived(currentPlaylist?.gradient || ALL_SONGS_THEME.gradient);

  const isAllSongs = $derived(!currentPlaylist || currentPlaylist.id === 'songs' || currentPlaylist.id === 'all-songs');
  let playlistSongs = $derived.by(() => {
    if (isAllSongs || !currentPlaylist) {
      return libraryStore.songs;
    }
    return libraryStore.songsByPlaylist[currentPlaylist.id] ?? [];
  });

  let scrollContainerEl = $state<HTMLDivElement>();

  const search = $derived(createSearch(searchQuery));
  let filteredSongs = $derived(
    sortLibrarySongs(
      search.active ? playlistSongs.filter(search.matchesSong) : playlistSongs,
      uiStore.songsSortMode, uiStore.songsSortDirection,
      isAllSongs
    )
  );

  const canReorderSongs = $derived(uiStore.songsSortMode === 'custom' && !search.active);

  async function handleReorder(songs: MidiFile[]) {
    if (!canReorderSongs) return;
    try {
      if (isAllSongs || !currentPlaylist) {
        await libraryStore.reorderLibrary(songs.map(song => song.id));
      } else {
        await libraryStore.reorderPlaylist(currentPlaylist.id, songs.map(song => song.id));
      }
    } catch (error) {
      notificationCenter.error(t('common.error'), String(error));
    }
  }

  // Formatted duration for hero metadata (e.g. "31 hr 49 min" or "48 min")
  let totalDurationFormatted = $derived.by(() => {
    const totalSec = filteredSongs.reduce((acc, s) => {
      return acc + (s.durationSeconds ?? (s.durationMs ? s.durationMs / 1000 : 0));
    }, 0);
    const hours = Math.floor(totalSec / 3600);
    const minutes = Math.floor((totalSec % 3600) / 60);
    if (hours > 0) {
      return `${hours} hr ${minutes} min`;
    }
    return `${minutes} min`;
  });

  interface PlaylistSnapshot {
    id: string;
    title: string;
    description?: string;
    icon: string;
    gradient: string;
    badge: string;
    songCountText: string;
    durationText: string;
  }

  let previousPlaylist = $state<PlaylistSnapshot | null>(null);
  let isSweeping = $state(false);
  let lastPlaylistId = $state<string | null>(null);
  let lastSnapshot: PlaylistSnapshot | null = null;
  let transitionRevision = 0;
  let sweepTimer: ReturnType<typeof setTimeout> | null = null;

  function captureCurrentSnapshot(): PlaylistSnapshot {
    return {
      id: currentPlaylist?.id ?? libraryStore.selectedPlaylistId,
      title: playlistTitle,
      description: currentPlaylist?.description,
      icon: currentPlaylist?.icon || 'Cd',
      gradient: activeGradient,
      badge: 'Playlist',
      songCountText: `${filteredSongs.length} ${filteredSongs.length === 1 ? 'song' : 'songs'}`,
      durationText: totalDurationFormatted,
    };
  }

  $effect(() => {
    const selectedId = libraryStore.selectedPlaylistId;

    if (lastPlaylistId === null) {
      lastPlaylistId = selectedId;
      untrack(() => {
        lastSnapshot = captureCurrentSnapshot();
      });
      return;
    }

    if (selectedId !== lastPlaylistId) {
      const prevSnapshot = lastSnapshot ?? untrack(() => captureCurrentSnapshot());
      lastPlaylistId = selectedId;
      const rev = ++transitionRevision;

      if (animationStore.isOff) {
        isSweeping = false;
        previousPlaylist = null;
        untrack(() => {
          lastSnapshot = captureCurrentSnapshot();
        });
        return;
      }

      previousPlaylist = prevSnapshot;
      if (sweepTimer) clearTimeout(sweepTimer);
      isSweeping = false;

      requestAnimationFrame(() => {
        if (rev !== transitionRevision) return;
        isSweeping = true;

        sweepTimer = setTimeout(() => {
          if (rev === transitionRevision) {
            isSweeping = false;
            previousPlaylist = null;
            sweepTimer = null;
            lastSnapshot = captureCurrentSnapshot();
          }
        }, 550);
      });
    }
  });

  $effect(() => {
    // Keep snapshot in sync with counts and duration changes when not sweeping
    if (!isSweeping) {
      lastSnapshot = captureCurrentSnapshot();
    }
  });

  onDestroy(() => {
    if (sweepTimer) {
      clearTimeout(sweepTimer);
      sweepTimer = null;
    }
  });

  async function importMidi() {
    try {
      await importMidiFilesWithFeedback(undefined, currentPlaylist?.id);
    } catch (e) {
      notificationCenter.error(t('common.error'), String(e));
    }
  }

  let isScanning = $state(false);

  async function scanFolder() {
    if (isScanning) return;
    isScanning = true;
    notificationCenter.info(t('songs.scanningTitle'), t('songs.scanningMsg'));
    try {
      await libraryStore.scanFolder(settingsStore.settings.midiFolder);
      notificationCenter.success(
        t('songs.scanCompletedTitle'),
        t('songs.scanCompletedMsg', { count: libraryStore.songs.length })
      );
    } catch (e) {
      notificationCenter.error(t('common.error'), String(e));
    } finally {
      isScanning = false;
    }
  }

  async function handleFileDrop(e: DragEvent) {
    e.preventDefault();
    e.stopPropagation();
    if (isTauri) return;
    if (!e.dataTransfer?.files || e.dataTransfer.files.length === 0) return;

    const paths: string[] = [];
    for (let i = 0; i < e.dataTransfer.files.length; i++) {
      const file = e.dataTransfer.files[i] as any;
      if (file.path) {
        paths.push(file.path);
      }
    }

    const midiPaths = filterMidiFilePaths(paths);
    if (midiPaths.length > 0) {
      try {
        await importMidiFilesWithFeedback(midiPaths, currentPlaylist?.id);
      } catch (err) {
        notificationCenter.error(t('common.error'), String(err));
      }
    }
  }

  function handlePlay(song: MidiFile) {
    playbackStore.setAutoplaySource(currentPlaylist?.id ?? ALL_SONGS_PLAYLIST_ID);
    if (playbackStore.activeSong?.id === song.id) {
      playbackStore.togglePlay();
    } else {
      void playbackStore.play(song);
    }
  }

  async function handleDelete(ids: string[]) {
    try {
      await playbackStore.prepareSongRemoval(ids);
      await libraryStore.deleteSongs(ids);
      selectedSongIds = selectedSongIds.filter(id => !ids.includes(id));
      if (selectedSongId && ids.includes(selectedSongId)) selectedSongId = null;
    } catch (error) {
      notificationCenter.error(t('common.error'), String(error));
    }
  }

  async function handleRemoveFromPlaylist(ids: string[]) {
    if (!currentPlaylist || isBuiltInPlaylist(currentPlaylist.id)) return;
    const targetSongs = filteredSongs.filter(s => ids.includes(s.id));
    try {
      const removedCount = await libraryStore.removeSongsFromPlaylist(currentPlaylist.id, ids);
      selectedSongIds = selectedSongIds.filter(id => !ids.includes(id));
      if (selectedSongId && ids.includes(selectedSongId)) selectedSongId = null;
      notificationCenter.info(
        t('songs.removedFromPlaylistTitle', { playlist: currentPlaylist.title }),
        targetSongs.length === 1
          ? t('songs.removedFromPlaylistSingle', { title: targetSongs[0].title, playlist: currentPlaylist.title })
          : t('songs.removedFromPlaylistMultiple', { count: removedCount || ids.length, playlist: currentPlaylist.title })
      );
    } catch (error) {
      notificationCenter.error(t('common.error'), String(error));
    }
  }

  function handlePlayAll() {
    if (currentPlaylist) void playbackStore.playPlaylist(filteredSongs, currentPlaylist.id);
  }

  let isPlaylistPlaying = $derived(
    playbackStore.isPlaying && playbackStore.queuePlaylistId === currentPlaylist?.id
      && playlistSongs.some(song => song.id === playbackStore.activeSong?.id)
  );

  function handleViewInStudio(song: MidiFile) {
    playbackStore.loadSong(song);
    uiStore.activeTab = 'studio';
  }

  function handleEdit(song: MidiFile) {
    uiStore.openDialog('edit', song);
  }

  // Track scroll position to transition sticky headers from transparent to solid
  let scrollTop = $state(0);
  let heroHeight = $state(0);
  const isScrolled = $derived(scrollTop > 140);
  // Match the Queue fade once the hero has scrolled past the sticky controls.
  const rowFade = $derived(Math.min(1, Math.max(0, (scrollTop - heroHeight) / 28)));

  function handleViewScroll(e: Event) {
    const el = e.currentTarget as HTMLElement;
    scrollTop = el.scrollTop;
  }

  function scrollToTop() {
    const behavior = settingsStore.settings.smoothScrolling && !animationStore.isOff ? 'smooth' : 'instant';
    scrollContainerEl?.scrollTo({ top: 0, behavior });
  }
</script>


<CustomScrollViewer
  overlayScrollbar={true}
  persistenceKey={`songs:${libraryStore.selectedPlaylistId}`}
  class="songs-view {isScrolled ? 'is-scrolled' : ''}"
  contentClass="songs-view-content"
  contentStyle={`--song-row-fade: ${rowFade};`}
  bind:scrollContainer={scrollContainerEl}
  onscroll={handleViewScroll}
  fadeTop={false}
  fadeBottom={true}
  fadeHeight={36}
  fadeRampDistance={32}
  ondragover={(e) => e.preventDefault()}
  ondrop={handleFileDrop}
>
  <!-- Extended Continuous Header Gradient Backdrop (flows through Hero Banner, Action Bar, and into Table) -->
  <div
    class="header-gradient-backdrop"
    style="--header-gradient-color: {activeBannerColor}; --header-gradient-duration: {gradientTransitionDuration}s;"
    aria-hidden="true"
  ></div>

  <!-- Spotify Hero Banner: Big Text & Artwork, no username -->
  <div class="hero-banner" bind:offsetHeight={heroHeight}>
    <!-- Sweeping Album Artwork -->
    <div class="hero-artwork-host">
      {#if isSweeping && previousPlaylist}
        <div
          class="hero-artwork-layer hero-artwork-prev sweeping"
          style="background: {previousPlaylist.gradient};"
          aria-hidden="true"
        >
          <FluentIcon class="playlist-cover-icon" name={previousPlaylist.icon} filled={true} />
        </div>
      {/if}
      <div
        class="hero-artwork-layer hero-artwork-curr"
        class:sweeping={isSweeping}
        style="background: {activeGradient};"
      >
        <FluentIcon class="playlist-cover-icon" name={currentPlaylist?.icon || 'Cd'} filled={true} />
      </div>
    </div>

    <!-- Sweeping Hero Info (Type Badge, Title, Counts) -->
    <div class="hero-info-host">
      {#if isSweeping && previousPlaylist}
        <div class="hero-info-layer hero-info-prev sweeping" aria-hidden="true">
          <span class="hero-badge">{previousPlaylist.badge}</span>
          <h1 class="hero-title">{previousPlaylist.title}</h1>
          {#if previousPlaylist.description}
            <p class="hero-description">{previousPlaylist.description}</p>
          {/if}
          <div class="hero-meta">
            <span class="meta-item bold">{previousPlaylist.songCountText}</span>
            {#if previousPlaylist.durationText}
              <span class="meta-dot">•</span>
              <span class="meta-item">{previousPlaylist.durationText}</span>
            {/if}
          </div>
        </div>
      {/if}
      <div class="hero-info-layer hero-info-curr" class:sweeping={isSweeping}>
        <span class="hero-badge">Playlist</span>
        <h1 class="hero-title">{playlistTitle}</h1>
        {#if currentPlaylist?.description}
          <p class="hero-description">{currentPlaylist.description}</p>
        {/if}
        <div class="hero-meta">
          <span class="meta-item bold">{filteredSongs.length} {filteredSongs.length === 1 ? 'song' : 'songs'}</span>
          {#if totalDurationFormatted}
            <span class="meta-dot">•</span>
            <span class="meta-item">{totalDurationFormatted}</span>
          {/if}
        </div>
      </div>
    </div>
  </div>

  <!-- Action Bar: icon-only playback, search & filter buttons -->
  <div class="action-bar" class:sort-menu-open={sortMenuOpen || sortMenuExiting}>
    <div class="action-left">
      <button
        type="button"
        class="play-all-btn"
        onclick={handlePlayAll}
        title={isPlaylistPlaying ? t('player.pause') : 'Play All'}
        aria-label={isPlaylistPlaying ? t('player.pause') : 'Play All'}
      >
        <span class="play-all-disc">
          <PlayPauseIcon playing={isPlaylistPlaying} size={16} />
        </span>
      </button>

      <GradientSweep
        visible={isScrolled}
        direction="horizontal"
        anchor="left"
        gradientLength="24px"
        collapseMargin="left"
        marginAmount="var(--playlist-title-gap)"
        overflowVisibleOnComplete={false}
        class="sticky-title-sweep"
      >
        <span
          class="sticky-playlist-title"
          class:is-scrolled={isScrolled}
          role="button"
          tabindex="0"
          onclick={scrollToTop}
          onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') scrollToTop(); }}
        >
          <OverflowText
            text={playlistTitle}
            hoverBehavior="bounce"
            hoverTarget=".sticky-playlist-title"
            showTooltip={false}
          />
        </span>
      </GradientSweep>
    </div>

    <!-- Right: Custom Playlist Actions, Ghost Import, Ghost Refresh, Ghost Search, Ghost Filter -->
    <div class="action-right" class:expand-right={animationStore.searchExpansionDirection === 'right'}>
      {#if isCustomPlaylist && currentPlaylist}
        <button
          type="button"
          class="ghost-icon-btn theme-ghost-button"
          onclick={() => uiStore.openDialog('playlist', { mode: 'edit', playlist: currentPlaylist })}
          title={t('playlists.editPlaylist')}
          aria-label={t('playlists.editPlaylist')}
        >
          <FluentIcon name="Edit" size={15} />
        </button>
        <button
          type="button"
          class="ghost-icon-btn theme-ghost-button color-danger"
          onclick={() => void confirmAndDeletePlaylist(currentPlaylist)}
          title={t('playlists.deletePlaylist')}
          aria-label={t('playlists.deletePlaylist')}
        >
          <FluentIcon name="Delete" size={15} />
        </button>
      {/if}

      <!-- Import MIDI ghost button -->
      <button class="ghost-icon-btn theme-ghost-button" onclick={importMidi} title={t('songs.importMidiTooltip')}>
        <FluentIcon name="Add" size={16} />
      </button>

      <!-- Refresh / Scan folder ghost button -->
      <button class="ghost-icon-btn theme-ghost-button" onclick={scanFolder} title={t('songs.scanFolderTooltip')}>
        <FluentIcon name="ArrowClockwise" loading={isScanning} size={15} />
      </button>

      <ExpandableSearchBox bind:value={searchQuery} placeholder={t('songs.searchPlaceholder')} />

      <SortMenu options={sortOptions} value={uiStore.songsSortMode} title={t('songs.sort')}
        bind:open={sortMenuOpen} bind:exiting={sortMenuExiting}
        direction={uiStore.songsSortMode === 'custom' ? undefined : uiStore.songsSortDirection}
        onselect={(value) => uiStore.songsSortMode = value}
        ondirection={(value) => uiStore.songsSortDirection = value} />
    </div>
  </div>

  <!-- Shared SongListTable with Spotify-style resizable columns and sticky header -->
  <SongListTable
    songs={filteredSongs}
    canReorder={canReorderSongs}
    onreorder={handleReorder}
    embedInScroll={true}
    scrollContainer={scrollContainerEl}
    bind:selectedId={selectedSongId}
    bind:selectedIds={selectedSongIds}
    onplay={handlePlay}
    onviewinstudio={handleViewInStudio}
    onedit={handleEdit}
    onremovefromplaylist={isCustomPlaylist ? handleRemoveFromPlaylist : undefined}
    ondelete={!currentPlaylist || currentPlaylist.id === 'songs' || currentPlaylist.id === 'all-songs' ? handleDelete : undefined}
  />
</CustomScrollViewer>

<style>
  :global(.songs-view) {
    --action-bar-height: 64px;
    --song-table-header-top: var(--action-bar-height);
    height: 100%;
    width: 100%;
    position: relative;
    background: var(--surface-color, #121212);
  }

  :global(.songs-view-content) {
    position: relative;
    min-height: 100%;
    display: flex;
    flex-direction: column;
  }

  /* Extended Continuous Header Gradient */
  .header-gradient-backdrop {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    height: 285px;
    pointer-events: none;
    z-index: 0;
    background: linear-gradient(180deg, var(--header-gradient-color) 0%, transparent 100%);
    transition: --header-gradient-color var(--header-gradient-duration, 0s) cubic-bezier(0.16, 1, 0.3, 1);
  }

  /* Spotify-style hero banner */
  .hero-banner {
    display: flex;
    align-items: flex-end;
    gap: 24px;
    padding: 28px 24px 20px 24px;
    background: transparent;
    flex-shrink: 0;
    position: relative;
    z-index: 1;
  }

  /* Artwork Container */
  .hero-artwork-host {
    width: 140px;
    height: 140px;
    min-width: 140px;
    min-height: 140px;
    border-radius: 6px;
    box-shadow: var(--hero-artwork-shadow, 0 4px 60px rgba(0, 0, 0, 0.5));
    position: relative;
    overflow: hidden;
    flex-shrink: 0;
  }

  .hero-artwork-layer {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    border-radius: inherit;
    display: flex;
    align-items: center;
    justify-content: center;
    color: #ffffff;
  }

  .hero-artwork-layer.hero-artwork-curr {
    position: absolute;
    inset: 0;
    z-index: 1;
  }

  .hero-artwork-layer.hero-artwork-prev.sweeping {
    z-index: 1;
    pointer-events: none;
    -webkit-mask-image: linear-gradient(
      135deg,
      transparent 0%,
      transparent 42%,
      rgba(0, 0, 0, 0.5) 50%,
      #000 55%,
      #000 100%
    );
    mask-image: linear-gradient(
      135deg,
      transparent 0%,
      transparent 42%,
      rgba(0, 0, 0, 0.5) 50%,
      #000 55%,
      #000 100%
    );
    -webkit-mask-size: 320% 320%;
    mask-size: 320% 320%;
    -webkit-mask-repeat: no-repeat;
    mask-repeat: no-repeat;
    -webkit-mask-position: 100% 100%;
    mask-position: 100% 100%;
    will-change: mask-position, -webkit-mask-position;
    animation: sweepMaskOut 0.55s cubic-bezier(0.25, 1, 0.5, 1) forwards;
  }

  .hero-artwork-layer.hero-artwork-curr.sweeping {
    z-index: 2;
    -webkit-mask-image: linear-gradient(
      135deg,
      #000 0%,
      #000 45%,
      rgba(0, 0, 0, 0.5) 50%,
      transparent 58%,
      transparent 100%
    );
    mask-image: linear-gradient(
      135deg,
      #000 0%,
      #000 45%,
      rgba(0, 0, 0, 0.5) 50%,
      transparent 58%,
      transparent 100%
    );
    -webkit-mask-size: 320% 320%;
    mask-size: 320% 320%;
    -webkit-mask-repeat: no-repeat;
    mask-repeat: no-repeat;
    -webkit-mask-position: 100% 100%;
    mask-position: 100% 100%;
    will-change: mask-position, -webkit-mask-position;
    animation: sweepMaskIn 0.55s cubic-bezier(0.25, 1, 0.5, 1) forwards;
  }

  /* Info Container */
  .hero-info-host {
    flex: 1;
    display: grid;
    grid-template-columns: 100%;
    align-items: end;
    min-width: 0;
    position: relative;
  }

  .hero-info-layer {
    grid-area: 1 / 1;
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    min-width: 0;
    width: 100%;
    padding-right: 24px;
  }

  .hero-info-layer.hero-info-curr {
    z-index: 1;
  }

  .hero-info-layer.hero-info-prev.sweeping {
    z-index: 1;
    pointer-events: none;
    -webkit-mask-image: linear-gradient(
      135deg,
      transparent 0%,
      transparent 42%,
      rgba(0, 0, 0, 0.5) 50%,
      #000 55%,
      #000 100%
    );
    mask-image: linear-gradient(
      135deg,
      transparent 0%,
      transparent 42%,
      rgba(0, 0, 0, 0.5) 50%,
      #000 55%,
      #000 100%
    );
    -webkit-mask-size: 320% 320%;
    mask-size: 320% 320%;
    -webkit-mask-repeat: no-repeat;
    mask-repeat: no-repeat;
    -webkit-mask-position: 100% 100%;
    mask-position: 100% 100%;
    will-change: mask-position, -webkit-mask-position;
    animation: sweepMaskOut 0.55s cubic-bezier(0.25, 1, 0.5, 1) forwards;
  }

  .hero-info-layer.hero-info-curr.sweeping {
    z-index: 2;
    -webkit-mask-image: linear-gradient(
      135deg,
      #000 0%,
      #000 45%,
      rgba(0, 0, 0, 0.5) 50%,
      transparent 58%,
      transparent 100%
    );
    mask-image: linear-gradient(
      135deg,
      #000 0%,
      #000 45%,
      rgba(0, 0, 0, 0.5) 50%,
      transparent 58%,
      transparent 100%
    );
    -webkit-mask-size: 320% 320%;
    mask-size: 320% 320%;
    -webkit-mask-repeat: no-repeat;
    mask-repeat: no-repeat;
    -webkit-mask-position: 100% 100%;
    mask-position: 100% 100%;
    will-change: mask-position, -webkit-mask-position;
    animation: sweepMaskIn 0.55s cubic-bezier(0.25, 1, 0.5, 1) forwards;
  }

  /* Dual-Mask Keyframes (45-degree angle from upper-left to lower-right) */
  @keyframes sweepMaskOut {
    0% {
      -webkit-mask-position: 100% 100%;
      mask-position: 100% 100%;
    }
    100% {
      -webkit-mask-position: 0% 0%;
      mask-position: 0% 0%;
    }
  }

  @keyframes sweepMaskIn {
    0% {
      -webkit-mask-position: 100% 100%;
      mask-position: 100% 100%;
    }
    100% {
      -webkit-mask-position: 0% 0%;
      mask-position: 0% 0%;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .hero-artwork-layer.hero-artwork-prev.sweeping,
    .hero-artwork-layer.hero-artwork-curr.sweeping,
    .hero-info-layer.hero-info-prev.sweeping,
    .hero-info-layer.hero-info-curr.sweeping {
      animation: none;
      -webkit-mask-image: none;
      mask-image: none;
    }
  }

  .hero-badge {
    font-size: 12px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--text-primary);
    opacity: 0.9;
    margin-bottom: 4px;
  }

  .hero-title {
    font-size: clamp(32px, 5.5vw, 68px);
    font-weight: 800;
    letter-spacing: -0.04em;
    line-height: 1.05;
    color: var(--text-primary);
    margin: 0 0 10px 0;
    padding-right: 8px;
    user-select: text;
    word-break: break-word;
  }

  .hero-description {
    margin: 0 0 8px 0;
    font-size: 13px;
    line-height: 1.4;
    color: var(--text-secondary);
    max-width: 640px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .hero-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 13.5px;
    color: var(--text-secondary);
    font-weight: 500;
  }

  .meta-item.bold {
    font-weight: 600;
    color: var(--text-primary);
  }

  .meta-dot {
    opacity: 0.6;
  }

  /* Action Bar matching Spotify layout */
  .action-bar {
    container-type: inline-size;
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: var(--action-bar-height, 64px);
    box-sizing: border-box;
    padding: 12px 20px;
    background: transparent;
    flex-shrink: 0;
    gap: 16px;
    position: sticky;
    top: 0;
    z-index: 16;
    transition: background-color var(--anim-normal, 0.20s) ease;
  }

  .action-left {
    --play-button-size: 40px;
    --playlist-title-gap: 14px;
    container-type: inline-size;
    display: flex;
    align-items: center;
    /* Keep enough of the title visible to hover when search expands. */
    min-width: calc(var(--play-button-size) + var(--playlist-title-gap) + 64px);
    flex: 1;
    overflow: hidden;
  }

  :global(.sticky-title-sweep) {
    min-width: 0;
    max-width: 100%;
    align-items: center;
  }

  .sticky-playlist-title {
    display: block;
    font-size: clamp(18px, 2.2vw, 24px);
    font-weight: 700;
    letter-spacing: -0.03em;
    line-height: 1.4;
    color: var(--text-primary);
    max-width: calc(100cqi - var(--play-button-size) - var(--playlist-title-gap));
    user-select: none;
    cursor: pointer;
    transform: translateX(18px);
    transition: transform var(--anim-normal, 0.25s) cubic-bezier(0.16, 1, 0.3, 1);
  }

  .sticky-playlist-title :global(.overflow-text) {
    /* Leave room for the last bold glyph at both rest and the end of a bounce. */
    padding-inline-end: 0.2em;
  }

  .sticky-playlist-title.is-scrolled {
    transform: translateX(0);
  }

  .sticky-playlist-title:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
    border-radius: 4px;
  }

  @media (prefers-reduced-motion: reduce) {
    .sticky-playlist-title {
      transform: none !important;
      transition: none !important;
    }
  }

  :global(.no-animations) .sticky-playlist-title {
    transform: none !important;
    transition: none !important;
  }

  /* Raise the containing stacking context above the sticky song header too. */
  .action-bar.sort-menu-open {
    z-index: 2147483646; /* TooltipHost uses 2147483647. */
  }

  :global(.songs-view:not(.is-scrolled)) .action-bar {
    background: transparent;
  }

  :global(.songs-view.is-scrolled) .action-bar {
    background: var(--surface-color, #121212);
  }

  .action-right {
    display: flex;
    align-items: center;
    gap: 8px;
    position: relative;
  }

  .action-right :global(.expandable-search) {
    flex-shrink: 1;
    min-width: 32px;
  }

  /* Anchor the toolbar at its starting edge so either direction has room to grow. */
  .action-right.expand-right {
    margin-right: auto;
  }

  /* Keep the original 40px toolbar footprint as the icon grows. */
  .play-all-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: var(--play-button-size);
    height: var(--play-button-size);
    flex-shrink: 0;
    background: transparent;
    border: none;
    color: var(--bg-app);
    cursor: pointer;
    padding: 0;
    border-radius: 50%;
    transition: transform 0.1s ease;
    user-select: none;
  }

  .play-all-disc {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 32px;
    border-radius: 50%;
    background: var(--accent-color);
    transition: background var(--transition-fast);
  }

  .play-all-btn:hover .play-all-disc {
    background: var(--text-primary);
  }

  .play-all-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 3px;
  }

  .play-all-btn:active {
    transform: scale(0.97);
  }

  :global(.songs-view .song-list-container.embedded .table-header) {
    top: var(--action-bar-height, 64px);
  }

  :global(.songs-view:not(.is-scrolled) .song-list-container.embedded .table-header) {
    background: transparent !important;
  }

  :global(.songs-view.is-scrolled .song-list-container.embedded .table-header) {
    background: var(--surface-color, #121212) !important;
  }

  :global(.songs-view .song-list-container.embedded .table-header::before) {
    content: '';
    position: absolute;
    inset: 100% 0 auto;
    height: 32px;
    background: linear-gradient(to bottom, var(--surface-color, #121212), transparent);
    opacity: var(--song-row-fade, 0);
    pointer-events: none;
  }

  /* Ghost icon buttons (Search, Filter, Import, Refresh) */
  .ghost-icon-btn {
    width: 32px;
    height: 32px;
    flex-shrink: 0;
    border-radius: 4px;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
  }

</style>
