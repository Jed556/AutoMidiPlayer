<script lang="ts">
  import { playbackStore } from '../state/playbackStore.svelte';
  import { uiStore } from '../state/uiStore.svelte';
  import { notificationCenter } from '../ui/notificationCenter.svelte';
  import { createSearch } from '../utils/search';
  import { t } from '../i18n';
  import type { MidiFile } from '$shared/types/midi';
  import FluentIcon from '../components/Icons/FluentIcon.svelte';
  import SongListTable from '../components/Common/SongListTable.svelte';
  import ExpandableSearchBox from '../components/Common/ExpandableSearchBox.svelte';
  import ViewEmptyState from '../components/Common/ViewEmptyState.svelte';

  let filterText = $state('');
  let selectedSongId = $state<string | null>(null);
  let selectedSongIds = $state<string[]>([]);
  let selectedAutoplayUids = $state<string[]>([]);
  const search = $derived(createSearch(filterText));

  let filteredQueue = $derived(
    search.active ? playbackStore.queue.filter(search.matchesSong) : playbackStore.queue
  );

  let filteredAutoplay = $derived(
    search.active
      ? playbackStore.autoplayQueue.filter(item => search.matchesSong(item.song))
      : playbackStore.autoplayQueue
  );

  let autoplayDividerLabel = $derived(
    playbackStore.autoplaySourcePlaylistTitle
      ? t('queue.autoplayDividerFrom', { source: playbackStore.autoplaySourcePlaylistTitle })
      : t('queue.autoplayDivider')
  );

  let queueCountLabel = $derived(
    playbackStore.autoplayQueue.length > 0
      ? t('queue.inQueueWithAutoplay', {
          count: playbackStore.queue.length,
          autoplayCount: playbackStore.autoplayQueue.length,
        })
      : t('queue.inQueue', { count: playbackStore.queue.length })
  );

  function playQueueItem(song: MidiFile) {
    if (playbackStore.activeTrackSource !== 'autoplay' && playbackStore.activeSong?.id === song.id) {
      playbackStore.togglePlay();
      return;
    }
    playbackStore.play(song, { source: 'queue' });
  }

  function removeMultipleFromQueue(ids: string[]) {
    playbackStore.removeMultipleFromQueue(ids);
    selectedSongId = null;
    selectedSongIds = [];
    notificationCenter.info(
      t('queue.removedFromQueueTitle'),
      ids.length === 1
        ? t('queue.removedFromQueueMsg')
        : `${ids.length} tracks removed from queue.`
    );
  }

  function removeAutoplayItems(uids: string[]) {
    if (uids.length === 0) return;
    playbackStore.removeAutoplayItems(uids);
    selectedAutoplayUids = selectedAutoplayUids.filter(uid => !uids.includes(uid));
    notificationCenter.info(
      t('queue.removedFromQueueTitle'),
      uids.length === 1
        ? t('queue.removedFromQueueMsg')
        : `${uids.length} tracks removed from queue.`
    );
  }

  function removeSelected() {
    const ids = selectedSongIds.length > 0
      ? [...selectedSongIds]
      : (selectedSongId ? [selectedSongId] : []);
    const apUids = [...selectedAutoplayUids];
    if (ids.length === 0 && apUids.length === 0) return;
    const totalRemoved = ids.length + apUids.length;
    if (ids.length > 0) {
      playbackStore.removeMultipleFromQueue(ids);
      selectedSongId = null;
      selectedSongIds = [];
    }
    if (apUids.length > 0) {
      playbackStore.removeAutoplayItems(apUids);
      selectedAutoplayUids = [];
    }
    notificationCenter.info(
      t('queue.removedFromQueueTitle'),
      totalRemoved === 1
        ? t('queue.removedFromQueueMsg')
        : `${totalRemoved} tracks removed from queue.`
    );
  }

  function removeFromQueue(index: number) {
    const song = filteredQueue[index];
    if (song) playbackStore.removeMultipleFromQueue([song.id]);
    notificationCenter.info(t('queue.removedFromQueueTitle'), t('queue.removedFromQueueMsg'));
  }

  function clearQueue() {
    void playbackStore.clearQueue().catch(console.error);
    selectedSongId = null;
    selectedSongIds = [];
    selectedAutoplayUids = [];
    notificationCenter.info(t('queue.queueClearedTitle'), t('queue.queueClearedMsg'));
  }

  function handleViewInStudio(song: MidiFile) {
    playbackStore.loadSong(song);
    uiStore.activeTab = 'studio';
  }

  function handleEdit(song: MidiFile) {
    uiStore.openDialog('edit', song);
  }
