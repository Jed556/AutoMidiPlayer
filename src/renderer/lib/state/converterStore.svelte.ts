import type { DeepLink } from '$shared/types/ipc';
import type {
  AddonAction, Catalog, ConverterProgress, ConversionVersion, Draft, Hardware, ModelChoice, ModelRequest,
  RemoteAction, SaveDestination, TrackControls, Transcription, Waveform,
} from '$shared/types/converter';
import { api } from '../backend';
import { default as UploadConsent } from '../components/Converter/UploadConsent.svelte';
import { t } from '../i18n';
import { notificationCenter } from '../ui/notificationCenter.svelte';
import { AUDIO_EXTENSIONS, filterAudioPaths } from '../utils/midiImport';
import { formatBytes } from '../utils/versionUtils';
import { OriginalTransport } from './originalTransport.svelte';
import { ConverterReview, levelsFor } from './converterReview.svelte';
import { CombinePreview } from './combinePreview.svelte';
import { LiveNotes, type NoteChange } from './liveNotes';
import { settingsStore } from './settingsStore.svelte';
import { uiStore } from './uiStore.svelte';
import { conversionProtection } from './conversionProtection.js';
import { playbackStore } from './playbackStore.svelte';
import { discoveryPreviewStore } from './discoveryPreviewStore.svelte';

function report(error: unknown) {
  notificationCenter.error(t('nav.converter'), String(error));
}

function countdown(seconds: number) {
  return [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60]
    .map(part => String(part).padStart(2, '0')).join(':');
}

function percentage(fraction?: number) {
  return fraction && fraction > 0 ? Math.floor(fraction * 100) + '%' : '';
}

function transcriptionProgress(run: ConverterProgress | null, saved?: ConversionVersion | null) {
  const stage = run?.stage ?? saved?.status;
  if (!stage || stage === 'complete') return null;
  const fraction = run && (run.fraction > 0 || stage === 'downloading' || stage === 'uploading')
    ? run.fraction : saved?.checkpoint?.fraction ?? run?.fraction;
  const elapsedMs = run?.elapsedMs ?? saved?.elapsedMs ?? (run ? 0 : undefined);
  // Keep 100% on the active line until the saved version confirms completion.
  const short = ['verifying', 'loading', 'checking', 'uploading', 'pausing'].includes(stage);
  const key = stage === 'running' ? 'transcribing'
    : stage === 'interrupted' ? 'pending' : stage + (short ? 'Short' : '');
  return { fraction, elapsedMs, label: 'converter.' + key };
}

