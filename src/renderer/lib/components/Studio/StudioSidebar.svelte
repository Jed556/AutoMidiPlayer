<script lang="ts">
  import WrappingText from '../Common/WrappingText.svelte';
  import RightSidebar from '../Common/RightSidebar.svelte';
  import { playbackStore } from '../../state/playbackStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import { gameStore } from '../../state/gameStore.svelte';
  import type { MidiTrack } from '$shared/types/midi';
  import { t } from '../../i18n';
  import { getTrackColor, generateKeyOptions, getKeyNoteName, formatSignedOffset, formatBpm } from '../../utils/musicConstants';
  import { PLAYBACK_SPEED_OPTIONS } from '../../utils/playbackSpeeds';
  import { trackRows } from '../../utils/trackList';
  import { studioTrackLayout } from './studioDisplay';
  import EmptyTracksToggle from '../Common/EmptyTracksToggle.svelte';
  import VirtualTrackList from '../Common/VirtualTrackList.svelte';
  import SoloIcon from '../Icons/SoloIcon.svelte';
  import VolumeIcon from '../Icons/VolumeIcon.svelte';
  import ToggleSwitch from '../Common/ToggleSwitch.svelte';
  import HoldNotesControl from '../Common/HoldNotesControl.svelte';
  import Dropdown from '../Common/Dropdown.svelte';
  import CustomScrollViewer from '../Common/CustomScrollViewer.svelte';
  import SidebarPanels from '../Common/SidebarPanels.svelte';
  import SlidingTabs from '../Common/SlidingTabs.svelte';

  let {
    selectedTrackIndex = $bindable<number | null>(null),
    hoveredTrackIndex = $bindable<number | null>(null),
  } = $props();

  $effect(() => {
    playbackStore.activeSong?.id;
    selectedTrackIndex = null;
    hoveredTrackIndex = null;
  });

  let isCollapsed = $derived(uiStore.studioSidebarCollapsed);
  const tabs = $derived([
    { id: 'tracks', label: t('studio.tracks'), icon: 'Layer' },
    { id: 'settings', label: t('studio.songSettings'), icon: 'Settings' },
    { id: 'markers', label: t('studio.timelineMarkers'), icon: 'Pin' },
  ]);
  const viewers = $state<Record<string, ReturnType<typeof CustomScrollViewer> | undefined>>({});
  const tracksTab = $derived(uiStore.studio.sidebarTab === 'tracks');
  const rows = $derived(trackRows(playbackStore.activeSong?.tracks ?? []));
  const hasEmptyTracks = $derived(rows.some(row => row.empty));
  const { height, gap, padding } = studioTrackLayout;

  // A removed row may never receive mouseleave or blur. Release its temporary
  // piano-roll preview without dropping a selection that just scrolled away.
  function releasePreview(_node: HTMLElement, index: number) {
    return { destroy() {
      if (hoveredTrackIndex === index) hoveredTrackIndex = null;
    } };
  }

  $effect(() => {
    if (isCollapsed || !tracksTab) hoveredTrackIndex = null;
    if (!uiStore.showEmptyTracks && selectedTrackIndex !== null &&
        rows.some(row => row.empty && row.track.index === selectedTrackIndex)) {
      selectedTrackIndex = null;
    }
  });

  const keyOffsetOptions = $derived(
    generateKeyOptions(playbackStore.keyOffsetBase).map(opt => ({
      value: opt.value,
      label: `${opt.offsetDisplay} ${opt.noteDisplay}`
    }))
  );

  const speedOptions = PLAYBACK_SPEED_OPTIONS;

  const baseKeyOptions = Array.from({ length: 55 }, (_, index) => {
    const value = index - 27;
    return { value, label: `${formatSignedOffset(value)} ${getKeyNoteName(value)}` };
  });

  const transposeOptions = $derived([
    { value: 'Smart', label: t('player.transposeSmart') || 'Smart' },
    { value: 'Ignore', label: t('player.transposeIgnore') || 'Ignore' },
    { value: 'Up', label: t('player.transposeUp') || 'Up' },
    { value: 'Down', label: t('player.transposeDown') || 'Down' }
  ]);

  function trackLevel(track: MidiTrack) {
    return (track.muted ?? track.isMuted) ? 0 : playbackStore.getTrackVolume(track.index);
  }

  // Studio solos a track by silencing every other track, including offscreen rows.
  const soloIndex = $derived.by(() => {
    if (rows.length < 2) return null;
    let only: number | null = null;
    for (const { track } of rows) {
      if (trackLevel(track) === 0) continue;
      if (only !== null) return null;
      only = track.index;
    }
    return only;
  });

  function toggleTrackMute(trackId: number) {
    const song = playbackStore.activeSong;
    if (!song) return;
    const track = song.tracks.find(t => t.index === trackId);
    if (track) {
      const trackIndex = (track.index ?? (track.id ? track.id - 1 : 0)) as number;
      const nextMuted = trackLevel(track) !== 0;
      track.muted = nextMuted;
      track.isMuted = nextMuted;
      playbackStore.setTrackMuted(trackIndex, nextMuted);
    }
  }

  function soloTrack(trackId: number) {
    const song = playbackStore.activeSong;
    if (!song) return;
    if (soloIndex === trackId) {
      // Unsolo all
      song.tracks.forEach(t => {
        t.muted = false;
        t.isMuted = false;
        playbackStore.setTrackMuted(t.index ?? (t.id ? t.id - 1 : 0), false);
      });
    } else {
      song.tracks.forEach(t => {
        const isTarget = t.index === trackId;
        t.muted = !isTarget;
        t.isMuted = !isTarget;
        playbackStore.setTrackMuted(t.index ?? (t.id ? t.id - 1 : 0), !isTarget);
      });
    }
  }

  // Active track IDs set
  let activeTrackIds = $derived(new Set(playbackStore.activeNotes.map(n => n.trackId)));

  function toggleSidebar() {
    uiStore.toggleStudioSidebar();
  }
