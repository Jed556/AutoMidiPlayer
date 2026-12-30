<script lang="ts">
  import { uiStore } from '../state/uiStore.svelte';
  import { playbackStore } from '../state/playbackStore.svelte';
  import { t } from '../i18n';
  import PianoRoll from '../components/PianoRoll/PianoRoll.svelte';
  import RightSidebar from '../components/Sidebar/RightSidebar.svelte';
  import StudioPanels from '../components/Studio/StudioPanels.svelte';
  import { studioSource } from '../components/Studio/studioSource';
  import KeyPicker from '../components/Playback/KeyPicker.svelte';
  import Button from '../components/Common/Button.svelte';
  import GradientSweep from '../components/Common/GradientSweep.svelte';
  import FluentIcon from '../components/Icons/FluentIcon.svelte';
  import Dropdown from '../components/Common/Dropdown.svelte';
  import { gameStore } from '../state/gameStore.svelte';
  import { themeStore } from '../state/themeStore.svelte';
  import { settingsStore } from '../state/settingsStore.svelte';
  import { viewHotkeyTitle } from '../utils/inAppHotkeys';
  import { indexSongTracks } from '../components/Studio/studioNotes';
  import { createDisplayPitch, getDisplayTiming } from '../utils/noteDisplay';
  import OverflowText from '../components/Text/OverflowText.svelte';
  import { getKeyNoteName, formatSignedOffset } from '../utils/musicConstants';

  const displayModes = $derived([
    { value: 'Auto', label: t('studio.viewAuto'), description: t('studio.viewAutoDesc') },
    { value: 'Transpose', label: t('studio.viewTranspose'), description: t('studio.viewTransposeDesc') },
    { value: 'NoteModifiers', label: t('studio.viewNoteModifiers'), description: t('studio.viewNoteModifiersDesc') },
    { value: 'SongDefault', label: t('studio.viewSongDefault'), description: t('studio.viewSongDefaultDesc') },
  ]);
  const displayModeLabel = $derived.by(() => {
    const label = displayModes.find(option => option.value === uiStore.studio.displayMode)!.label;
    if (uiStore.studio.displayMode !== 'Auto' || !playbackStore.activeSong) return label;

    const { marker, offset } = playbackStore.currentKey;
    const followsTranspose = offset !== 0 || playbackStore.effectiveTransposeMode !== 'Ignore';
    const source = marker
      ? t('studio.viewMarkerSource', { time: formatMarkerTime(marker.timeMs) })
      : t(followsTranspose ? 'studio.viewTransposeSource' : 'studio.viewSongDefault');
    return t('studio.viewAutoStatus', {
      key: getKeyNoteName(offset), offset: offset === 0 ? '+0' : formatSignedOffset(offset), source,
    });
  });

  function formatMarkerTime(timeMs: number): string {
    const milliseconds = Math.max(0, Math.round(timeMs));
    const minutes = Math.floor(milliseconds / 60000);
    const seconds = Math.floor(milliseconds / 1000) % 60;
    return `${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}.${String(milliseconds % 1000).padStart(3, '0')}`;
  }
  const displayPitch = $derived(createDisplayPitch({
    mode: uiStore.studio.displayMode,
    keyOffset: playbackStore.effectiveKeyOffset,
    transpose: playbackStore.effectiveTransposeMode,
    markersEnabled: playbackStore.enableKeyChangeMarkers,
    markers: playbackStore.activeSong?.keyMarkers ?? [],
    playableNotes: gameStore.activeInstrument?.notes ?? [],
  }));
  const renderTracks = $derived(indexSongTracks(playbackStore.activeSong, themeStore.accentColor, displayPitch,
    getDisplayTiming(uiStore.studio.displayMode, {
      holdNotes: playbackStore.holdNotes,
      thresholdMs: playbackStore.tapThresholdMs,
      tapMs: settingsStore.settings.keyPressDelayMs,
      speed: playbackStore.enginePlaybackSpeed,
    }, playbackStore.isListenMode && playbackStore.synthMode === 'raw')));

  function getInitialRollAreaWidth(): number {
    if (typeof window === 'undefined') return 1200;
    const navWidth = uiStore.libraryWidth ?? 80;
    const sidebarWidth = uiStore.studioSidebarCollapsed ? 16 : 296;
    return Math.max(0, window.innerWidth - navWidth - sidebarWidth);
  }

  let rollAreaWidth = $state(getInitialRollAreaWidth());
  const showToolbarLabels = $derived(rollAreaWidth >= 900);
  let selectedTrackIndex = $state<number | null>(null);
  let hoveredTrackIndex = $state<number | null>(null);

  function handleAddOrSetOffset() {
    if (playbackStore.selectedMarker) {
      playbackStore.updateKeyMarker(playbackStore.selectedMarker.id, playbackStore.selectedKeyOffset);
    } else {
      playbackStore.addKeyMarker(playbackStore.currentTimeSeconds, playbackStore.selectedKeyOffset);
    }
  }
</script>