class ConverterStore {
  readonly transport = new OriginalTransport();
  readonly review = new ConverterReview();
  readonly comparison = new CombinePreview();
  readonly mixControls = $derived(this.comparison.expanded ? this.comparison.controls : this.review.controls);
  readonly hasSolo = $derived(this.mixControls.some(c => c.solo));
  readonly mixLevels = $derived(levelsFor(this.mixControls, this.hasSolo));
  drafts = $state.raw<Draft[]>([]);
  draft = $state.raw<Draft | null>(null);
  // The main button follows the page. The seekbar and song details follow audible playback.
  readonly mainPreview = $derived(uiStore.activeTab === 'converter' && this.draft ? this.transport : null);
  playerActive = $derived((!!this.mainPreview || this.transport.playRequested || this.transport.isScrubbing) && !!this.draft &&
    !playbackStore.isPlaying && !discoveryPreviewStore.isPlaying);
  waveform = $state.raw<Waveform | null>(null);
  result = $state.raw<Transcription | null>(null);
  version = $state.raw<ConversionVersion | null>(null);
  stream = $state.raw<LiveNotes | null>(null);
  change = $state.raw<NoteChange | null>(null);
  backgrounded = $state(false);
  readonly parts = $derived(this.version && this.version.status !== 'complete' ? this.result?.tracks.map((track, i) => ({
    id: this.version!.id + '-' + i, name: track.name, source: null,
  })) ?? [] : this.version?.parts ?? []);
  catalog = $state.raw<Catalog | null>(null);
  catalogError = $state('');
  readonly orderedModels = $derived.by(() => {
    const choices = this.catalog?.choices ?? [];
    const order = settingsStore.settings.midiTranscription.modelOrder;
    if (!order?.length) return choices;
    // New or rediscovered entries keep catalog order behind the saved ones.
    const rank = new Map(order.map((id, index) => [id, index]));
    return [...choices].sort((a, b) =>
      (rank.get(a.entry.id) ?? order.length) - (rank.get(b.entry.id) ?? order.length));
  });
  readonly publishedSources = $derived(new Map(this.catalog?.sources?.map(source => [source.source, source])));
  readonly hiddenModels = $derived(new Set(settingsStore.settings.midiTranscription.hiddenModels));
  readonly visibleModels = $derived(this.orderedModels.filter(model => !this.hiddenModels.has(model.entry.id)));
  hardware = $state.raw<Hardware | null>(null);
  selectedModel = $state('');
  selected = $derived(this.catalog?.choices.find(m => m.entry.id === this.selectedModel));
  readonly service = $derived(this.selected?.published?.endpoint ? this.selected.published
    : this.selected?.local?.endpoint ? this.selected.local : undefined);
  private nativeModel = $derived(this.service || this.selected?.needsWorker ? undefined
    : this.selected?.local ? this.selected.entry : this.selected?.installed?.model);
  private targetModel = $derived(this.nativeModel ?? this.selected?.entry);
  private runtimeTargets = $derived(!this.service && (!!this.nativeModel ||
    (!Array.isArray(this.targetModel?.instruments) && (this.targetModel?.engine ?? 'muscriptor.cpp') === 'muscriptor.cpp')));
  readonly targets = $derived.by(() => {
    const model = this.targetModel;
    if (!model || model.capabilities?.instrumentTargeting === false) return [];
    if (this.service) return this.service.instruments;
    // Installed engines report their own list, restricted by the installed
    // manifest. Before download only MuScriptor can use the bundled list.
    if (this.runtimeTargets) return this.hardware?.instruments ?? [];
    return Array.isArray(model.instruments) ? model.instruments : [];
  });
  readonly awaitingWorker = $derived(!this.service && !this.nativeModel && !this.runtimeTargets && this.targetModel?.instruments === 'all');
  readonly engineWarning = $derived(this.nativeModel ? this.hardware?.warning : undefined);
  readonly recoveryModel = $derived.by(() => {
    const saved = this.version?.model;
    if (!saved) return;
    const remote = this.version?.remote;
    if (remote && this.version) {
      // Continue is tied to the saved server job, even if the publisher now
      // advertises a different version. This entry never starts a new upload.
      return {
        entry: { id: saved.model, name: this.version.name, sha256: saved.sha256, revision: saved.revision,
          capabilities: remote.capabilities, bytes: 0, license: null },
        published: { source: saved.source, name: remote.provider, endpoint: remote.endpoint, version: saved.revision,
          retention: null, privacy: null, error: null, instruments: this.version.instruments },
        inUse: true,
      } satisfies ModelChoice;
    }
    return this.catalog?.choices.find(({ entry }) => entry.id === saved.model &&
      (!saved.source?.startsWith('local:') || (entry.revision === saved.revision && entry.sha256 === saved.sha256)));
  });
  readonly recoveryDownload = $derived.by(() => {
    const saved = this.version?.model;
    if (!saved || this.version?.remote || (saved.source !== 'default' && !saved.source.startsWith('published:'))) return;
    return this.catalog?.choices.find(({ entry, installed, needsWorker }) => (!installed || needsWorker) &&
      entry.id === saved.model && entry.revision === saved.revision && entry.sha256 === saved.sha256);
  });
  instruments = $state<string[]>([]);
  manualTargets = $state(false);
  needsTarget = $derived(this.manualTargets &&
    (!this.instruments.length || this.instruments.some(name => !this.targets.includes(name))));
  checkingLocal = $state(false);
  private checkedLocal = new Set<string>();
  operation = $state.raw<ConverterProgress | null>(null);
  readonly operationMatchesSelection = $derived(!!this.operation?.draftId && this.operation.draftId === this.draft?.id &&
    (!this.operation.versionId || this.operation.versionId === this.version?.id));
  readonly operationStage = $derived(this.operation?.stage === 'running' && this.operation.fraction >= 1
    ? 'finalizing' : this.operation?.stage);
  readonly operationLabel = $derived.by(() => {
    const stage = this.operationStage;
    if (!stage) return '';
    if (stage === 'paused') {
      const reason = this.operation?.reason;
      if (reason === 'idle') return t('converter.resumeIn', { time: countdown(this.operation?.remainingSeconds ?? 0) });
      if (reason === 'focus') return t('converter.pausedFocus');
      if (reason === 'playback') return t('converter.pausedGame');
    }
    return t('converter.' + stage);
  });
  readonly operationPercent = $derived(percentage(this.operation?.fraction));
  readonly playerTranscribing = $derived(this.playerActive && this.operationMatchesSelection && this.operationStage === 'running');
  readonly playerStatus = $derived.by(() => {
    if (!this.playerActive) return null;
    const run = this.operationMatchesSelection ? this.operation : null;
    // Only a matching resume can borrow the selected version's clock.
    const saved = !run || run.versionId ? this.version : null;
    const progress = transcriptionProgress(run, saved);
    if (!progress && !this.operation && this.checkingLocal && this.selected?.localCandidate) {
      return { label: 'converter.verifyingShort', percent: '', elapsedMs: undefined };
    }
    if (!progress) return null;
    const { label, fraction, elapsedMs } = progress;
    return { label, percent: fraction === undefined ? '' : percentage(fraction) || '0%', elapsedMs };
  });
  activeDraft = $derived(this.drafts.find(d => d.id === this.operation?.draftId));
  // Away from Transcribe the title bar follows the job, even when another song is open.
  readonly transcriptionStatus = $derived.by(() => {
    if (uiStore.activeTab === 'converter') return null;
    const run = this.operation?.draftId ? this.operation : null;
    // A supplied model can be verified before a transcription version exists.
    if (!run && this.checkingLocal && this.selected?.localCandidate) {
      return { label: t('converter.verifyingShort'), fraction: undefined, elapsedMs: undefined,
        working: true, interrupted: false };
    }
    if (!run) return null;
    const saved = this.activeDraft?.versions.find(v => v.id === run.versionId);
    const progress = transcriptionProgress(run, saved);
    if (!progress) return null;
    const working = !['pausing', 'paused', 'cancelling'].includes(run.stage);
    return { ...progress, label: t(progress.label), working, interrupted: false };
  });
  importing = $state(0);
  refreshing = $state(false);
  changingModels = $state(false);
  checkingJobs = $state(false);
  private retryTimer?: ReturnType<typeof setTimeout>;
  private retrySeconds = 4;
  scanning = $state(false);
  private rescan = false;
  error = $state('');
  combining = $state(false);
  private followRun = false;
  private deferredVersion?: string;
  private deferredNewest = false;
  private liveRead = 0;
  private remembered = new Map<string, string>();
  private attached = false;
  // The view remounts on navigation. Keep its pending choice and dismissal for this session.
  private deviceNoticeDismissed = $state(false);
  neverShowDeviceNoticeAgain = $state(true);
  readonly deviceNoticeVisible = $derived(!this.deviceNoticeDismissed && settingsStore.settings.alerts.localTranscription);
  changingJob = $state(false);
  deletingModels = $state(false);
  readonly canDeleteModels = $derived(!this.deletingModels && !this.changingModels && !this.changingJob &&
    !this.operation && !this.checkingLocal);
  warning = $state('');
  readonly canPark = $derived(this.operation?.stage === 'paused' &&
    this.operation.reason === 'manual' && !!this.operation.versionId && !!this.operation.canResume);
  private parking = false;
  private executing = false;
  private finished?: Promise<void>;
  private pollTimer?: ReturnType<typeof setTimeout>;
  private loading = Promise.resolve();
  private selection = 0;
  private pollId = 0;
  private preparedKey?: string;
  private openingPath?: string;

  private hardwareKey?: string;
  private probe = 0;

  async detect(force = true) {
    const choice = this.selected;
    const model = choice?.local?.available === false ? undefined : this.nativeModel;
    // A worker or its allowed instruments can change without new weights.
    const key = model ? JSON.stringify([choice?.entry.id, model, choice?.local?.instruments]) : '';
    if (!force && this.hardwareKey === key) return;
    if (this.hardwareKey !== key) this.hardware = null;
    this.hardwareKey = key;
    const token = ++this.probe;
    try {
      const hardware = model && choice ? await api.converter.hardware(choice.entry.id, model.sha256)
        : await api.converter.hardware();
      if (token !== this.probe) return;
      this.hardware = hardware;
      this.checkTargets();
    } catch (error) {
      if (token !== this.probe) return;
      this.hardware = null;
      report(error);
    }
  }

