<script lang="ts">
  import { untrack } from 'svelte';
  import { Tween, prefersReducedMotion } from 'svelte/motion';
  import { cubicOut } from 'svelte/easing';
  import { fromAction } from 'svelte/attachments';
  import { animationStore } from '../state/animationStore.svelte';
  import ViewEmptyState from '../components/Common/ViewEmptyState.svelte';
  import { playbackStore } from '../state/playbackStore.svelte';
  import { gameStore } from '../state/gameStore.svelte';
  import { settingsStore } from '../state/settingsStore.svelte';
  import { matchViewHotkey, viewHotkeyTitle } from '../utils/inAppHotkeys';
  import { notificationCenter } from '../ui/notificationCenter.svelte';
  import { uiStore } from '../state/uiStore.svelte';
  import { t } from '../i18n';
  import { instrumentKeyPairs } from '../../../shared/utils/instrumentLayout';
  import { createDisplayPitch } from '../utils/noteDisplay';
  import { DEFAULT_SHEET_DELIMITER, generatePianoSheetParts, createSheetPlaybackIndex } from '../utils/pianoSheet';
  import PianoSheetOutput from '../components/Sheet/PianoSheetOutput.svelte';
  import { SheetStrikeTracker } from '../utils/sheetGlow';
  import { sheetToolbarLayout, sheetToolbarPositions } from '../utils/sheetToolbar';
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

  function handleSheetKey(event: KeyboardEvent) {
    if (uiStore.activeTab !== 'sheet' || !playbackStore.activeSong || uiStore.activeDialog ||
        uiStore.gameSelectorOpen || settingsStore.hotkeysSuspended || !settingsStore.settings.inAppHotkeysEnabled) return;
    switch (matchViewHotkey(event, settingsStore.settings.sheetHotkeys)) {
      case 'SheetZoomIn': adjustZoom(1); break;
      case 'SheetZoomOut': adjustZoom(-1); break;
      case 'SheetFitWidth': fitWidth(); break;
      default: return;
    }
    event.preventDefault();
  }

  let isCopied = $state(false);
  const layoutOptions = $derived(gameStore.getInstrumentLayouts(gameStore.activeInstrument).map(layout => ({
    value: layout.id,
    label: layout.name,
  })));
  const layoutPlaceholder = $derived(gameStore.isLayoutMissing ? 'Missing Layout' : 'No Layouts');

  let layoutWidth = $state(0);
  let toolbarWidth = $state(0);
  let formatWidth = $state(0);
  let splitWidth = $state(0);
  let legendWidth = $state(0);
  let resetWidth = $state(0);
  const toolbar = $derived(sheetToolbarLayout(toolbarWidth, formatWidth, splitWidth, Math.max(legendWidth, resetWidth)));
  const wrap = new Tween(0, { easing: cubicOut });
  const positions = $derived(sheetToolbarPositions(toolbarWidth, formatWidth, toolbar.fullWidth, wrap.current));
  let ready = $state(false);

  $effect.pre(() => {
    const target = Number(toolbar.wrapped);
    // Apply the first measured layout before enabling either the sweep or the wrap.
    if (!ready) {
      if (!toolbarWidth || !formatWidth || !layoutWidth || !splitWidth || !legendWidth || !resetWidth) return;
      void wrap.set(target, { duration: 0 });
      const frame = requestAnimationFrame(() => ready = true);
      return () => cancelAnimationFrame(frame);
    }
    const duration = motionDuration;
    untrack(() => {
      if (wrap.target !== target || !duration) void wrap.set(target, { duration });
    });
  });

  function mirrorControls(node: HTMLElement) {
    const controls = node.previousElementSibling;
    if (controls) node.replaceChildren(...Array.from(controls.children, child => child.cloneNode(true)));
  }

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

<svelte:window onkeydown={handleSheetKey} />

