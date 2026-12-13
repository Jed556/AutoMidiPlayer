<script lang="ts">
  import { Tween, prefersReducedMotion } from 'svelte/motion';
  import { cubicOut } from 'svelte/easing';
  import { animationStore } from '../state/animationStore.svelte';
  import ViewEmptyState from '../components/Common/ViewEmptyState.svelte';
  import { playbackStore } from '../state/playbackStore.svelte';
  import { gameStore } from '../state/gameStore.svelte';
  import { settingsStore } from '../state/settingsStore.svelte';
  import { notificationCenter } from '../ui/notificationCenter.svelte';
  import { uiStore } from '../state/uiStore.svelte';
  import { t } from '../i18n';
  import { instrumentKeyPairs } from '../../../shared/utils/instrumentLayout';
  import { createDisplayPitch } from '../components/Studio/studioDisplay';
  import { DEFAULT_SHEET_DELIMITER, generatePianoSheetParts, createSheetPlaybackIndex } from '../utils/pianoSheet';
  import PianoSheetOutput from '../components/Sheet/PianoSheetOutput.svelte';
  import { SheetStrikeTracker } from '../utils/sheetGlow';
  import FluentIcon from '../components/Icons/FluentIcon.svelte';
  import Button from '../components/Common/Button.svelte';
  import Dropdown from '../components/Common/Dropdown.svelte';
  import NumberBox from '../components/Common/NumberBox.svelte';

  let delimiter = $state(DEFAULT_SHEET_DELIMITER);
  let bars = $state(4);
  let beats = $state(4);
  let shorten = $state(1);
  const minZoom = 75;
  const maxZoom = 250;
  const zoom = new Tween(100, { easing: cubicOut });
  let followRow = $state(true);
  let output = $state<ReturnType<typeof PianoSheetOutput>>();
  const motionDuration = $derived(prefersReducedMotion.current ? 0 : animationStore.durationMs);

  function zoomTo(percent: number) {
    if (percent !== zoom.target) void zoom.set(percent, { duration: motionDuration });
  }

  function fitWidth() {
    const percent = output?.fitWidthPercent();
    if (percent !== undefined) zoomTo(Math.min(maxZoom, percent));
  }

  function adjustZoom(direction: number) {
    zoomTo(Math.max(minZoom, Math.min(maxZoom, zoom.target + direction * 25)));
  }

  let isCopied = $state(false);
  const layoutOptions = $derived(gameStore.getInstrumentLayouts(gameStore.activeInstrument).map(layout => ({
    value: layout.id,
    label: layout.name,
  })));
  const layoutPlaceholder = $derived(gameStore.isLayoutMissing ? 'Missing Layout' : 'No Layouts');
  const pitchToKey = $derived(new Map(instrumentKeyPairs(gameStore.activeInstrument, gameStore.activeLayout)));

  const displayPitch = $derived(createDisplayPitch({
    mode: 'Auto',
    keyOffset: playbackStore.effectiveKeyOffset,
    transpose: playbackStore.effectiveTransposeMode,
    markersEnabled: playbackStore.enableKeyChangeMarkers,
    markers: playbackStore.activeSong?.keyMarkers ?? [],
    playableNotes: [...pitchToKey.keys()],
  }));
  const rawPlayback = $derived(playbackStore.isListenMode && playbackStore.synthMode === 'raw');
  const sheetParts = $derived(generatePianoSheetParts(playbackStore.activeSong, {
    delimiter, bars, beats, shorten, pitchToKey, displayPitch,
    layoutName: gameStore.activeLayout?.name ?? layoutPlaceholder,
    rawPlayback,
    timing: rawPlayback ? undefined : {
      holdNotes: playbackStore.holdNotes,
      thresholdMs: playbackStore.tapThresholdMs,
      tapMs: settingsStore.settings.keyPressDelayMs,
      speed: playbackStore.enginePlaybackSpeed,
    },
  }));
  const generatedSheet = $derived(sheetParts.map(part => part.text).join(''));
  const playbackIndex = $derived(createSheetPlaybackIndex(sheetParts));
  const playing = $derived(playbackStore.isPlaying && !playbackStore.isScrubbing);
  const activeParts = $derived(playbackIndex.activeParts(
    playbackStore.currentTimeSeconds * 1000,
    playbackStore.activeNotes,
    playing,
  ));
  const strikeTracker = new SheetStrikeTracker();
  let strikeParts = $state.raw(new Set<number>());
  let glowResetKey = $state.raw({});
  $effect(() => {
    const strikes = strikeTracker.update(playbackIndex, playbackStore.currentTimeSeconds * 1000,
      playing, playbackStore.enginePlaybackSpeed);
    if (!strikes) return;
    strikeParts = strikes.parts;
    if (strikes.reset) glowResetKey = {};
  });
  async function copySheet() {
    if (!generatedSheet) return;
    try {
      await navigator.clipboard.writeText(generatedSheet);
      isCopied = true;
      notificationCenter.success(t('sheet.copiedToastTitle'), t('sheet.copiedToastMsg'));
      setTimeout(() => isCopied = false, 2000);
    } catch {
      notificationCenter.error(t('sheet.copyFailedTitle'), t('sheet.copyFailedMsg'));
    }
  }

  let isResetting = $state(false);

  function resetDefaults() {
    isResetting = true;
    delimiter = DEFAULT_SHEET_DELIMITER;
    bars = 4;
    beats = 4;
    shorten = 1;
    zoomTo(100);
    followRow = true;
    notificationCenter.info(t('sheet.resetDefaultsToastTitle'), t('sheet.resetDefaultsToastMsg'));
    setTimeout(() => {
      isResetting = false;
    }, 100);
  }

  function showLegend() {
    uiStore.openDialog('sheetLegend', { delimiter });
  }