  private checkTargets() {
    if (!this.manualTargets || !this.targetModel) return;
    // Defer pruning a restored selection until its engine has replied.
    if (this.runtimeTargets && !this.hardware && this.targetModel.capabilities?.instrumentTargeting !== false) return;
    if (!this.targets.length) {
      this.instruments = [];
      this.manualTargets = false;
    } else if (this.instruments.some(name => !this.targets.includes(name))) {
      // Keep manual mode when a refresh removes the last chosen target.
      this.instruments = this.instruments.filter(name => this.targets.includes(name));
    }
  }

  enter() {
    this.attached = true;
    this.preparedKey = undefined;
    this.backgrounded = typeof document !== 'undefined' && document.hidden;
    void api.converter.visibility(!this.backgrounded).catch(report);
    const visibility = () => this.setBackgrounded(document.hidden);
    if (typeof document !== 'undefined') document.addEventListener('visibilitychange', visibility);
    this.checkedLocal.clear();
    this.hardwareKey = undefined;
    void this.scanModels(false);
    // A hidden visit still reconnects providers. reload() defers waveform and score work.
    void this.restore().then(() => this.refresh(false)).catch(report);
    return () => {
      if (typeof document !== 'undefined') document.removeEventListener('visibilitychange', visibility);
      clearTimeout(this.retryTimer);
      this.attached = false;
      // A preview may finish in the background, where Loop controls the library again.
      this.transport.looping = false;
      this.setBackgrounded(true);
    };
  }

  openTranscription() {
    uiStore.activeTab = 'converter';
    const run = this.operation;
    if (!run?.draftId || this.operationMatchesSelection) return;
    this.followRun = true;
    void this.reload({ preferred: run.draftId, versionId: run.versionId ?? undefined }).catch(report);
  }

  openSettings() {
    uiStore.requestedSettingsSection = 'section-midi-transcription';
    uiStore.activeTab = 'settings';
  }

  openModelSettings() {
    uiStore.requestedSettingsSection = 'section-transcription-models';
    uiStore.settingsSectionNonce++;
    uiStore.activeTab = 'settings';
  }

  dismissDeviceNotice() {
    if (!this.deviceNoticeVisible) return;
    this.deviceNoticeDismissed = true;
    if (this.neverShowDeviceNoticeAgain) void settingsStore.setAlert('localTranscription', false);
  }

  setBackgrounded(hidden: boolean) {
    if (this.backgrounded === hidden) return;
    this.backgrounded = hidden;
    this.preparedKey = undefined;
    void api.converter.visibility(this.attached && !hidden).catch(report);
    this.liveRead++;
    if (hidden) {
      void this.review.persist();
      if (this.version) void api.converter.releaseScore(this.version.id).catch(report);
      if (this.operation) this.scheduleProgress();
    } else if (this.attached) {
      void this.restore().then(() => this.checkRemote()).catch(report);
    }
  }

  private restore() {
    const versionId = this.deferredVersion ?? (this.followRun && this.operation?.draftId === this.draft?.id
      ? this.operation?.versionId ?? undefined : undefined);
    const newest = this.deferredNewest;
    this.deferredVersion = undefined;
    this.deferredNewest = false;
    return this.reload({ recheckLink: true, versionId, newest });
  }

  private prepareSelection() {
    if (!this.attached || this.backgrounded) return;
    const choice = this.selected;
    const model = this.nativeModel;
    let selection = model ? { modelId: choice!.entry.id, sha256: model.sha256 } : null;
    let opening: { draftId?: string; versionId?: string } | null = null;
    if (!this.operation && !this.executing && settingsStore.settings?.midiTranscription.preloadModels !== false) {
      if (this.openingPath) {
        // An existing path may reopen a completed score or a pinned older
        // revision. Wait for import to resolve its draft before deciding.
        if (selection && !this.drafts.some(d => d.path === this.openingPath)) opening = {};
      } else if (this.draft) {
        const v = this.version;
        if (!v && selection) opening = { draftId: this.draft.id };
        else if (v?.model && !v.remote && v.checkpoint?.canResume !== false &&
            ['paused', 'pending', 'interrupted', 'incomplete'].includes(v.status)) {
          selection = { modelId: v.model.model, sha256: v.model.sha256 };
          opening = { draftId: this.draft.id, versionId: v.id };
        }
      }
    }
    // Ignore unrelated snapshots and progress updates. A new visit, a
    // different selection or a replaced installation gets a fresh check.
    const key = JSON.stringify([selection, opening]);
    if (this.preparedKey === key) return;
    this.preparedKey = key;
    void api.converter.prepare(selection, opening).catch(() => {
      if (this.preparedKey === key) this.preparedKey = undefined;
    });
  }

  // Only the normalized URL can identify a previously approved publisher.
  // A matching model name or short ID from another source grants no access.
  selectLinkedModel(link: Exclude<DeepLink, { kind: 'addSource' }>) {
    let id: string;
    if (link.kind === 'selectModel') {
      id = link.model;
    } else {
      const source = this.catalog?.sources?.find(item => item.url === link.url);
      if (!source?.defaultModel) return false;
      id = source.source + ':' + (link.model ?? source.defaultModel);
    }
    const choice = this.catalog?.choices.find(item => item.entry.id === id);
    if (!choice) return false;
    if (this.hiddenModels.has(id)) {
      notificationCenter.show({
        type: 'info', title: t('nav.converter'), message: t('converter.modelHidden', { name: choice.entry.name }),
        action: { label: t('converter.manageModels'), onClick: () => this.openModelSettings() },
      });
      return true;
    }
    this.chooseModel(id);
    notificationCenter.info(t('nav.converter'), t('converter.modelSelected', { name: choice.entry.name }));
    return true;
  }

  sourceInUse(id: string) {
    return !!(this.operation?.modelId?.startsWith(id + ':') || this.publishedSources.get(id)?.inUse ||
      this.catalog?.choices.some(choice => choice.local?.source === id && choice.inUse));
  }

  async setModelVisible(id: string, visible: boolean) {
    const next = new Set(this.hiddenModels);
    if (visible) next.delete(id);
    else next.add(id);
    if (await settingsStore.setTranscription('hiddenModels', [...next])) this.ensureVisibleSelection();
  }

