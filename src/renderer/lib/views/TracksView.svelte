<script lang="ts">
  import ViewEmptyState from '../components/Common/ViewEmptyState.svelte';
  import { cubicOut } from 'svelte/easing';
  import { Tween, prefersReducedMotion } from 'svelte/motion';
  import { createFrameResizeObserver } from '../utils/frameResizeObserver';
  import { trackRows } from '../utils/trackList';
  import EmptyTracksToggle from '../components/Tracks/EmptyTracksToggle.svelte';
  import VirtualTrackList from '../components/Tracks/VirtualTrackList.svelte';
  import { animationStore } from '../state/animationStore.svelte';
  import { playbackStore } from '../state/playbackStore.svelte';
  import { uiStore } from '../state/uiStore.svelte';
  import { t } from '../i18n';
  import TrackCard from '../components/Tracks/TrackCard.svelte';
  import TrackDetailsButton from '../components/Tracks/TrackDetailsButton.svelte';
  import { trackSummary } from '../components/Tracks/trackDetails';
  import CustomScrollViewer from '../components/Common/CustomScrollViewer.svelte';

  const expansion = new Tween<number[]>([], { easing: cubicOut });
  const duration = $derived(prefersReducedMotion.current ? 0 : animationStore.durationMs);
  let expandedTrackIds = $state<Set<number>>(new Set());

  // Derive total notes and playable stats directly from reactive playbackStore
  let totalNotes = $derived(playbackStore.totalNotes);
  let accessibleNotes = $derived(playbackStore.accessibleNotes);
  let playablePercentage = $derived(playbackStore.playablePercentage);

  const rows = $derived(trackRows(playbackStore.activeSong?.tracks ?? []));

  let isAnyExpanded = $derived(expandedTrackIds.size > 0);

  function toggleAllExpanded() {
    if (isAnyExpanded) {
      expandedTrackIds = new Set();
    } else {
      expandedTrackIds = new Set(rows.filter(row => uiStore.showEmptyTracks || !row.empty).map(row => row.track.index));
    }
  }

  function toggleTrackExpand(id: number) {
    const next = new Set(expandedTrackIds);
    if (next.has(id)) {
      next.delete(id);
    } else {
      next.add(id);
    }
    expandedTrackIds = next;
  }

  let scrollHostEl = $state<HTMLDivElement>();
  let viewer = $state<ReturnType<typeof CustomScrollViewer>>();
  let cardWidth = $state(typeof window !== 'undefined' ? window.innerWidth : 1000);
  let cardHeight = $state(60);
  let panelHeight = $state(67);
  // The accordion overlaps the header by 4px. Keep the original 8px row gap.
  const step = $derived(cardHeight - 4 + 8);

  let lastRows: typeof rows;
  $effect.pre(() => {
    const target = rows.map(({ track }) => Number(expandedTrackIds.has(track.index)));
    void expansion.set(target, { duration: rows === lastRows ? duration : 0 });
    lastRows = rows;
  });

  $effect(() => {
    const host = scrollHostEl;
    if (!host) return;
    const measure = () => { cardWidth = host.clientWidth; };
    measure();
    const observer = createFrameResizeObserver(measure);
    observer.observe(host);
    return () => observer.disconnect();
  });

  // All headers have the same two-line footprint. Measure the natural panel
  // inside the accordion so even collapsed rows account for wrapped controls.
  let measured = false;
  function measureTrack(node: HTMLElement, isFirst: () => boolean) {
    $effect(() => {
      if (!isFirst()) return;
      const card = node.querySelector<HTMLElement>('.track-card');
      const panel = node.querySelector('.expanded-panel');
      if (!card || !panel) return;
      // Scroll persistence restores pixels before the first observer callback.
      if (!measured && card.offsetHeight) {
        cardHeight = card.offsetHeight;
        measured = true;
      }
      const observer = createFrameResizeObserver(entries => {
        for (const entry of entries) {
          const height = entry.borderBoxSize[0].blockSize;
          if (!height) continue;
          if (entry.target === card) cardHeight = height;
          else panelHeight = height;
        }
      });
      observer.observe(card, { box: 'border-box' });
      observer.observe(panel, { box: 'border-box' });
      return () => observer.disconnect();
    });
  }

  const summary = $derived(trackSummary(cardWidth, uiStore.libraryWidth > 85));

  let interactedTrackIds = $state<Set<number>>(new Set());

  function toggleTrackMute(trackIndex: number, muted: boolean) {
    const next = new Set(interactedTrackIds);
    next.add(trackIndex);
    interactedTrackIds = next;
    void playbackStore.setTrackMuted(trackIndex, muted);
  }