</script>

<RightSidebar collapsed={isCollapsed} ontoggle={toggleSidebar} disabled={playbackStore.isChangingSongContext} label="Studio">
  <div class="sidebar-tabs">
    <SlidingTabs
      label="Studio panels"
      value={uiStore.studio.sidebarTab}
      onselect={id => uiStore.studio.sidebarTab = id as typeof uiStore.studio.sidebarTab}
      {tabs}
    />
    {#if hasEmptyTracks}
      <div class="track-filter">
        <EmptyTracksToggle />
      </div>
    {/if}
  </div>

  <SidebarPanels {tabs} value={uiStore.studio.sidebarTab}>
    {#snippet children(tab)}
      <CustomScrollViewer
        persistenceKey={`studio-sidebar:${playbackStore.activeSong?.id ?? 'none'}:${tab}`}
        class="sidebar-content-viewer"
        contentClass="sidebar-content"
        padding={tab === 'tracks' ? `${padding}px ${padding}px ${padding - gap}px` : `${padding}px`}
        bind:this={viewers[tab]}
      >
        {#if tab === 'tracks'}
          {#if playbackStore.activeSong}
            <VirtualTrackList viewer={viewers.tracks} {rows} step={height + gap}>
              {#snippet children(i)}
                {@const track = rows[i].track}
                {@const trackIndex = track.index}
                {@const trackName = track.name || t('tracks.trackNum', { num: trackIndex + 1 })}
                {@const trackColor = track.color || getTrackColor(trackIndex, rows.length, 'var(--accent)')}
                {@const volume = trackLevel(track)}
                {@const isMuted = volume === 0}
                {@const isSolo = soloIndex === trackIndex}
                {@const isPlaying = activeTrackIds.has(trackIndex) && !isMuted}
                <div
                  class="track-item"
                  use:releasePreview={trackIndex}
                  style:height={`${height}px`}
                  class:muted={isMuted}
                  class:playing={isPlaying}
                  class:highlighted={(hoveredTrackIndex ?? selectedTrackIndex) === trackIndex}
                  style="--track-color: {trackColor}"
                  role="group"
                  aria-label={trackName}
                  onmouseenter={() => hoveredTrackIndex = trackIndex}
                  onmouseleave={() => hoveredTrackIndex = null}
                >
                  <div class="track-color-indicator"></div>

                  <button
                    class="track-details"
                    aria-pressed={selectedTrackIndex === trackIndex}
                    aria-label={`${trackName}: ${t('studio.highlightTrack')}`}
                    title={t('studio.highlightTrack')}
                    onclick={() => selectedTrackIndex = selectedTrackIndex === trackIndex ? null : trackIndex}
                    onfocus={() => hoveredTrackIndex = trackIndex}
                    onblur={() => hoveredTrackIndex = null}
                  >
                    <div class="track-name">{trackName}</div>
                    <div class="track-instrument">{track.instrument || track.instrumentName || 'Instrument'}</div>
                  </button>

                  <div class="track-controls">
                    <button
                      class="track-action-btn"
                      class:active={!isMuted}
                      aria-label={isMuted ? t('studio.unmute') : t('studio.mute')}
                      aria-pressed={isMuted}
                      onclick={() => toggleTrackMute(trackIndex)}
                      title={isMuted ? t('studio.unmute') : t('studio.mute')}
                    >
                      <VolumeIcon {volume} size={13} />
                    </button>

                    <button
                      class="track-action-btn solo-btn"
                      class:active={isSolo}
                      onclick={() => soloTrack(trackIndex)}
                      aria-label={t('studio.solo')}
                      aria-pressed={isSolo}
                      title={t('studio.solo')}
                    >
                      <SoloIcon filled={isSolo} />
                    </button>
                  </div>
                </div>
              {/snippet}
            </VirtualTrackList>
          {:else}
            <div class="empty-hint">{t('studio.noTracksLoaded')}</div>
          {/if}
        {:else if tab === 'settings'}
          <!-- Song Settings Tab (Faithful to original WPF AutoMidiPlayer) -->
          <div class="settings-tab">
            <p class="settings-scope"><WrappingText text={t('studio.settingsScope', {
              game: gameStore.activeGame?.displayName ?? '', instrument: gameStore.activeInstrument?.name ?? '',
            })} /></p>
            {#if playbackStore.activeSong}
              <section class="settings-section">
                <h3>Key &amp; Transpositions</h3>
                <div class="settings-row-2">
                  <div class="setting-group-col">
                    <span class="group-label">Base Key Offset</span>
                    <Dropdown
                      value={playbackStore.baseKeyOffset}
                      disabled={gameStore.isChordPadsMode}
                      options={baseKeyOptions}
                      onchange={(val) => playbackStore.setBaseKeyOffset(Number(val))}
                    />
                  </div>

                  <div class="setting-group-col">
                    <span class="group-label">{t('studio.keyOffsetLabel') || 'Key Offset'}</span>
                    <Dropdown
                      value={playbackStore.keyOffset}
                      options={keyOffsetOptions}
                      onchange={(val) => playbackStore.setKeyOffset(Number(val))}
                    />
                  </div>
                </div>
                <div class="setting-group">
                  <span class="group-label">{t('studio.transposeModeLabel') || 'Transpose Mode'}</span>
                  <Dropdown
                    value={playbackStore.effectiveTransposeMode}
                    disabled={gameStore.isChordPadsMode}
                    options={transposeOptions}
                    onchange={(val) => playbackStore.setTransposeMode(val)}
                  />
                </div>
                <div class="setting-group switch-row-card">
                  <div class="switch-card-text">
                    <div class="switch-card-title"><WrappingText text={t('studio.keyMarkers') || 'Key Change Markers'} /></div>
                    <div class="switch-card-desc"><WrappingText text={t('studio.keyMarkersDesc') || 'Apply timeline key offset changes'} /></div>
                  </div>
                  <ToggleSwitch
                    bind:checked={playbackStore.enableKeyChangeMarkers}
                    onchange={(val) => playbackStore.setKeyChangeMarkersEnabled(val)}
                  />
                </div>
              </section>

              <section class="settings-section">
                <h3>Song Timings</h3>
                <div class="settings-row-2">
                  <div class="setting-group-col">
                    <span class="group-label">{t('studio.playbackSpeedLabel') || 'Playback Speed'}</span>
                    <Dropdown
                      bind:value={playbackStore.playbackSpeed}
                      options={speedOptions}
                      onchange={(val) => playbackStore.setPlaybackSpeed(Number(val))}
                    />
                  </div>
                  <div class="setting-group-col">
                    <label class="group-label" for="studio-song-bpm">BPM</label>
                    <input
                      id="studio-song-bpm"
                      class="setting-input"
                      type="number"
                      min="0.1"
                      max="999"
                      step="0.01"
                      value={playbackStore.activeSong.bpmOverride == null ? '' : formatBpm(playbackStore.activeSong.bpmOverride)}
                      placeholder={formatBpm(playbackStore.activeSong.nativeBpm ?? playbackStore.activeSong.bpm)}
                      onchange={(event) => {
                        const value = Number((event.currentTarget as HTMLInputElement).value);
                        playbackStore.setBpmOverride(Number.isFinite(value) && value > 0 ? value : null);
                      }}
                    />
                  </div>
                </div>
              </section>

              <section class="settings-section">
                <h3>Note Playback</h3>
                <div class="note-controls">
                  <div class="note-control">
                    <div class="switch-card-text">
                      <div class="switch-card-title">Hold Notes</div>
                    </div>
                    <HoldNotesControl
                      checked={playbackStore.holdNotes}
                      thresholdMs={playbackStore.tapThresholdMs}
                      showLabel={false}
                      onchange={(val) => playbackStore.setHoldNotes(val)}
                      onthresholdchange={(val) => playbackStore.setTapThresholdMs(val)}
                    />
                  </div>

                  <div class="note-control">
                    <div class="switch-card-text">
                      <div class="switch-card-title">Merge Notes</div>
                      <div class="switch-card-desc"><WrappingText text="Combine nearby notes during playback" /></div>
                    </div>
                    <div class="merge-setting-control">
                      <ToggleSwitch
                        checked={playbackStore.mergeNotes}
                        onchange={(val) => playbackStore.setMergeNotes(val)}
                      />
                      <div class="tolerance-field">
                        <label class="tolerance-label" for="studio-merge-tolerance">Tolerance</label>
                        <div class="tolerance-input-row">
                          <input
                            id="studio-merge-tolerance"
                            class="tolerance-input"
                            type="number"
                            min="1"
                            max="1000"
                            step="1"
                            value={playbackStore.mergeToleranceMs}
                            disabled={!playbackStore.mergeNotes}
                            onchange={(event) => playbackStore.setMergeToleranceMs(Number((event.currentTarget as HTMLInputElement).value))}
                          />
                          <span class="tolerance-unit">ms</span>
                        </div>
                      </div>
                    </div>
                  </div>
                </div>
              </section>

            {:else}
              <div class="empty-hint">{t('studio.loadSongPrompt')}</div>
            {/if}
          </div>
        {:else}
                <div class="markers-sidebar-section">
                  <div class="markers-sidebar-header">
                    <span class="group-label">{t('studio.timelineMarkers')} ({playbackStore.activeSong?.keyMarkers?.length || 0})</span>
                  </div>
                  {#if playbackStore.activeSong?.keyMarkers && playbackStore.activeSong.keyMarkers.length > 0}
                    <div class="markers-sidebar-list">
                      {#each playbackStore.activeSong.keyMarkers as marker (marker.id)}
                        <div
                          class="marker-sidebar-item"
                          class:is-active={marker.id === playbackStore.selectedMarkerId}
                        >
                          <button class="marker-item-info" onclick={() => {
                            playbackStore.toggleMarker(marker);
                          }}>
                            <div class="marker-item-label">{marker.noteDisplay || marker.key} ({marker.offsetDisplay})</div>
                            <div class="marker-item-time">{(marker.time ?? (marker.timeMs / 1000)).toFixed(2)}s</div>
                          </button>
                          <div class="marker-item-actions">
                            <button
                              type="button"
                              class="marker-action-btn marker-go-btn"
                              title={t('studio.seekToMarker') || 'Go to marker position'}
                              aria-label={t('studio.seekToMarker') || 'Go to marker position'}
                              onclick={(e) => {
                                e.stopPropagation();
                                const timeSec = marker.time ?? (marker.timeMs / 1000);
                                playbackStore.seek(timeSec);
                                playbackStore.selectedMarkerId = marker.id;
                                playbackStore.selectedKeyOffset = marker.keyOffset;
                              }}
                            >
                              <svg width="12" height="12" viewBox="0 0 16 16" fill="currentColor">
                                <path d="M3 1.713a.7.7 0 0 1 1.05-.607l10.89 6.288a.7.7 0 0 1 0 1.212L4.05 14.894A.7.7 0 0 1 3 14.288z"/>
                              </svg>
                            </button>
                            <button
                              type="button"
                              class="marker-action-btn marker-delete-btn"
                              title={t('studio.deleteMarkerTooltip') || 'Delete marker'}
                              aria-label={t('studio.deleteMarkerTooltip') || 'Delete marker'}
                              onclick={(e) => {
                                e.stopPropagation();
                                playbackStore.deleteKeyMarker(marker.id);
                              }}
                            >
                              <svg width="12" height="12" viewBox="0 0 16 16" fill="currentColor">
                                <path d="M5.5 5.5A.5.5 0 0 1 6 6v6a.5.5 0 0 1-1 0V6a.5.5 0 0 1 .5-.5zm2.5 0a.5.5 0 0 1 .5.5v6a.5.5 0 0 1-1 0V6a.5.5 0 0 1 .5-.5zm3 .5a.5.5 0 0 0-1 0v6a.5.5 0 0 0 1 0V6z"/>
                                <path fill-rule="evenodd" d="M14.5 3a1 1 0 0 1-1 1H13v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V4h-.5a1 1 0 0 1-1-1V2a1 1 0 0 1 1-1H6a1 1 0 0 1 1-1h2a1 1 0 0 1 1 1h3.5a1 1 0 0 1 1 1v1zM4.118 4 4 4.059V13a1 1 0 0 0 1 1h6a1 1 0 0 0 1-1V4.059L11.882 4H4.118zM2.5 3V2h11v1h-11z"/>
                              </svg>
                            </button>
                          </div>
                        </div>
                      {/each}
                    </div>
                  {:else}
                    <div class="sidebar-no-markers">
                      {t('studio.noKeyChangesShort') || 'No key markers on timeline.'}
                    </div>
                  {/if}
                </div>
        {/if}
      </CustomScrollViewer>
    {/snippet}
  </SidebarPanels>
</RightSidebar>

<style>
  .settings-scope { margin: 0 0 12px; font-size: 11px; color: var(--text-secondary); }
  :global(.sidebar-content-viewer) {
    flex: 1;
    min-height: 0;
    width: 100%;
  }

  .sidebar-tabs {
    display: flex;
    flex: none;
  }

  .sidebar-tabs :global(.sliding-tabs) {
    flex: 1;
    min-width: 0;
  }

  .track-filter {
    display: flex;
    align-items: center;
    padding: 0 6px 0 2px;
    background: rgba(255, 255, 255, 0.02);
    border-bottom: 1px solid var(--border-subtle, rgba(255, 255, 255, 0.06));
  }

  .track-item {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 6px;
    background: var(--bg-card);
    border: none;
    opacity: 1;
    transition: opacity var(--transition-normal, 0.22s cubic-bezier(0, 0, 0.2, 1)),
                background var(--transition-fast),
                box-shadow var(--transition-fast);
  }

  .track-item:hover {
    background: var(--card-highlight, #2A2A2A);
  }

  .track-item.muted {
    opacity: 0.45;
  }

  .track-item.playing {
    background: var(--card-highlight, #2A2A2A);
    box-shadow: inset 0 0 0 1.5px var(--track-color);
  }

  .track-item.highlighted {
    box-shadow: inset 0 0 0 2px var(--track-color);
  }

  .track-color-indicator {
    width: 4px;
    height: 28px;
    border-radius: 2px;
    background: var(--track-color);
    flex-shrink: 0;
  }

  .track-details {
    flex: 1;
    min-width: 0;
    padding: 0;
    border: 0;
    background: transparent;
    text-align: left;
    font: inherit;
    cursor: pointer;
  }

  .track-details:focus-visible {
    outline: 2px solid var(--track-color);
    outline-offset: 3px;
  }

  .track-name {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .track-instrument {
    font-size: 10.5px;
    color: var(--text-tertiary);
    margin-top: 1px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .track-controls {
    display: flex;
    align-items: center;
    gap: 3px;
  }

  .track-action-btn {
    width: 24px;
    height: 24px;
    border-radius: 3px;
    background: transparent;
    border: none;
    color: var(--text-primary);
    opacity: 0.4;
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: opacity var(--transition-normal, 0.22s cubic-bezier(0, 0, 0.2, 1));
  }

  .track-action-btn:hover {
    background: transparent;
    opacity: 1;
  }

  .track-action-btn.active {
    color: var(--accent-color, var(--accent, #1DB954));
    opacity: 0.9;
  }

  .track-action-btn.active:hover {
    color: var(--accent-color, var(--accent, #1DB954));
    opacity: 1;
  }

  .track-action-btn:active {
    opacity: 0.75;
  }

  /* Song Settings Tab */
  .settings-tab {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .settings-row-2 {
    display: flex;
    gap: 14px;
  }

  .settings-section {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 12px;
    border-radius: 6px;
    background: var(--control-fill);
  }

  .settings-section h3 {
    margin: 0;
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 600;
    line-height: 1.3;
  }

  .setting-group-col {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    padding: 0;
  }

  .setting-group {
    border: none;
    padding: 0;
  }

  .setting-group:not(.switch-row-card) > .switch-card-text {
    margin-bottom: 8px;
  }

  .settings-section > .setting-group {
    padding: 0;
    background: transparent;
  }

  .note-controls {
    display: flex;
    flex-wrap: wrap;
    gap: 18px 24px;
  }

  .note-control {
    flex: 1;
    min-width: 180px;
  }

  .note-control > .switch-card-text {
    margin-bottom: 8px;
  }

  .group-label {
    display: block;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-primary);
    margin-bottom: 6px;
  }

  .setting-input {
    box-sizing: border-box;
    width: 100%;
    min-width: 0;
    height: 30px;
    padding: 5px 8px;
    border: 0;
    border-radius: 4px;
    background: var(--control-fill);
    color: var(--text-primary);
    font: inherit;
    font-size: 12px;
  }

  .setting-input:focus {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }

  .setting-input::placeholder {
    color: var(--text-secondary);
  }

  .merge-setting-control {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
  }

  .tolerance-field { display: flex; align-items: center; gap: 8px; }

  .tolerance-input-row {
    display: flex;
    align-items: center;
    gap: 0;
  }

  .tolerance-label {
    font-size: 10.5px;
    color: var(--text-secondary);
    line-height: 1;
  }

  .tolerance-input {
    box-sizing: border-box;
    width: 76px;
    height: 28px;
    padding: 6px 10px;
    border: none;
    border-radius: var(--radius-sm);
    background: var(--bg-tertiary);
    color: var(--text-primary);
    font: inherit;
    font-size: 13px;
    text-align: center;
  }

  .tolerance-input:hover:enabled,
  .tolerance-input:focus {
    background: var(--control-fill-hover);
  }

  .tolerance-input:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .tolerance-unit {
    color: var(--text-tertiary);
    font-size: 11px;
    margin-left: 5px;
  }

  .tolerance-input:disabled {
    opacity: 0.45;
  }

  .switch-row-card {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .switch-card-text {
    flex: 1;
    min-width: 0;
  }

  .switch-card-title {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .switch-card-desc {
    font-size: 10.5px;
    color: var(--text-tertiary);
    margin-top: 2px;
  }

  .empty-hint {
    padding: 24px 0;
    text-align: center;
    font-size: 12px;
    color: var(--text-tertiary);
    font-style: italic;
  }

  .markers-sidebar-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 4px;
    padding: 10px;
    background: var(--bg-card);
    border: none;
    border-radius: var(--radius-md, 8px);
  }

  .markers-sidebar-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .markers-sidebar-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .marker-sidebar-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 8px;
    border-radius: var(--radius-sm, 6px);
    background: var(--bg-surface-elevated, rgba(255, 255, 255, 0.04));
    border: 1px solid transparent;
    cursor: pointer;
    transition: background 0.15s ease, border-color 0.15s ease;
  }

  .marker-sidebar-item:hover {
    background: var(--bg-surface-hover, rgba(255, 255, 255, 0.08));
  }

  .marker-sidebar-item.is-active {
    background: var(--accent-subtle, rgba(29, 185, 84, 0.15));
    border-color: var(--accent-color, var(--accent, #1DB954));
  }

  .marker-item-info {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: none;
    background: transparent;
    cursor: pointer;
    padding: 2px 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 1px;
    text-align: left;
  }

  .marker-item-info:focus,
  .marker-item-info:focus-visible {
    outline: none;
  }

  .marker-item-label {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-primary);
    line-height: 1.25;
  }

  .marker-item-time {
    color: var(--text-tertiary);
    font-size: 10.5px;
    font-variant-numeric: tabular-nums;
    line-height: 1.2;
  }

  .marker-item-actions {
    display: flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
  }

  .marker-action-btn {
    width: 24px;
    height: 24px;
    border-radius: 3px;
    background: transparent;
    border: none;
    box-shadow: none;
    color: var(--text-primary);
    opacity: 0.4;
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    transition: opacity var(--transition-normal, 0.22s cubic-bezier(0, 0, 0.2, 1)),
                color var(--transition-fast, 0.16s ease);
  }

  .marker-action-btn:hover {
    background: transparent;
    opacity: 1;
  }

  .marker-action-btn:active {
    background: transparent;
    opacity: 0.75;
  }

  .marker-action-btn:focus,
  .marker-action-btn:focus-visible {
    outline: none;
  }

  .marker-action-btn.marker-go-btn:hover {
    color: var(--accent-color, var(--accent, #1DB954));
  }

  .marker-action-btn.marker-delete-btn:hover {
    color: var(--color-danger, #ef4444);
  }

  .sidebar-no-markers {
    font-size: 11px;
    color: var(--text-tertiary);
    font-style: italic;
    padding: 4px 0;
  }
</style>