  private ensureVisibleSelection(removed = false) {
    if (this.selected && !this.hiddenModels.has(this.selectedModel)) return;
    // A temporarily missing custom model must not silently switch providers.
    if (!removed && !this.hiddenModels.has(this.selectedModel) && /^(local|published):/.test(this.selectedModel)) return;
    const preferred = this.hiddenModels.has(this.selectedModel) ? undefined
      : this.visibleModels.find(c => c.entry.id === this.catalog?.defaultModel);
    this.chooseModel((preferred ?? this.visibleModels[0])?.entry.id ?? '');
  }

  chooseModel(id: string) {
    if (this.selectedModel === id || (id ? !this.visibleModels.some(c => c.entry.id === id) : this.visibleModels.length)) return;
    const previous = this.selected;
    const engine = this.targetModel?.engine;
    this.selectedModel = id;
    void this.detect(false);
    this.prepareSelection();
    if (!previous || previous.local?.endpoint || previous.published?.endpoint || this.service ||
        engine !== this.targetModel?.engine || !this.targetModel?.capabilities?.instrumentTargeting) {
      this.instruments = [];
      this.manualTargets = false;
    } else this.checkTargets();
  }

  // Settings needs catalog metadata only. Never open a draft, reconnect a
  // hosted job, or preload a worker just to populate the settings list.
  private reloadModels() {
    return this.reload({ modelsOnly: !this.attached });
  }

  async loadModelSettings() {
    try {
      await this.reloadModels();
      if (!this.attached && !this.changingModels) await this.scanModels(false);
    } catch (error) { this.catalogError = String(error); }
  }

  async scanModels(manual: boolean) {
    if (this.scanning) {
      this.rescan = true;
      return;
    }
    this.scanning = true;
    try {
      do {
        this.rescan = false;
        const result = await api.converter.addon({ kind: 'scan' });
        if (manual && result.warnings.length) report(result.warnings.join('\n'));
        await this.reloadModels();
      } while (this.rescan);
    } catch (error) { report(error); }
    finally { this.scanning = false; }
  }

  async changeModel(action: Exclude<AddonAction, { kind: 'scan' }>) {
    if (this.changingModels) return false;
    this.changingModels = true;
    const previous = this.selectedModel;
    const removedCurrent = action.kind === 'remove' &&
      (this.selected?.local?.source ?? this.selected?.published?.source) === action.source;
    try {
      const result = await api.converter.addon(action);
      await this.reloadModels();
      if (action.kind === 'subscribe' && !result.selected) {
        throw new Error(result.warnings.join('\n') || t('converter.checkFailed'));
      }
      if (this.selectedModel === previous) {
        if (result.selected) this.chooseModel(result.selected);
        else if (removedCurrent) this.ensureVisibleSelection(true);
      }
      if (result.warnings.length) report(result.warnings.join('\n'));
      return true;
    } finally { this.changingModels = false; }
  }

  async deleteModels() {
    if (!this.canDeleteModels || this.executing || settingsStore.isClearingCache) return;
    this.deletingModels = true;
    this.changingJob = true;
    const title = t('settings.deleteModels');
    try {
      // Settings can open before Transcription. Folder usage also includes user files.
      const { models, operation } = await api.converter.snapshot();
      if (operation) {
        notificationCenter.info(title, t('settings.modelsBusy'));
        return;
      }
      const downloads = models.choices.flatMap(({ installed, inUse, local, published }) =>
        installed?.managed && !inUse && !local && !published?.endpoint ? [installed.model] : []);
      if (!downloads.length) {
        notificationCenter.info(title, t('settings.noModelsToDelete'));
        return;
      }
      const size = formatBytes(downloads.reduce((sum, model) => sum + model.bytes, 0));
      const outcome = await uiStore.showActionDialog({
        title: downloads.length === 1 ? t('converter.deleteTitle', { model: downloads[0].name })
          : t('settings.deleteModelsTitle', { count: downloads.length }),
        body: t('settings.deleteModelsBody', { size }),
        icon: 'Delete', iconColor: 'var(--status-error)',
        confirmButton: { text: title, variant: 'danger' },
        cancelButton: { text: t('dialogs.cancel'), variant: 'secondary' },
      });
      if (outcome !== 'Confirmed') return;

      // Each native delete takes the exclusive job slot and rechecks the exact
      // installation, file contents and draft references before removing it.
      const failures: string[] = [];
      for (const model of downloads) {
        try {
          await api.converter.execute({ action: 'delete', modelId: model.id, sha256: model.sha256, instruments: [] });
        } catch (error) {
          failures.push(`${model.name}: ${error}`);
        }
      }
      if (failures.length) notificationCenter.error(title, failures.join('\n'));
      else notificationCenter.success(title, t('settings.modelsDeleted', { size }));
      await settingsStore.refreshStorage();
      await this.reloadModels();
    } catch (error) {
      notificationCenter.error(title, String(error));
    } finally {
      this.changingJob = false;
      this.deletingModels = false;
    }
  }

  async refresh(manual: boolean) {
    if (this.refreshing) return;
    if (manual) {
      this.checkedLocal.clear();
      void this.scanModels(true);
    }
    this.refreshing = true;
    try {
      if (this.attached) void this.checkRemote();
      const sources = this.catalog?.sources?.length ? api.converter.addon({ kind: 'refreshPublished', manual })
        .then(result => { if (manual && result.warnings.length) report(result.warnings.join('\n')); }) : undefined;
      await Promise.all([api.converter.refresh(manual).catch(error => { if (manual) report(error); }), sources]);
    } catch (error) {
      if (manual) report(error);
    } finally {
      this.refreshing = false;
      if (manual) this.hardwareKey = undefined;
      await this.reloadModels().catch(report);
    }
  }

  async checkRemote(action: RemoteAction = { kind: 'sync' }) {
    if (this.checkingJobs || this.executing || this.operation) return;
    if (action.kind === 'sync' && !this.drafts.some(d => d.versions.some(v =>
      v.remote && ['unknown', 'pending', 'paused', 'interrupted', 'incomplete'].includes(v.status)))) return;
    clearTimeout(this.retryTimer);
    this.checkingJobs = true;
    try {
      await api.converter.remote(action);
      // A successful status request cannot restore a moved source file.
      // Keep Locate available while the hosted preview is still usable.
      if (this.version?.remote) this.error = this.waveform?.linkError ?? '';
    } catch (error) {
      if (action.kind !== 'sync') report(error);
    } finally {
      await this.reload().catch(report);
      this.checkingJobs = false;
      this.retryUnknown();
    }
  }