{#snippet toolbarLabel(label: string)}
  <span class="accessible-toolbar-label">{label}</span>
  <span aria-hidden="true" class="toolbar-label">
    <GradientSweep visible={showToolbarLabels} collapseMargin="left" marginAmount="6px" overflowVisibleOnComplete={false}>
      {label}
    </GradientSweep>
  </span>
{/snippet}

<div class="studio-view">
  <PianoRoll source={studioSource} active={uiStore.activeTab === 'studio'} {renderTracks}
    persistenceKey={`studio:${playbackStore.activeSong?.id ?? 'none'}`} bind:width={rollAreaWidth}
    bind:zoomX={uiStore.studio.zoomX} bind:zoomY={uiStore.studio.zoomY}
    bind:isLockedToPlayhead={uiStore.studio.isLockedToPlayhead}
    highlightedTrackIndex={hoveredTrackIndex ?? selectedTrackIndex}>
    {#snippet header()}
      <div class="studio-toolbar">
        <Dropdown
          options={displayModes}
          bind:value={uiStore.studio.displayMode}
          variant="ghost"
          title={t('studio.viewMode')}
          align="right"
        >
          <span class="view-mode-label">
            <OverflowText text={displayModeLabel} hoverTarget="button" showTooltip={false} />
          </span>
        </Dropdown>
      </div>
    {/snippet}

    {#snippet footer()}
      <div class="modulation-card">
        <div class="card-left-group">
          <span class="card-label">{t('studio.keyOffset') || 'Key Offset:'}</span>

          <div class="dropdown-wrapper">
            <KeyPicker
              bind:value={playbackStore.selectedKeyOffset}
              placement="top"
              variant="ghost"
              width="96px"
            />
          </div>

          <Button
            variant="ghost"
            class="responsive-toolbar-button"
            onclick={handleAddOrSetOffset}
            title={playbackStore.selectedMarker
              ? (t('studio.setMarkerTooltip') || "Update selected marker's key offset")
              : (t('studio.addMarkerTooltip') || `Add key offset marker at current playhead (${playbackStore.currentTimeSeconds.toFixed(1)}s)`)}
          >
            <FluentIcon name={playbackStore.selectedMarker ? 'Edit' : 'Add'} size={14} />
            {@render toolbarLabel(playbackStore.selectedMarker ? (t('studio.setMarker') || 'Set') : (t('studio.addMarker') || 'Add'))}
          </Button>

        </div>

        <div class="vertical-divider"></div>

        <div class="marker-actions">
          <Button
            variant="ghost"
            size="icon"
            icon="ChevronLeft"
            disabled={!playbackStore.activeSong?.keyMarkers?.length}
            onclick={() => playbackStore.navigateMarker('prev')}
            title={viewHotkeyTitle(settingsStore.settings, 'RollPreviousMarker', t('studio.prevMarkerTooltip'))}
          />
          <Button
            variant="ghost"
            size="icon"
            icon="ChevronRight"
            disabled={!playbackStore.activeSong?.keyMarkers?.length}
            onclick={() => playbackStore.navigateMarker('next')}
            title={viewHotkeyTitle(settingsStore.settings, 'RollNextMarker', t('studio.nextMarkerTooltip'))}
          />
          <Button
            variant="ghost"
            class="responsive-toolbar-button"
            colorMode="danger"
            disabled={!playbackStore.selectedMarkerId}
            onclick={() => playbackStore.deleteSelectedMarker()}
            title={viewHotkeyTitle(settingsStore.settings, 'RollDeleteMarker', t('studio.deleteMarkerTooltip'))}
          >
            <FluentIcon name="Delete" size={14} />
            {@render toolbarLabel(t('studio.deleteMarker'))}
          </Button>
          <Button
            variant="ghost"
            class="responsive-toolbar-button"
            disabled={!playbackStore.activeSong}
            onclick={() => playbackStore.autoDetectKeyChanges()}
            title={t('studio.scanKeysTooltip')}
          >
            <FluentIcon name="ScanDash" size={14} />
            {@render toolbarLabel(t('studio.scanKeys'))}
          </Button>
        </div>

        <div class="follow-markers">
          <Button
            variant="ghost"
            class="responsive-toolbar-button"
            active={playbackStore.enableKeyChangeMarkers}
            pressed={playbackStore.enableKeyChangeMarkers}
            disabled={!playbackStore.activeSong}
            title={t('studio.followKeyMarkers')}
            onclick={() => playbackStore.setKeyChangeMarkersEnabled(!playbackStore.enableKeyChangeMarkers)}
          >
            <FluentIcon name="Location" size={14} />
            {@render toolbarLabel(t('studio.followKeyMarkers'))}
          </Button>
        </div>
      </div>
    {/snippet}
  </PianoRoll>

  <RightSidebar label="Studio" collapsed={uiStore.studioSidebarCollapsed}
    ontoggle={() => uiStore.toggleStudioSidebar()} disabled={playbackStore.isChangingSongContext}>
    <StudioPanels bind:selectedTrackIndex bind:hoveredTrackIndex />
  </RightSidebar>
</div>

<style>
  .studio-toolbar {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    padding: 2px 10px;
    background: var(--bg-secondary);
    flex-shrink: 0;
  }

  .view-mode-label {
    min-width: 0;
    font-variant-numeric: tabular-nums;
  }

  .modulation-card :global(.responsive-toolbar-button) {
    gap: 0;
    padding: 0 8px;
    min-width: 32px;
  }

  .toolbar-label {
    display: inline-flex;
  }

  .accessible-toolbar-label {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .studio-view {
    display: flex;
    height: 100%;
    width: 100%;
    min-height: 0;
    overflow: hidden;
  }

  .modulation-card {
    height: 44px;
    box-sizing: border-box;
    flex-wrap: nowrap;
    background: var(--bg-secondary);
    border-top: none;
    display: flex;
    align-items: center;
    padding: 6px 10px;
    gap: 10px;
    user-select: none;
    z-index: 10;
    flex-shrink: 0;
    white-space: nowrap;
  }

  .card-left-group {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: nowrap;
    flex-shrink: 0;
  }

  .card-label {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
  }

  .dropdown-wrapper {
    flex-shrink: 0;
  }

  .vertical-divider {
    width: 1px;
    height: 16px;
    background: var(--divider-color, rgba(255, 255, 255, 0.08));
    margin: 0 2px;
    flex-shrink: 0;
  }

  .follow-markers {
    margin-left: auto;
    flex-shrink: 0;
  }

  .marker-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }
</style>