<div class="piano-sheet-view">
  <div class={['top-controls-wrap', { ready }]} bind:clientWidth={toolbarWidth}
    style:--wrap={wrap.current} style:--expansion={cubicOut(wrap.current)}>
    <div class="format-controls divided" bind:offsetWidth={formatWidth}>
      <label class="control-field">
        <span class="control-label">{t('sheet.delimiter')}</span>
        <input
          type="text"
          bind:value={delimiter}
          class="delimiter-input"
          maxlength="4"
        />
      </label>
      <div class="control-field layout-field" role="group" aria-label={t('sheet.layout')}
        style:width={layoutWidth ? layoutWidth + 'px' : 'auto'}>
        <span class="control-label">
          {t('sheet.layout')}
          <span class="layout-measure" aria-hidden="true" bind:clientWidth={layoutWidth}>
            {gameStore.activeLayout?.name ?? layoutPlaceholder}
          </span>
        </span>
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

    <div class={['step-window', { compact: toolbar.compact }]}>
      <div class={['step-controls-row', { lower: positions.onLowerRow }]}
        style:transform={`translateX(${positions.onLowerRow ? positions.lower : positions.upper}px)`}>
        <div class="split-size-group divided" bind:offsetWidth={splitWidth}
          role="group" aria-label={t('sheet.splitSize')} title={t('sheet.splitSizeTooltip')}>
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

        <div class="actions-stack">
          <Button variant="ghost" size="sm" onclick={showLegend} class="sheet-action-btn"
            ariaLabel={t('sheet.legend')} title={t('sheet.legend')}>
            <FluentIcon name="Info" size={15} />
            <span class="action-label" style:--label-width={legendWidth + 'px'}>
              <span bind:offsetWidth={legendWidth}>{t('sheet.legend')}</span>
            </span>
          </Button>

          <Button variant="ghost" size="sm" colorMode="danger" onclick={resetDefaults} class="sheet-action-btn"
            ariaLabel={t('sheet.resetDefaults')} title={t('sheet.resetDefaults')}>
            <FluentIcon name="ArrowClockwise" loading={isResetting} size={15} />
            <span class="action-label" style:--label-width={resetWidth + 'px'}>
              <span bind:offsetWidth={resetWidth}>{t('sheet.resetDefaults')}</span>
            </span>
          </Button>
        </div>
      </div>
      {#if wrap.current > 0 && wrap.current < 1}
        <div class={['step-controls-row', { lower: !positions.onLowerRow }]} inert aria-hidden="true" {@attach fromAction(mirrorControls)}
          style:transform={`translateX(${positions.onLowerRow ? positions.upper : positions.lower}px)`}></div>
      {/if}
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
            title={viewHotkeyTitle(settingsStore.settings, 'SheetFitWidth', t('sheet.fitWidth'))} onclick={fitWidth} />
          <Button variant="ghost" size="icon" icon="ZoomOut"
            title={viewHotkeyTitle(settingsStore.settings, 'SheetZoomOut', t('sheet.zoomOut'), t('sheet.zoomWheel'))}
            disabled={zoom.target <= minZoom} onclick={() => adjustZoom(-1)} />
          <span class="zoom-value">{Math.round(zoom.current)}%</span>
          <Button variant="ghost" size="icon" icon="ZoomIn"
            title={viewHotkeyTitle(settingsStore.settings, 'SheetZoomIn', t('sheet.zoomIn'), t('sheet.zoomWheel'))}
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
    --row-height: 56px;
    --row-pitch: calc(var(--row-height) + 14px);
    --divider-space: 41px;
    --delimiter-width: 50px;
    --format-gap: 12px;
    --ease: cubic-bezier(0.4, 0, 0.2, 1);
    position: relative;
    container-type: inline-size;
    flex-shrink: 0;
    padding-bottom: calc(var(--expansion) * var(--row-pitch));
  }

  .format-controls {
    display: flex;
    align-items: center;
    gap: var(--format-gap);
    width: max-content;
    max-width: calc(100% + var(--divider-space));
    min-height: var(--row-height);
  }

  .format-controls::after {
    opacity: calc(1 - var(--wrap));
  }

  .format-controls > label {
    flex: none;
  }

  .control-field {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }

  .layout-field {
    --layout-limit: calc(100cqi - var(--delimiter-width) - var(--format-gap));
    --trigger-space: calc(20px + 8px + 11px); /* Padding, gap and chevron. */
    transition: width var(--anim-duration) var(--ease);
  }

  .layout-measure {
    display: block;
    height: 0;
    overflow: hidden;
    visibility: hidden;
    width: max-content;
    white-space: nowrap;
    font-size: 12.5px;
    font-weight: normal;
    padding-right: calc(var(--trigger-space) + 3px);
    min-width: 70px;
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

  .divided {
    position: relative;
    padding-right: var(--divider-space);
  }

  .divided::after {
    content: '';
    position: absolute;
    right: 20px;
    width: 1px;
    height: 28px;
    background: var(--divider-color, rgba(255, 255, 255, 0.08));
  }

  .layout-field :global(.sheet-layout-dropdown .dropdown-trigger) {
    height: auto;
    min-height: 34px;
    padding-block: 7px;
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

  /* Wrap long custom names at the available row width, independently of
     the trigger's animated width. Leave room for its padding and chevron. */
  .layout-field :global(.dropdown-menu) {
    max-width: var(--layout-limit);
  }

  .layout-field :global(.trigger-label .track) {
    max-width: calc(var(--layout-limit) - var(--trigger-space));
  }

  .layout-field :global(.item-label .track) { width: auto; }
  .layout-field :global(.dropdown-item) { flex-shrink: 0; }
  .layout-field :global(.item-main) { flex: auto; }

  .layout-field :global(.content) {
    flex: 0 1 auto;
    min-width: 0;
    white-space: normal;
    overflow-wrap: anywhere;
  }

  .delimiter-input {
    width: var(--delimiter-width);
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

  .step-window {
    position: absolute;
    inset: -4px -18px;
    overflow: clip;
    pointer-events: none;
    mask-image: linear-gradient(to right, transparent, #000 18px, #000 calc(100% - 18px), transparent);
  }

  .step-controls-row {
    position: absolute;
    top: 4px;
    left: 18px;
    width: max-content;
    display: flex;
    align-items: center;
    pointer-events: auto;
  }

  .step-controls-row.lower {
    top: auto;
    bottom: 4px;
    opacity: clamp(0, (var(--wrap) - 0.35) * 3, 1);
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
    display: flex;
    align-items: flex-start;
    flex-direction: column;
    gap: 4px;
  }

  .actions-stack :global(.sheet-action-btn) {
    justify-content: flex-start;
    gap: 0;
    padding: 0 8px;
    height: 26px;
    font-size: 12px;
  }

  .action-label {
    width: var(--label-width);
    overflow: hidden;
    line-height: 1.4;
    --mask-left-btn: #000;
    mask-image: linear-gradient(to left, var(--mask-left-btn), #000 1ch);
    transition: width var(--anim-duration) var(--ease),
                --mask-left-btn var(--anim-duration) var(--ease),
                opacity calc(var(--anim-duration) * 0.85) var(--ease);
  }

  .action-label > span {
    display: block;
    width: max-content;
    padding: 0 1px 0 6px;
  }

  .compact .action-label {
    width: 0;
    opacity: 0;
    --mask-left-btn: transparent;
    transition-duration: var(--anim-duration), var(--anim-duration), calc(var(--anim-duration) * 0.45);
    transition-delay: 0s, 0s, calc(var(--anim-duration) * 0.55);
  }

  .top-controls-wrap:not(.ready) .layout-field,
  .top-controls-wrap:not(.ready) .action-label {
    transition: none;
  }

  @media (prefers-reduced-motion: reduce) {
    .layout-field, .action-label { transition: none; }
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