  private retryUnknown() {
    clearTimeout(this.retryTimer);
    if (!this.attached || this.backgrounded || this.operation ||
        !this.drafts.some(d => d.versions.some(v => v.remote && v.status === 'unknown'))) {
      this.retrySeconds = 4;
      return;
    }
    // Recovery only performs a lookup. A retry never calls run() or asks for a file.
    this.retryTimer = setTimeout(() => void this.checkRemote(), this.retrySeconds * 1000);
    this.retrySeconds = Math.min(this.retrySeconds * 2, 60);
  }

  async stopRemote(draft: Draft, version: ConversionVersion) {
    if (!version.remote?.capabilities.cancel || version.remote.stop === 'pending') return;
    const result = await uiStore.showActionDialog({
      title: t('converter.stopTitle'), body: t('converter.stopHosted', { name: version.remote.provider }),
      icon: 'Warning', confirmButton: { variant: 'ghost', text: t('converter.stop') },
      cancelButton: { variant: 'ghost', text: t('dialogs.cancel') },
    });
    if (result === 'Confirmed' && draft.id === this.draft?.id && version.id === this.version?.id) {
      await this.checkRemote({ kind: 'stop', draftId: draft.id, versionId: version.id });
    }
  }

  // A manually copied file is only a candidate until native verification
  // succeeds. Leave other models, file import and draft browsing available.
  private async verifyLocal(choices: ModelChoice[]) {
    if (this.checkingLocal) return;
    const candidates = choices.filter(choice =>
      choice.localCandidate && !this.checkedLocal.has(choice.entry.sha256));
    if (!candidates.length) return;
    this.checkingLocal = true;
    for (const { entry } of candidates) this.checkedLocal.add(entry.sha256);
    try {
      await api.converter.verifyLocal();
    } catch (error) {
      report(error);
    } finally {
      this.checkingLocal = false;
      await this.reload().catch(report);
    }
  }

  private reload({ preferred, importedWaveform, newest = false, versionId, recheckLink = false, animate = false, modelsOnly = false }: {
    modelsOnly?: boolean;
    preferred?: string;
    importedWaveform?: Waveform;
    newest?: boolean;
    versionId?: string;
    recheckLink?: boolean;
    animate?: boolean;
  } = {}) {
    const selection = this.selection;
    const next = this.loading.then(async () => {
      const state = await api.converter.snapshot();
      // Resolve the initial model from AMP's catalog before preparing the draft.
      if (!this.catalog) this.selectedModel = state.models.defaultModel;
      this.catalog = state.models;
      this.catalogError = state.warning ?? '';
      this.ensureVisibleSelection();
      if (modelsOnly) {
        if (!this.executing) this.operation = state.operation;
        void this.detect(false);
        this.checkTargets();
        return;
      }
      // A click during a pending job/combine refresh wins over its suggested version.
      // The first snapshot on return may see the job's ID before its first
      // progress poll. Follow it only while the user still owns that request.
      const active = state.operation;
      conversionProtection.observe(active);
      if (!this.executing || active) conversionProtection.active = !!active?.draftId;
      const target = versionId ?? (this.followRun && active?.draftId === this.draft?.id &&
        active?.versionId !== this.version?.id ? active?.versionId : undefined);
      const follow = selection === this.selection && (newest || !!target);
      this.drafts = state.drafts;
      this.warning = state.warning ?? '';
      this.review.forget(state.drafts);
      if (this.attached) void this.verifyLocal(state.models.choices);
      void this.detect(false);
      this.checkTargets();
      if (!this.executing || state.operation) this.operation = state.operation;
      else if (this.operation?.live) this.operation = { ...this.operation, live: null };
      if (this.backgrounded && !preferred) {
        const draft = this.drafts.find(d => d.id === this.draft?.id);
        if (this.transport.confirmedSeconds !== null &&
            draft?.versions.some(v => v.id === this.transport.versionId && v.status === 'complete')) {
          this.transport.confirm(draft.durationUs);
        }
        if (follow) {
          this.deferredVersion = target ?? undefined;
          this.deferredNewest = !target;
        }
        if (this.operation) this.scheduleProgress();
        return;
      }
      const draft = this.drafts.find(d => d.id === (preferred ?? this.draft?.id))
        ?? this.activeDraft ?? this.drafts[0] ?? null;
      // Recheck moved recordings on return without blanking the current waveform.
      const current = draft?.versions.find(v => v.id === this.version?.id);
      const progressive = !!current && current.status !== 'complete' && current.id === this.operation?.versionId && !!this.operation.live;
      if (draft?.id !== this.draft?.id || recheckLink || !this.waveform || preferred || follow ||
          !!this.stream !== progressive || current?.status !== this.version?.status ||
          (!progressive && current?.remote?.sequence !== this.version?.remote?.sequence) ||
          (!this.version && draft?.versions.length)) {
        // A discarded import may have fallen back to a different draft.
        const fresh = draft?.id === preferred ? importedWaveform : undefined;
        await this.select(draft, follow ? target ?? draft?.versions.at(-1)?.id : current?.id, false, animate, fresh, recheckLink);
      } else {
        this.draft = draft;
        this.version = current ?? null;
        this.prepareSelection();
        if (draft && this.comparison.expanded && !this.comparison.matches(draft)) this.closeComparison();
      }
      if (this.operation) this.scheduleProgress();
    });
    this.loading = next.catch(() => {});
    return next;
  }