</script>

<div class="piano-sheet-view">
  <div class="top-controls-wrap">
    <div class="format-controls">
      <label class="control-field">
        <span class="control-label">{t('sheet.delimiter')}</span>
        <input
          type="text"
          bind:value={delimiter}
          class="delimiter-input"
          maxlength="4"
        />
      </label>
      <div class="control-field layout-field" role="group" aria-label={t('sheet.layout')}>
        <span class="control-label">{t('sheet.layout')}</span>
        <Dropdown
          value={gameStore.activeLayout?.id ?? ''}
          options={layoutOptions}
          placeholder={layoutPlaceholder}
          tooltipText={gameStore.layoutDeletionTooltip}
          disabled={layoutOptions.length === 0}
          onchange={(id) => gameStore.syncActiveInstrumentMapping(undefined, id)}
          class="sheet-layout-dropdown"
          width="100%"
        />
      </div>
    </div>

    <div class="vertical-divider" aria-hidden="true"></div>

    <div class="step-controls-row">
      <div class="split-size-group" role="group" aria-label={t('sheet.splitSize')} title={t('sheet.splitSizeTooltip')}>
        <span class="split-size-label" aria-hidden="true">{t('sheet.splitSize')}</span>
        <div class="split-size-inputs">
          <div class="control-field number-field">
            <span class="control-label">{t('sheet.bars')}</span>
            <NumberBox min={1} max={32} bind:value={bars} label={t('sheet.bars')} />
          </div>
          <div class="control-field number-field">
            <span class="control-label">{t('sheet.beats')}</span>
            <NumberBox min={1} max={16} bind:value={beats} label={t('sheet.beats')} />
          </div>
          <div class="control-field number-field" title={t('sheet.shortenTooltip')}>
            <span class="control-label">{t('sheet.shortenEvery')}</span>
            <NumberBox min={1} max={16} bind:value={shorten} label={t('sheet.shortenEvery')} />
          </div>
        </div>
      </div>

      <div class="vertical-divider" aria-hidden="true"></div>

      <div class="actions-stack">
        <Button variant="ghost" size="sm" onclick={showLegend} class="sheet-action-btn"
          ariaLabel={t('sheet.legend')} title={t('sheet.legend')}>
          <FluentIcon name="Info" size={15} />
          <span class="action-label">{t('sheet.legend')}</span>
        </Button>

        <Button variant="ghost" size="sm" colorMode="danger" onclick={resetDefaults} class="sheet-action-btn"
          ariaLabel={t('sheet.resetDefaults')} title={t('sheet.resetDefaults')}>
          <FluentIcon name="ArrowClockwise" loading={isResetting} size={15} />
          <span class="action-label">{t('sheet.resetDefaults')}</span>
        </Button>
      </div>
    </div>
  </div>

  <div class="sheet-editor-box">
    {#if playbackStore.activeSong}
      <div class="editor-header">
        <span class="sheet-title">{t('sheet.sheetTitle', { title: playbackStore.activeSong.title })}</span>
        <div class="sheet-actions">
          <Button variant="ghost" size="icon" icon={followRow ? 'LockClosed' : 'LockOpen'}
            active={followRow} pressed={followRow} colorMode={followRow ? 'accent' : 'default'}
            title={t('sheet.followRow')} onclick={() => followRow = !followRow} />
          <Button variant="ghost" size="icon" icon="ArrowBidirectionalLeftRight"
            title={t('sheet.fitWidth')} onclick={fitWidth} />
          <Button variant="ghost" size="icon" icon="ZoomOut" title={t('sheet.zoomOut')}
            disabled={zoom.target <= minZoom} onclick={() => adjustZoom(-1)} />
          <span class="zoom-value">{Math.round(zoom.current)}%</span>
          <Button variant="ghost" size="icon" icon="ZoomIn" title={t('sheet.zoomIn')}
            disabled={zoom.target >= maxZoom} onclick={() => adjustZoom(1)} />
          <Button variant="ghost" class="copy-btn" onclick={copySheet} title={t('sheet.copySheet')}>
            {#if isCopied}
              <FluentIcon name="Checkmark" size={14} />
              <span>{t('sheet.copied')}</span>
            {:else}
              <FluentIcon name="Copy" size={14} />
              <span>{t('sheet.copySheet')}</span>
            {/if}
          </Button>
        </div>
      </div>

      <PianoSheetOutput
        bind:this={output}
        fontSize={13 * zoom.current / 100}
        zooming={zoom.current !== zoom.target}
        followedPart={followRow && playing ? playbackIndex.playheadPart(playbackStore.currentTimeSeconds * 1000) : null}
        {motionDuration}
        onManualScroll={() => { if (playing) followRow = false; }}
        onZoom={adjustZoom}
        parts={sheetParts}
        {activeParts}
        {strikeParts}
        {playing}
        resetKey={glowResetKey}
        speed={playbackStore.enginePlaybackSpeed}
        label={t('sheet.sheetTitle', { title: playbackStore.activeSong.title })}
      />
    {:else}
      <ViewEmptyState icon="Document" title={t('tracks.noSongLoaded')} description={t('sheet.noSongToGenerate')} />
    {/if}
  </div>
</div>

<style>
  .piano-sheet-view {
    display: flex;
    flex-direction: column;
    height: 100%;
    width: 100%;
    padding: 14px 18px;
    overflow: hidden;
    user-select: none;
    gap: 12px;
  }

  .top-controls-wrap {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    column-gap: 18px;
    row-gap: 14px;
    flex-shrink: 0;
  }

  .format-controls {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
    max-width: 100%;
  }

  .control-field {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }

  .layout-field {
    width: 248px;
    min-width: 0;
  }

  .control-label {
    font-size: 11px;
    font-weight: 500;
    color: var(--text-secondary);
    white-space: nowrap;
    transition: color var(--transition-fast);
  }

  .control-field:focus-within > .control-label {
    color: var(--text-primary);
  }

  .vertical-divider {
    width: 1px;
    height: 28px;
    background: var(--divider-color, rgba(255, 255, 255, 0.08));
    margin: 0 2px;
    flex-shrink: 0;
  }

  .layout-field :global(.sheet-layout-dropdown .dropdown-trigger) {
    height: 34px;
    border-radius: 6px;
    border: none;
    outline: none;
    box-shadow: none;
    animation: none;
  }

  .layout-field :global(.sheet-layout-dropdown .dropdown-trigger:focus-visible),
  .layout-field :global(.sheet-layout-dropdown .dropdown-trigger.is-open) {
    background: var(--control-fill-hover);
  }

  .delimiter-input {
    width: 50px;
    height: 34px;
    padding: 0 8px;
    border-radius: 6px;
    background: var(--control-fill);
    border: none;
    color: var(--text-secondary);
    font-size: 13px;
    text-align: center;
    outline: none;
    font-family: inherit;
    transition: background var(--transition-fast);
  }

  .delimiter-input:hover, .delimiter-input:focus {
    background: var(--control-fill-hover);
  }

  .number-field {
    width: 70px;
  }

  .number-field :global(.number-box) {
    width: 100%;
    height: 34px;
    padding: 0 4px 0 10px;
    border-radius: 6px;
    background: var(--control-fill);
    border: none;
    box-shadow: none;
    animation: none;
  }

  .number-field :global(.number-box:hover),
  .number-field :global(.number-box:focus-within) {
    background: var(--control-fill-hover);
  }

  .number-field :global(.num-input) {
    width: 100%;
    min-width: 0;
    padding: 0;
    font-size: 13px;
    font-variant-numeric: tabular-nums;
  }

  .number-field :global(.steppers) {
    flex-shrink: 0;
  }

  .number-field :global(.stepper-btn:focus-visible) {
    outline: none;
    background: var(--control-fill-active);
    color: var(--text-primary);
  }

  .step-controls-row {
    display: flex;
    flex: 1 1 auto;
    align-items: center;
    flex-wrap: wrap;
    gap: 14px 18px;
    min-width: 0;
  }

  .split-size-group {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .split-size-label {
    writing-mode: vertical-rl;
    transform: rotate(180deg);
    font-size: 11px;
    font-weight: 500;
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .split-size-inputs {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .actions-stack {
    container: sheet-actions / inline-size;
    flex: 1 1 26px;
    min-width: 26px;
    display: flex;
    align-items: flex-start;
    flex-direction: column;
    gap: 4px;
  }

  .actions-stack :global(.sheet-action-btn) {
    justify-content: flex-start;
    padding: 0 8px;
    height: 26px;
    font-size: 12px;
  }

  @container sheet-actions (max-width: 108px) {
    .actions-stack :global(.sheet-action-btn) {
      width: 26px;
      padding: 0;
      justify-content: center;
    }

    .action-label {
      display: none;
    }
  }

  .sheet-editor-box {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    border-radius: 6px;
    background: var(--card-bg);
    overflow: hidden;
  }

  .editor-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 14px;
    background: var(--control-fill);
  }

  .sheet-title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .sheet-actions {
    display: flex;
    align-items: center;
    flex-shrink: 0;
    gap: 2px;
  }

  .zoom-value {
    min-width: 4ch;
    text-align: center;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    color: var(--text-secondary);
  }

  .editor-header :global(.copy-btn) {
    padding: 4px 10px;
    height: auto;
    font-size: 12px;
  }

</style>
