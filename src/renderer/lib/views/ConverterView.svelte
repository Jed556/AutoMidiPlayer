<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { t } from '../i18n';
  import { converterStore as converter } from '../state/converterStore.svelte';
  import { uiStore } from '../state/uiStore.svelte';
  import { themeStore } from '../state/themeStore.svelte';
  import type { ConversionVersion, Draft } from '$shared/types/converter';
  import Button from '../components/Common/Button.svelte';
  import Dropdown from '../components/Common/Dropdown.svelte';
  import RightSidebar from '../components/Common/RightSidebar.svelte';
  import PianoRollCanvas from '../components/Studio/PianoRollCanvas.svelte';
  import TimelineScrubber from '../components/Studio/TimelineScrubber.svelte';
  import ComparisonWaveform from '../components/Converter/ComparisonWaveform.svelte';
  import Instruments from '../components/Converter/Instruments.svelte';
  import ModelMenu from '../components/Converter/ModelMenu.svelte';
  import SweepLabel from '../components/Converter/SweepLabel.svelte';
  import { ConverterRoll, instrumentName, modelSize, timeLabel } from '../components/Converter/presentation';

  const preview = converter.transport;
  const draft = $derived(converter.draft);
  const version = $derived(converter.version);
  const model = $derived(converter.selected);
  const operation = $derived(converter.operation);
  const sameRun = $derived(converter.operationMatchesSelection);
  const remote = $derived(version?.remote);
  const unfinished = $derived(!!version && !sameRun &&
    ['paused', 'pending', 'interrupted', 'unknown', 'incomplete'].includes(version.status));
  const remoteWaiting = $derived(unfinished && !!remote);
  const interrupted = $derived(unfinished && (remote
    ? remote.stop !== 'pending' && remote.uploaded && (version?.status === 'paused'
        ? remote.capabilities.pause : version?.status === 'interrupted' && remote.capabilities.resume)
    : version?.checkpoint?.canResume !== false));
  const manual = $derived(operation?.reason === 'manual');
  const busy = $derived(converter.changingJob || converter.checkingJobs || stage === 'cancelling' || stage === 'pausing');
  const canSwitch = $derived(!operation || (!!operation.versionId && !sameRun));
  const cannotRelease = $derived(operation?.canCancel === false && !(operation.canPause && operation.canResume));
  const missing = $derived(!!draft && !!converter.waveform?.linkError);

  // Mixer controls affect auditioning only. The whole result stays visible.
  const score = new ConverterRoll();
  const comparison = converter.comparison;
  const batch = $derived.by(() => {
    const tracks = score.render(converter.result, themeStore.accentColor, version?.id, converter.change);
    return { tracks, reveal: score.reveal };
  });
  const activeTracks = $derived(batch.tracks);
  const hasNotes = $derived(activeTracks.some(track => track.notes.length > 0));
  const renderTracks = $derived(comparison.tracks.length ? [...activeTracks, ...comparison.tracks] : activeTracks);
  const fitVersion = $derived(hasNotes ? version?.id : null);
  const fitComparison = $derived(!comparison.loading && comparison.tracks.length > 0);
  const stage = $derived(converter.operationStage);
  const restoreModel = $derived(interrupted ? converter.recoveryDownload : undefined);
  const resumeChoice = $derived(interrupted ? converter.recoveryModel : undefined);
  const needsLocal = $derived(interrupted && !!version?.model?.source.startsWith('local:'));
  const current = $derived(interrupted ? resumeChoice : model);
  const localIssue = $derived(current?.local && !current.local.available
    ? current.local.requiresApproval ? t('converter.approveProvider') : current.local.error || t('converter.offline')
    : needsLocal && !resumeChoice ? t('converter.originalModel') : '');
  const modelIssue = $derived(model?.local && !model.local.available
    ? t('converter.offline') : model?.published?.endpoint ? model.published.error
      : model?.local?.endpoint ? '' : converter.hardware?.warning);
  const issue = $derived(localIssue || (!interrupted && !model && /^(local|published):/.test(converter.selectedModel)
    ? t('converter.originalModel') : current?.published?.endpoint ? current.published.error
      : current?.local?.endpoint ? '' : converter.hardware?.warning));
  const remoteNotice = $derived.by(() => {
    if (!remote || !version || version.status === 'complete' || version.status === 'stopped') return '';
    if (remote.stop === 'pending') return t('converter.pendingStop');
    if (remote.stop === 'rejected') return t('converter.rejectedStop');
    if (version.status === 'expired') return t('converter.jobExpired');
    if (version.status === 'failed') return t('converter.jobFailed');
    if (version.status === 'incomplete') return t('converter.jobIncomplete');
    if (remoteWaiting) return t(version.status === 'paused' ? 'converter.remotePaused'
      : version.status === 'interrupted' ? 'converter.remoteInterrupted' : 'converter.statusUnknown');
    if (sameRun && !remote.capabilities.cancel) return t('converter.cannotCancelRemote');
    return '';
  });
  const download = $derived(!!model && !model.local && !model.published?.endpoint && !model.installed);
  const verifying = $derived((interrupted ? restoreModel : model)?.localCandidate && converter.checkingLocal);
  const openLabel = $derived(t(converter.importing ? 'converter.importing' : 'converter.open'));
  const canLocate = $derived(missing && (draft?.id !== operation?.draftId || converter.canPark));
  const alerts = $derived.by(() => {
    const messages = [
      canLocate && converter.error === converter.waveform?.linkError ? '' : converter.error,
      converter.warning, issue,
      remoteNotice && [remote?.provider, remoteNotice,
        remoteWaiting && !remote?.capabilities.cancel ? t('converter.cannotCancelRemote') : ''].filter(Boolean).join(' · '),
      unfinished && !remoteNotice && !interrupted ? t('converter.cannotResume') : '',
      version?.status === 'complete' && converter.result && !hasNotes ? t('converter.noNotes') : '',
    ];
    return [...new Set(messages.filter(Boolean))].join('\n\n');
  });
  const caption = $derived.by(() => {
    if (verifying) return t('converter.verifying');
    if (restoreModel) return t('converter.downloadContinue', {
      name: restoreModel.entry.name, size: modelSize(restoreModel.entry.bytes),
    });
    if (interrupted) return t('converter.continue');
    return model && download
      ? t('converter.downloadConvert', { size: modelSize(model.entry.bytes) }) : t('converter.convert');
  });
  const newVersion = $derived(model && download
    ? t('converter.newVersion') + ' · ' + t('converter.downloadConvert', { size: modelSize(model.entry.bytes) })
    : t('converter.newVersion'));
  const compactAction = $derived(rollWidth < (restoreModel ? 395 : 250));
  let rollWidth = $state(0);
  const collapsed = $derived(uiStore.converterSidebarCollapsed);
  const stackedControls = $derived(rollWidth <= 390);
  let instruments: ReturnType<typeof Instruments> | undefined = $state();
  let roll: ReturnType<typeof PianoRollCanvas> | undefined = $state();
  let zoomX = $state(66), zoomY = $state(12);
  let scrollX = $state(0), scrollY = $state(0);
  let hoverTime = $state<number | null>(null);
  let locked = $state(true);
  let playheadX = $state(0);
  let highlight = $state<number | null>(null);

  onMount(() => converter.enter());
  $effect.pre(() => uiStore.setConverterSidebarAvailable(!!draft));
  $effect(() => {
    if (highlight !== null && highlight >= renderTracks.length) highlight = null;
  });
  $effect(() => {
    // The timeline gains a row in the compact layout.
    stackedControls;
    fitComparison;
    if (fitVersion) void tick().then(() => roll?.fitKeyHeight());
  });

  async function discard(item: Draft) {
    const decision = await uiStore.showActionDialog({
      title: t('converter.discardTitle', { name: item.name }),
      body: t('converter.discardBody') + (item.versions.some(v => v.remote &&
        ['unknown', 'paused', 'pending', 'interrupted', 'incomplete'].includes(v.status)) ? ' ' + t('converter.forgetRemote') : ''), icon: 'Delete', iconColor: 'var(--status-error)',
      confirmButton: { variant: 'danger', text: t('converter.discard') },
      cancelButton: { variant: 'secondary', text: t('dialogs.cancel') },
    });
    if (decision === 'Confirmed') await converter.discard(item);
  }

  const draftOptions = $derived(converter.drafts.map(item => ({
    value: item.id, label: item.name, description: timeLabel(item.durationUs),
    actionIcon: item.id === operation?.draftId ? undefined : 'Delete',
    actionTitle: t('converter.discard'), onaction: () => void discard(item),
  })));

  async function removeVersion(item: Draft, result: ConversionVersion) {
    const choice = await uiStore.showActionDialog({
      title: t('converter.removeVersionTitle', { number: result.number }),
      body: t('converter.removeVersionBody') + (result.remote &&
        ['unknown', 'paused', 'pending', 'interrupted', 'incomplete'].includes(result.status) ? ' ' + t('converter.forgetRemote') : ''), icon: 'Delete', iconColor: 'var(--status-error)',
      confirmButton: { variant: 'danger', text: t('converter.removeVersion') },
      cancelButton: { variant: 'secondary', text: t('dialogs.cancel') },
    });
    if (choice === 'Confirmed') await converter.removeVersion(item.id, result.id);
  }

  const versionOptions = $derived(draft?.versions.map(v => {
    const active = operation?.versionId === v.id;
    const modelName = v.model ? v.name : t('converter.combined');
    const target = v.instruments.length ? v.instruments.map(instrumentName).join(', ') : t('converter.auto');
    const status = v.status === 'complete' ? t('converter.notes', { count: v.notes })
      : active ? converter.operationLabel : t('converter.' + v.status);
    return {
      value: v.id, label: `V${v.number} · ${modelName}`,
      description: [status, v.model ? target : '', v.device].filter(Boolean).join(' · '),
      actionIcon: active || converter.review.saving ? undefined : 'Delete',
      actionTitle: t('converter.removeVersion'), onaction: () => draft && void removeVersion(draft, v),
    };
  }).reverse() ?? []);

  function showSettings() {
    uiStore.requestedSettingsSection = 'section-midi-transcription';
    uiStore.activeTab = 'settings';
  }

  function run(fresh = false) {
    if (!draft || (!canSwitch && !(fresh && converter.canPark))) return;
    if (remoteWaiting && !interrupted && !fresh && version) {
      void converter.checkRemote({ kind: 'check', draftId: draft.id, versionId: version.id });
      return;
    }
    const resume = interrupted && !fresh;
    if (resume) {
      const provider = restoreModel ?? resumeChoice ?? model;
      if (provider) void converter.run(restoreModel ? 'downloadAndConvert' : 'convert', provider, version!);
    } else if (model) {
      void converter.run(download ? 'downloadAndConvert' : 'convert', model);
    }
  }