  async select(draft: Draft | null, versionId?: string, manual = true, animate = false, fresh?: Waveform, recheckLink = false) {
    if (this.comparison.expanded) this.comparison.close();
    if (manual) {
      this.followRun = false;
      this.deferredVersion = undefined;
      this.deferredNewest = false;
    }
    const token = ++this.selection;
    this.liveRead++;
    const changed = draft?.id !== this.draft?.id;
    const priorVersion = this.version;
    const previous = this.stream;
    this.error = '';
    this.draft = draft;
    const wanted = versionId ?? (draft && this.remembered.get(draft.id));
    this.version = draft?.versions.find(v => v.id === wanted) ?? draft?.versions.at(-1) ?? null;
    this.prepareSelection();
    if (draft && this.version) this.remembered.set(draft.id, this.version.id);
    const version = this.version;
    const progressive = !!version && version.status !== 'complete' && version.id === this.operation?.versionId &&
      this.operation.draftId === draft?.id && !!this.operation.live;
    const partial = !progressive && !!version?.checkpoint?.progressive && version.checkpoint.sequence > 0;
    const finishing = previous && !changed && previous.versionId === version?.id && version.status === 'complete';
    // Reopening this same score rechecks its files. Keep the cards and their
    // mixer state mounted until the replacement snapshot arrives.
    const refreshing = !changed && version && priorVersion?.id === version.id && priorVersion.status === version.status &&
      (version.status === 'complete' || partial || (progressive && !!this.operation?.live?.notes));
    if (!finishing) {
      if (!refreshing || version?.status === 'complete') this.review.select(version, draft?.id);
      this.stream = null;
      this.change = null;
      if (!refreshing) this.result = null;
    }
    if (changed) {
      this.transport.attach(draft);
      const targets = this.version?.instruments ?? [];
      this.instruments = this.runtimeTargets && !this.hardware && this.version?.model?.model === this.selectedModel
        ? [...targets] : targets.filter(name => this.targets.includes(name));
      this.manualTargets = this.instruments.length > 0;
    }
    if (changed || fresh) this.waveform = fresh ?? null;
    if (!draft) return;
    if (this.transport.versionId && this.transport.versionId !== version?.id) this.transport.beginSwitch();
    this.transport.selectSpeed(version?.id);
    // Each source remains useful if the other file has been moved or damaged.
    const [wave, notes] = await Promise.allSettled([
      (recheckLink ? fresh : this.waveform) ?? api.converter.waveform(draft.id),
      version && (version.status === 'complete' || partial) ? api.converter.result(draft.id, version.id) : null,
    ]);
    if (token !== this.selection) return;
    this.waveform = wave.status === 'fulfilled' ? wave.value : null;
    if (!progressive) this.result = notes.status === 'fulfilled' ? notes.value : null;
    this.error = notes.status === 'rejected' ? String(notes.reason)
      : wave.status === 'rejected' ? String(wave.reason) : wave.value.linkError ?? version?.error ?? '';
    const original = !!this.waveform && !this.waveform.linkError;
    if (finishing) {
      this.stream = null;
      this.change = this.result ? previous.finish(this.result, animate) : null;
      this.review.select(version, draft.id);
    }
    if (progressive && version) {
      this.stream = new LiveNotes(draft.id, version.id, draft.durationUs);
      this.result ??= this.stream.result;
      const through = this.operation?.live?.throughUs ?? 0;
      this.transport.useVersion(version.id, this.mixLevels, original, through, this.hasSolo);
      if (this.operation?.live?.revision) await this.readNotes(animate);
    } else {
      if (partial && this.result && version) this.review.extend(version.id, this.result.tracks.length);
      if (!finishing && this.result && animate) this.change = { animate: true, affected: [] };
      this.transport.useVersion(this.result?.tracks.length ? version?.id : undefined,
        this.mixLevels, original, partial ? version?.checkpoint?.throughUs : undefined);
    }
  }

  private async readNotes(animate: boolean) {
    const stream = this.stream;
    if (!stream || this.backgrounded || this.operation?.versionId !== stream.versionId) return;
    const token = ++this.liveRead;
    const batch = await api.converter.notes(stream.draftId, stream.versionId, stream.revision);
    if (!batch || this.backgrounded || token !== this.liveRead || this.stream !== stream ||
        this.operation?.versionId !== stream.versionId) return;
    const change = stream.accept(batch, animate);
    if (!change) return;
    this.change = change;
    if (batch.tracks.length) {
      this.result = stream.result;
      if (this.review.controls.length !== this.result.tracks.length) {
        this.review.extend(stream.versionId, this.result.tracks.length);
        this.syncLevels();
      }
    }
    // Resume with the levels for this batch, including newly discovered parts.
    this.transport.confirm(batch.throughUs);
  }

  async openComparison() {
    const { draft, version, comparison } = this;
    if (!draft || version?.status !== 'complete' || !this.result || this.review.saving || this.combining) return;
    const ready = await comparison.open(draft, version, v => this.review.controlsFor(v));
    if (!ready) return;
    if (!this.draft || !comparison.matches(this.draft)) return this.closeComparison();
    if (comparison.extraVersionIds.length) this.syncLevels();
  }

  closeComparison() {
    if (!this.comparison.expanded) return;
    this.comparison.close();
    this.syncLevels();
  }

  private syncLevels() {
    const { transport, mixLevels } = this;
    const extras = this.comparison.extraVersionIds;
    // Switch audio once after loading, or sooner if a visible track is adjusted.
    // The native mixer needs exactly one level per track in its current score.
    if (extras.length !== transport.extraVersionIds.length) {
      transport.useVersion(this.version?.id, mixLevels, transport.originalAvailable, undefined, false, extras);
    } else {
      transport.setMix(transport.midiPercent, mixLevels, this.hasSolo);
    }
  }

  updatePart(index: number, change: Partial<TrackControls>, dragging = false) {
    if (!this.draft || !this.version || !this.result || this.review.saving) return;
    if (this.comparison.expanded) {
      if (this.combining) return;
      this.comparison.update(index, change);
    } else if (this.version.status !== 'complete') this.review.audition(this.version.id, index, change);
    else this.review.update(this.draft.id, this.version.id, index, change, dragging);
    if (change.save === undefined) this.syncLevels();
  }

  save(destination: SaveDestination) {
    if (this.draft && this.version?.status === 'complete' && this.result && !this.stream) return this.review.save(this.draft, this.version, destination);
  }

  async combine(draftId: string, partIds: string[]) {
    if (this.combining || draftId !== this.draft?.id) return;
    this.combining = true;
    this.followRun = false;
    const token = this.selection;
    try {
      await this.review.flush();
      const id = await api.converter.combine(draftId, partIds);
      await this.reload({ versionId: token === this.selection ? id : undefined });
      void settingsStore.refreshStorage();
    } catch (error) { report(error); }
    finally { this.combining = false; }
  }

  async renameVersion(draftId: string, versionId: string, name: string) {
    try {
      await api.converter.renameVersion(draftId, versionId, name);
      await this.reload();
    } catch (error) { report(error); }
  }

  async removeVersion(draftId: string, versionId: string) {
    try {
      await this.review.flush();
      if (this.comparison.expanded && this.draft?.id === draftId) this.closeComparison();
      if (this.version?.id === versionId) this.transport.pause();
      await api.converter.removeVersion(draftId, versionId);
      await this.reload();
      void settingsStore.refreshStorage();
    } catch (error) { report(error); }
  }