</script>

<div class="queue-view">
  <!-- Top Bar: Filter and Actions matching WPF Queue.xaml -->
  <div class="queue-top-bar">
    <div class="filter-group">
      <ExpandableSearchBox
        placeholder={t('queue.filterPlaceholder')}
        bind:value={filterText}
        expandedWidth="250px"
      />

      <span class="queue-count-label">
        {queueCountLabel}
      </span>
    </div>

    <div class="actions-group">
      <!-- Remove selected items -->
      <button
        class="action-btn theme-ghost-button"
        onclick={removeSelected}
        disabled={!selectedSongId && selectedSongIds.length === 0 && selectedAutoplayUids.length === 0}
        title={t('queue.removeSelectedTooltip')}
      >
        <FluentIcon name="DismissCircle" size={16} />
      </button>

      <!-- Clear queue button -->
      <button
        class="action-btn theme-ghost-button color-danger"
        onclick={clearQueue}
        disabled={playbackStore.queue.length === 0 && playbackStore.autoplayQueue.length === 0}
        title={t('queue.clearQueueTooltip')}
      >
        <FluentIcon name="Delete" size={16} />
      </button>
    </div>
  </div>

  <!-- Shared SongListTable in Queue mode -->
  <SongListTable
    songs={filteredQueue}
    autoplayItems={filteredAutoplay}
    {autoplayDividerLabel}
    activeSection={playbackStore.activeTrackSource}
    activeAutoplayUid={playbackStore.activeAutoplayUid}
    isQueue={true}
    canReorder={!search.active}
    bind:selectedId={selectedSongId}
    bind:selectedIds={selectedSongIds}
    bind:selectedAutoplayUids
    onplay={(song) => playQueueItem(song)}
    onplayautoplay={(item) => void playbackStore.playAutoplayItem(item.uid)}
    onremove={removeFromQueue}
    onremoveselected={removeMultipleFromQueue}
    onremoveautoplay={removeAutoplayItems}
    onviewinstudio={handleViewInStudio}
    onedit={handleEdit}
    onreorder={(newOrder) => {
      if (search.active) return;
      playbackStore.reorderQueue(newOrder);
    }}
  >
    {#snippet emptyContent()}
      {@const filteredOut = search.active && (playbackStore.queue.length > 0 || playbackStore.autoplayQueue.length > 0)}
      <ViewEmptyState icon="MusicNote2" title={t(filteredOut ? 'discover.noResults' : 'queue.emptyTitle')}
        description={t(filteredOut ? 'queue.filterHint' : 'queue.emptyHint')} />
    {/snippet}
  </SongListTable>
</div>

<style>
  .queue-view {
    display: flex;
    flex-direction: column;
    height: 100%;
    width: 100%;
    overflow: hidden;
    padding-top: 8px;
  }

  /* Top Bar matching WPF Queue.xaml */
  .queue-top-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 16px 8px 16px;
    gap: 12px;
    flex-shrink: 0;
  }

  .filter-group {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .filter-group :global(.expandable-search) {
    flex-shrink: 1;
    min-width: 32px;
  }

  .queue-count-label {
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: 12px;
    color: var(--text-primary);
    opacity: 0.7;
    margin-left: 6px;
    white-space: nowrap;
  }

  .actions-group {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .action-btn {
    width: 32px;
    height: 32px;
    border-radius: 4px;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
  }
</style>