</script>

<div class="converter">
  <div class="roll-area" bind:clientWidth={rollWidth}>
    <header>
      {#if draft}
        <Button variant="ghost" icon="Folder" class="responsive-action" title={openLabel} ariaLabel={openLabel}
          disabled={!!converter.importing} onclick={() => converter.openAudio()}>
          <SweepLabel visible={rollWidth > 610} text={openLabel} />
        </Button>
        <div class="drafts">
          <Dropdown variant="ghost" portalMenu width="100%" title={draft.path} ariaLabel={t('converter.drafts')}
            options={draftOptions} value={draft.id}
            onchange={(id) => converter.select(converter.drafts.find(d => d.id === id) ?? null)} />
        </div>
      {:else}
        <h2>{t('nav.converter')}</h2>
      {/if}
      {#if operation && (!sameRun || !converter.playerActive)}
        {@const status = [converter.operationLabel, converter.operationPercent].filter(Boolean).join(' ')}
        {#if !sameRun && converter.activeDraft}
          {@const target = converter.activeDraft}
          {@const versionId = operation.versionId}
          {@const active = target.versions.find(v => v.id === versionId)}
          {@const back = t('converter.active', { name: target.id === draft?.id && active ? 'V' + active.number : target.name })}
          <Button variant="ghost" icon="ArrowLeft" class="return-draft" size="sm" ariaLabel={back} title={back + ' · ' + status}
            onclick={() => converter.select(target, versionId ?? undefined)}>
            {converter.operationPercent || converter.operationLabel}
          </Button>
        {:else}
          <span class="background-job" role="status" title={status}>{status}</span>
        {/if}
      {/if}
      {#if canLocate}
        <Button variant="ghost" size="icon" icon="Folder" colorMode="warning" ariaLabel={t('converter.locate')}
          title={t('converter.locate') + ' · ' + converter.waveform?.linkError} onclick={() => converter.locate()} />
      {/if}
      {#if alerts}
        <Button variant="ghost" size="icon" icon="Warning" colorMode="warning" title={alerts} ariaLabel={alerts}
          onclick={() => uiStore.showActionDialog({
            title: t('nav.converter'), icon: 'Warning', body: alerts,
            subtitle: remoteNotice ? remote?.endpoint : undefined,
          })} />
      {/if}
      {#if collapsed && hasNotes}
        <Button variant="ghost" icon="Layer" size="sm" class="responsive-action" title={t('converter.reviewTracks')}
          ariaLabel={t('converter.reviewTracks')} onclick={() => {
            instruments?.showTracks();
            uiStore.setConverterSidebarCollapsed(false);
          }}>
          <SweepLabel visible={!stackedControls} text={t('studio.tracks')} anchor="left" />
          <span class="track-count">{renderTracks.length}</span>
        </Button>
      {/if}
      <Button variant="ghost" icon="Settings" size="icon" title={t('converter.settings')}
        ariaLabel={t('converter.settings')} onclick={showSettings} />
    </header>

    {#if draft}
      <ComparisonWaveform {scrollX} {zoomX} {playheadX} noteReveal={batch.reveal} />
      {#key draft.id}
        <PianoRollCanvas {preview} {renderTracks} bind:this={roll} persistenceKey={`converter:${draft.id}`}
          bind:zoomX bind:zoomY bind:scrollX bind:scrollY bind:hoverTime bind:isLockedToPlayhead={locked}
          onPlayheadPosition={x => playheadX = x}
          highlightedTrackIndex={highlight} />
        <TimelineScrubber {preview} {renderTracks} {scrollX} {zoomX} bind:zoomY
          viewportWidth={Math.max(100, rollWidth - 58)}
          onScroll={value => { roll?.cancelZoomAnimations(); scrollX = value; }}
          onZoomChange={z => roll?.zoomToX(z)}
          onZoomInX={() => roll?.zoomInX()} onZoomOutX={() => roll?.zoomOutX()} onResetZoomX={() => roll?.resetZoomX()}
          onZoomInY={() => roll?.zoomInY()} onZoomOutY={() => roll?.zoomOutY()} onFitNotes={() => roll?.fitKeyHeight()}
          bind:hoverTime bind:isLockedToPlayhead={locked} />
      {/key}
    {:else}
      <div class="empty">
        <svg class="audio-mark" viewBox="0 0 218 68" fill="currentColor" aria-hidden="true">
          {#each [6,12,22,13,34,48,26,16,39,54,30,20,32,18,9,17,27,11,5] as h, i}
            <rect x={4 + i * 5} y={34 - h / 2} width="3" height={h} rx="1.5" opacity={.46 + h / 110} />
          {/each}
          <path d="m103 29 5 5-5 5m6-10 5 5-5 5" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" opacity=".55"/>
          {#each [[125,39,20],[147,31,29],[147,47,38],[178,23,17],[197,15,15],[187,39,25]] as bar, i}
            <rect x={bar[0]} y={bar[1]} width={bar[2]} height="6" rx="1.8" opacity={i === 2 || i === 5 ? .48 : .94} />
          {/each}
        </svg>
        <h1>{t(converter.importing ? 'converter.importing' : 'converter.empty')}</h1>
        <p>{t('converter.emptyHint')}</p>
        <Button icon="MusicNote2" variant="ghost" colorMode="accent" disabled={!!converter.importing} onclick={() => converter.openAudio()}>
          {t('converter.open')}
        </Button>
        <small>{t('converter.formats')}</small>
      </div>
    {/if}

    <footer>
      <ModelMenu {rollWidth} />
      {#if draft?.versions.length && version}
        <div class="versions">
          <Dropdown variant="ghost" portalMenu placement="top" width="100%"
            title={t('converter.version', { number: version.number })} ariaLabel={t('converter.versions')}
            value={version.id} options={versionOptions}
            onchange={(id) => converter.select(draft, id)}>
            <span class="version-label">V{version.number}<SweepLabel visible={!stackedControls} gap={3}
              text={'· ' + (version.model ? version.name : t('converter.combined'))} /></span>
          </Dropdown>
        </div>
      {/if}
      <div class="job-buttons">
        {#if remoteWaiting && !operation && remote?.capabilities.cancel && remote.stop !== 'pending'}
          <Button size="icon" variant="ghost" colorMode="danger" icon="Stop" disabled={busy}
            title={t('converter.stop')} ariaLabel={t('converter.stop')}
            onclick={() => draft && version && converter.stopRemote(draft, version)} />
        {/if}
        {#if (canSwitch && (interrupted || remoteWaiting)) || (sameRun && converter.canPark)}
          <Button size="icon" icon="Add" variant="ghost" title={newVersion} ariaLabel={newVersion}
            disabled={busy || !preview.originalAvailable || !model || !!modelIssue ||
              !!converter.importing || converter.needsTarget} onclick={() => run(true)} />
        {/if}
        {#if operation && !canSwitch}
          {#if operation.draftId && operation.versionId && stage !== 'starting' && stage !== 'downloading'}
            {#if operation.canCancel !== false}
              <Button size="icon" variant="ghost" colorMode="danger" icon="Stop"
                title={t('converter.stopConversion')} ariaLabel={t('converter.stopConversion')}
                disabled={!operation.attempt || converter.changingJob || stage === 'cancelling' || stage === 'checking'}
                onclick={() => converter.control('stop')} />
            {/if}
            {#if operation.canPause}
              {@const action = manual ? t('converter.continue') : t('converter.pause')}
              <Button class="responsive-action" variant="ghost" colorMode="accent"
                icon={manual ? 'Play' : 'Pause'} title={action} ariaLabel={action}
                disabled={busy || !operation.attempt} onclick={() => converter.control(manual ? 'continue' : 'pause')}>
                <SweepLabel visible={rollWidth >= 250} text={action} anchor="left" />
              </Button>
            {/if}
          {:else if operation.stage !== 'deleting'}
            <Button size="sm" variant="ghost" icon="Dismiss" disabled={!operation.attempt ||
              (stage !== 'starting' && stage !== 'downloading' && !(stage === 'paused' && !operation.versionId))}
              onclick={() => converter.cancel()}>{t('converter.cancel')}</Button>
          {/if}
        {:else if draft && remoteWaiting && !interrupted}
          <Button variant="ghost" colorMode="accent" icon="ArrowSync" disabled={busy || !!operation}
            title={t('converter.checkJob')} ariaLabel={t('converter.checkJob')}
            class="responsive-action" onclick={() => run()}>
            <SweepLabel visible={!compactAction} text={t('converter.checkJob')} anchor="left" />
          </Button>
        {:else if draft}
          <Button variant="ghost" colorMode="accent" icon={restoreModel ? 'ArrowDownload' : interrupted ? 'Play' : download ? 'ArrowDownload' : 'ArrowSync'}
            class="responsive-action" title={caption} ariaLabel={caption}
            disabled={busy || cannotRelease || (!preview.originalAvailable && !(remoteWaiting && interrupted)) || !(current ?? model) || !!issue || !!converter.importing ||
              verifying || (!interrupted && converter.needsTarget)} onclick={() => run()}>
            <SweepLabel visible={!compactAction} text={caption} anchor="left" />
          </Button>
        {/if}
      </div>
    </footer>
  </div>

  <RightSidebar available={!!draft} {collapsed} ontoggle={() => uiStore.setConverterSidebarCollapsed(!collapsed)} label={t('converter.targets')}>
    {#if draft}<Instruments bind:this={instruments} tracks={activeTracks} {hasNotes} bind:highlight />{/if}
  </RightSidebar>
</div>

<style>
  .converter { display: flex; height: 100%; width: 100%; min-height: 0; overflow: hidden; }
  .roll-area { display: flex; flex-direction: column; flex: 1; min-width: 0; min-height: 0;
    overflow: hidden; position: relative; height: 100%; border-radius: var(--radius-md, 8px);
    background: var(--surface-color); container: converter-roll / inline-size; }
  header, footer { display: flex; flex-shrink: 0; align-items: center; background: var(--bg-secondary);
    padding: 6px 10px; gap: 6px; min-height: 44px; box-sizing: border-box; }
  h2 { font-weight: 600; font-size: 14px; margin: 0 auto 0 5px; }
  .drafts, .versions { display: flex; align-items: center; }
  .drafts { flex: 1; min-width: 0; max-width: 390px; margin-right: auto; }
  .versions { flex: none; min-width: 0; max-width: min(145px, 25%); }
  .versions :global(.fluent-dropdown.variant-ghost .dropdown-trigger) { min-height: 32px; }
  .version-label { display: inline-flex; align-items: center; min-width: 0; white-space: nowrap; }
  .roll-area :global(.fluent-btn.responsive-action) { gap: 0; min-width: 32px; padding: 0 9px; }
  .track-count { margin-left: 6px; }
  .empty { display: flex; flex: 1; min-height: 0; flex-direction: column; align-items: center;
    justify-content: center; text-align: center; padding: 12px 20px; gap: 10px; }
  .audio-mark { width: 218px; height: 68px; color: var(--accent); margin-bottom: 8px; }
  h1 { font-size: 22px; font-weight: 600; margin: 0; letter-spacing: -.025em; }
  .empty p { color: var(--text-secondary); font-size: 13px; line-height: 1.55; margin: 0 0 10px; max-width: 360px; }
  small { font-size: 11px; color: var(--text-secondary); line-height: 1.4; }
  .empty small { margin-top: 4px; }
  .job-buttons { display: flex; align-items: center; gap: 4px; margin-left: auto; }
  .background-job, header :global(.return-draft) { max-width: 40%; overflow: hidden; text-overflow: ellipsis;
    white-space: nowrap; font-size: 12px; font-variant-numeric: tabular-nums; color: var(--text-secondary); }
  @container converter-roll (max-width: 430px) { footer { flex-wrap: wrap; } }
  @container converter-roll (max-width: 390px) {
    header { padding-inline: 5px; gap: 4px; }
    .roll-area :global(.scrubber-bar) { flex-wrap: wrap; height: auto; gap: 2px; padding-top: 5px; }
    .roll-area :global(.scrubber-bar .canvas-wrap) { flex-basis: 100%; height: 24px; }
    .roll-area :global(.zoom-controls-wrapper) { flex: 1; justify-content: center; gap: 3px; }
  }
  @container converter-roll (max-width: 225px) {
    .roll-area :global(.zoom-controls-wrapper .tool-btn) { width: 20px; padding: 0; }
    .roll-area :global(.zoom-group) { gap: 0; }
  }
  @media (max-height: 610px) { .audio-mark { width: 165px; height: 52px; } .empty { gap: 6px; } }
</style>