  async openAudio() {
    try {
      const files = await api.converter.openAudio(t('converter.open'), AUDIO_EXTENSIONS);
      await this.importAudio(files);
    } catch (error) { report(error); }
  }

  async importAudio(paths: readonly string[]) {
    const files = filterAudioPaths(paths);
    if (!files.length) return;
    this.importing++;
    uiStore.activeTab = 'converter';
    this.openingPath = files[0];
    this.prepareSelection();
    try {
      const { ids, errors, waveform } = await api.converter.importAudio(files);
      this.openingPath = undefined;
      if (ids.length) {
        this.followRun = false;
        this.deferredNewest = false;
        this.deferredVersion = undefined;
        await this.reload({ preferred: ids[0], importedWaveform: waveform, recheckLink: true });
      }
      if (errors.length) report(errors.join('\n'));
    } catch (error) { report(error); }
    finally {
      this.importing--;
      this.openingPath = undefined;
      this.prepareSelection();
    }
  }

  async discard(draft: Draft) {
    try {
      if (draft.id === this.draft?.id) this.transport.pause();
      await this.review.flush();
      await api.converter.discard(draft.id);
      await this.reload();
      void settingsStore.refreshStorage();
    } catch (error) { report(error); }
  }

  private scheduleProgress() {
    clearTimeout(this.pollTimer);
    const token = ++this.pollId;
    this.pollTimer = setTimeout(async () => {
      if ((!this.attached && !this.executing && !this.operation) || token !== this.pollId) return;
      try {
        const status = await api.converter.progress();
        if (token !== this.pollId) return;
        if (status) {
          const added = status.versionId && (status.versionId !== this.operation?.versionId ||
            !!status.live && !this.operation?.live);
          conversionProtection.observe(status);
          this.operation = status;
          if (this.backgrounded && status.live && status.versionId === this.transport.versionId &&
              status.draftId === this.draft?.id) this.transport.confirm(status.live.throughUs);
          if (added && !this.backgrounded) {
            await this.reload({ versionId: this.followRun && this.draft?.id === status.draftId
              ? status.versionId ?? undefined : undefined, animate: this.followRun });
            return;
          }
          if (!this.backgrounded && status.live && this.stream && this.stream.revision < status.live.revision) {
            await this.readNotes(true);
            if (token !== this.pollId) return;
          }
        }
        if (!status && !this.executing) {
          this.operation = null;
          conversionProtection.active = false;
          await this.reload({ animate: true });
          this.retryUnknown();
        } else this.scheduleProgress();
      } catch (error) {
        if (token === this.pollId) {
          this.error = String(error);
          if (this.operation) this.scheduleProgress();
        }
      }
    }, this.backgrounded ? 800 : 160);
  }

  async locate() {
    const draft = this.draft;
    if (!draft || this.changingJob) return;
    this.changingJob = true;
    try {
      if (draft.id === this.operation?.draftId && (!this.canPark || !await this.release(this.operation, true))) return;
      if (draft.id !== this.draft?.id) return;
      const [path] = await api.converter.openAudio(t('converter.locate'), AUDIO_EXTENSIONS, false);
      if (!path || draft.id !== this.draft?.id) return;
      if (await api.converter.locate(draft.id, path)) {
        await this.reload({ recheckLink: true });
      } else if (await uiStore.showActionDialog({
        title: t('converter.differentTitle'), body: t('converter.differentBody'), icon: 'Folder',
        confirmButton: { text: t('converter.newDraft') }, cancelButton: { text: t('dialogs.cancel') },
      }) === 'Confirmed') await this.importAudio([path]);
    } catch (error) { report(error); }
    finally { this.changingJob = false; }
  }

  private async release(operation: ConverterProgress, switching: boolean) {
    if (!operation.attempt || !operation.draftId) return false;
    const park = switching && !!operation.canPause && !!operation.canResume;
    if (!park && operation.canCancel === false) {
      report(t('converter.cannotStop'));
      return false;
    }
    // A manually paused version can simply release its retained worker.
    const accepted = park && this.canPark ? 'Confirmed' : await uiStore.showActionDialog({
      title: t(switching ? 'converter.switchTitle' : 'converter.stopTitle'),
      body: t(switching ? park ? 'converter.switchPause' : 'converter.switchStop' : 'converter.stopBody'),
      icon: park ? 'Pause' : 'Warning',
      confirmButton: { text: t(switching ? park ? 'converter.pauseSwitch' : 'converter.stopSwitch' : 'converter.stop'),
        variant: park ? 'accent' : 'danger' },
      cancelButton: { text: t('dialogs.cancel') },
    });
    if (accepted !== 'Confirmed' || this.operation?.attempt !== operation.attempt) return false;
    const finished = this.finished;
    this.parking = park;
    try {
      await api.converter.control(operation.attempt, { kind: park ? 'park' : 'stop' });
      await finished;
    } finally { this.parking = false; }
    if (!finished) {
      this.operation = null;
      await this.reload();
    }
    return true;
  }

  async control(kind: 'pause' | 'continue' | 'stop') {
    const op = this.operation;
    if (!op?.attempt || this.changingJob) return;
    this.changingJob = true;
    try {
      if (kind === 'stop') await this.release(op, false);
      else {
        await api.converter.control(op.attempt, { kind });
        const current = await api.converter.progress();
        if (current?.attempt === this.operation?.attempt) this.operation = current;
      }
    } catch (e) { report(e); }
    finally { this.changingJob = false; }
  }

  async cancel() {
    const op = this.operation;
    if (!op?.attempt || (op.stage !== 'starting' && op.stage !== 'downloading' &&
        !(op.stage === 'paused' && !op.versionId))) return;
    try { await api.converter.cancel(op.attempt); } catch (error) { report(error); }
  }

  private async approveUpload(request: ModelRequest, valid: () => boolean) {
    if (uiStore.activeDialog || !valid()) return false;
    const offer = await api.converter.uploadOffer(request);
    request.upload = offer.token;
    if (uiStore.activeDialog || !valid() || offer.draftId !== this.draft?.id ||
        offer.recording !== this.draft?.name || offer.endpoint !== this.selected?.published?.endpoint) return false;
    const { recording, model, provider, endpoint, privacy, retention } = offer;
    const dialog = {
      title: t('converter.confirmUpload'), icon: 'Globe', content: UploadConsent,
      uploadOffer: { recording, model, provider, endpoint, privacy, retention },
      confirmButton: { text: t('converter.uploadConvert'), variant: 'ghost' as const },
      cancelButton: { text: t('dialogs.cancel'), variant: 'ghost' as const },
    };
    return await uiStore.showActionDialog(dialog) === 'Confirmed' && valid();
  }