</script>

<div class="tracks-view">
  {#if playbackStore.activeSong}
    <!-- Top Bar Summary matching WPF TrackView.xaml -->
    <div class="top-summary-box">
      <!-- Leftmost: Playable percentage -->
      <div class="stat-group">
        <span class="stat-caption">{t('tracks.playable')}</span>
        <span class="stat-value">{playablePercentage.toFixed(1)}%</span>
      </div>

      <!-- Middle: Notes fraction -->
      <div class="stat-group middle">
        <span class="stat-caption">{t('tracks.playableNotes')}</span>
        <span class="stat-value">
          {accessibleNotes.toLocaleString()}
          <span class="subtle-slash">/</span>
          <span class="subtle-total">{totalNotes.toLocaleString()}</span>
        </span>
      </div>

      <div class="header-actions">
        <EmptyTracksToggle />
        <TrackDetailsButton expanded={isAnyExpanded} label={t('tracks.expandAll')} size={16} onclick={toggleAllExpanded} />
      </div>
    </div>

    <!-- Track Cards List -->
    <CustomScrollViewer
      bind:this={viewer}
      persistenceKey={`tracks:${playbackStore.activeSong?.id ?? 'none'}`}
      class="tracks-scroll-viewer"
      contentClass="tracks-scroll-host"
      bind:scrollContainer={scrollHostEl}
      padding="0 0 8px"
      fadeHeight={36}
    >
      <VirtualTrackList {viewer} {rows} {step} {panelHeight} expansion={expansion.current}>
        {#snippet children(i, first)}
          {const row = $derived(rows[i])}
          <TrackCard {row} {first} {summary} {measureTrack}
            isExpanded={expandedTrackIds.has(row.track.index)} open={expansion.current[i] ?? 0}
            interacted={interactedTrackIds.has(row.track.index)}
            onexpand={toggleTrackExpand} onmute={toggleTrackMute} />
        {/snippet}
      </VirtualTrackList>
    </CustomScrollViewer>
  {:else}
    <ViewEmptyState icon="MusicNote2" title={t('tracks.noSongLoaded')} description={t('tracks.noSongLoadedSub')} />
  {/if}
</div>

<style>
  .tracks-view {
    display: flex;
    flex-direction: column;
    height: 100%;
    width: 100%;
    padding: 12px 18px;
    overflow: hidden;
    user-select: none;
  }

  /* Top Bar Summary matching WPF TrackView.xaml */
  .top-summary-box {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 12px 16px;
    margin-bottom: 10px;
    border: 1px solid var(--card-stroke);
    border-radius: 6px;
    background: var(--card-bg);
    box-shadow: var(--card-shadow);
    flex-shrink: 0;
  }

  .stat-group {
    display: flex;
    flex-direction: column;
  }

  .stat-group.middle {
    flex: 1;
    margin-left: 32px;
  }

  .stat-caption {
    font-size: 11px;
    color: var(--text-primary);
    opacity: 0.6;
    line-height: 1.2;
  }

  .stat-value {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-primary);
    line-height: 1.3;
    margin-top: 2px;
  }

  .subtle-slash {
    color: var(--text-secondary);
    margin: 0 2px;
    opacity: 0.6;
  }

  .subtle-total {
    color: var(--text-secondary);
    opacity: 0.8;
  }

  .header-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  /* Tracks Scroll Host */
  :global(.tracks-scroll-viewer) {
    flex: 1;
    min-height: 0;
    width: 100%;
  }
</style>