  async run(action: ModelRequest['action'], choice: ModelChoice, retry?: ConversionVersion) {
    if (this.changingJob) return;
    const converting = action === 'convert' || action === 'downloadAndConvert';
    const download = action === 'download' || action === 'downloadAndConvert';
    if (download && this.checkingLocal && choice.localCandidate) return;
    if (converting && !retry && this.needsTarget) return;
    if (choice.local && (action !== 'convert' || !choice.local.available)) return;
    if (retry?.model?.source?.startsWith('local:') && choice.entry.id !== this.recoveryModel?.entry.id) return;
    const hosted = !!choice.published?.endpoint;
    if (hosted && (action !== 'convert' || (!retry && choice.published?.error))) return;
    if (retry?.remote && (!hosted || !['paused', 'interrupted'].includes(retry.status) ||
        retry.id !== this.version?.id || retry.model?.model !== choice.entry.id)) return;
    const model = download || choice.local || hosted ? choice.entry : choice.installed?.model;
    if ((!model && !retry?.model) || (converting && (!this.draft || (!retry?.remote && !this.transport.originalAvailable)))) return;
    const draftId = this.draft?.id;
    const selected = this.selectedModel;
    const prior = this.operation;
    if ((this.executing || prior) && (!prior?.versionId || (!converting && !this.canPark))) return;
    const request: ModelRequest = {
      action, modelId: retry?.model?.model ?? model!.id, sha256: retry?.model?.sha256 ?? model!.sha256,
      draftId: converting ? this.draft?.id : undefined,
      versionId: retry?.id,
      instruments: retry ? [...retry.instruments] : converting ? [...this.instruments] : [],
    };
    if (converting || prior) {
      this.changingJob = true;
      let approved = false;
      const sameOffer = () => !hosted || !!retry || (this.attached && this.draft?.id === draftId &&
        this.selected?.entry.id === request.modelId && this.selected.entry.sha256 === request.sha256 &&
        this.selected.published?.endpoint === choice.published?.endpoint &&
        !this.selected.published?.error && this.instruments.length === request.instruments?.length &&
        this.instruments.every((name, i) => name === request.instruments?.[i]));
      try {
        if (hosted && !retry && !await this.approveUpload(request, sameOffer)) return;
        if (prior && !await this.release(prior, true)) return;
        if (this.executing || this.operation) return;
        if (converting) {
          const songPlaying = () => !!playbackStore.isPlaying && !playbackStore.isListenMode;
          const song = songPlaying();
          const songId = playbackStore.activeSong?.id;
          const valid = () => sameOffer() && this.draft?.id === draftId && (!retry || this.version?.id === retry.id) &&
            this.selectedModel === (retry ? selected : choice.entry.id) && songPlaying() === song &&
            (!song || playbackStore.activeSong?.id === songId);
          if (!valid()) return;
          const canPause = retry?.checkpoint?.canPause ?? model?.capabilities?.pause ?? true;
          const protect = await conversionProtection.beforeConversion(canPause, song, valid, model?.capabilities?.cancel !== false);
          if (!protect || !valid() || this.executing || this.operation) return;
          request.canPause = canPause;
          request.protect = protect;
        }
        approved = true;
      } catch (error) { report(error); return; }
      finally {
        if (request.upload && !approved) void api.converter.remote({ kind: 'revoke', token: request.upload }).catch(report);
        this.changingJob = false;
      }
    }
    let finish!: () => void;
    this.finished = new Promise<void>(resolve => { finish = resolve; });
    this.error = '';
    this.deferredVersion = undefined;
    this.deferredNewest = false;
    this.followRun = converting;
    this.executing = true;
    conversionProtection.active = converting;
    this.operation = { modelId: request.modelId, draftId: request.draftId ?? null, versionId: request.versionId,
      stage: action === 'delete' ? 'deleting' : 'starting', fraction: 0, device: null };
    this.scheduleProgress();
    let failure = '';
    try {
      await api.converter.execute(request);
      const away = this.backgrounded || !this.attached || !this.followRun || this.draft?.id !== request.draftId;
      if (converting && away && !this.parking && this.operation?.stage !== 'paused' && this.operation?.stage !== 'pausing') {
        notificationCenter.success(t('converter.finished'), this.activeDraft?.name);
      }
    } catch (error) {
      failure = String(error);
      if (!/cancelled/i.test(failure)) report(error);
    } finally {
      clearTimeout(this.pollTimer);
      this.pollId++;
      const versionId = this.operation?.versionId ?? retry?.id;
      this.liveRead++;
      const follow = this.followRun && request.draftId === this.draft?.id;
      this.followRun = false;
      if (failure && versionId && versionId === this.transport.versionId && this.transport.effectiveMidiPercent > 0) {
        this.transport.pause();
      }
      if (!converting && !this.attached) {
        await this.reloadModels().catch(report);
      } else if (this.backgrounded) {
        if (follow) {
          this.deferredVersion = versionId;
          this.deferredNewest = !versionId;
        }
        // Off-page summaries don't include new track controls. Keep the live
        // gain fallback until the completed score is opened in the editor.
        if (converting && !failure && !this.parking && this.draft && this.draft.id === request.draftId &&
            versionId && versionId === this.transport.versionId && this.transport.confirmedSeconds !== null) {
          this.transport.confirm(this.draft.durationUs);
        }
      } else {
        await this.reload({ newest: follow, versionId: follow ? versionId : undefined,
          animate: follow || (!!this.stream && this.stream.versionId === versionId) }).catch(report);
      }
      // The persisted review and mixer are now ready. Keep the previous
      // operation visible until here to avoid a spurious interrupted state.
      this.executing = false;
      conversionProtection.active = false;
      this.operation = null;
      clearTimeout(this.pollTimer);
      this.pollId++;
      this.finished = undefined;
      finish();
      if (converting || download || action === 'delete') void settingsStore.refreshStorage();
      if (failure && !/cancelled/i.test(failure) && (!converting || follow)) this.error = failure;
      if (hosted && failure && !/cancelled/i.test(failure)) {
        if (this.backgrounded) await this.reload().catch(report);
        void this.checkRemote();
      }
    }
  }
}

export const converterStore = new ConverterStore();
