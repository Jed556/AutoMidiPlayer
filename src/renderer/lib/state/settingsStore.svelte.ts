import type { OnboardingSongDefaultsApplication, StorageUsage } from '$shared/types/ipc';
import type { AccentSettings, AppSettings, HotkeyGroup, MouseStopClickOption, ThemeMode, UiPreferences } from '$shared/types/settings';
import type { TransposeMode } from '$shared/types/midi';
import { DEFAULT_APP_SETTINGS, accentSettings, createDefaultSettings } from '$shared/defaults/settings';
import { getAutoCorrectTicks, getDefaultAutoCorrectThreshold, resolveAutoCorrectThreshold } from '$shared/defaults/autoCorrect';
import { api } from '../backend/index.js';
import { saveUiPreferences } from '../backend/preferences.js';
import { notificationCenter } from '../ui/notificationCenter.svelte';
import { themeStore } from './themeStore.svelte.js';
import { updateStore } from './updateStore.svelte.js';
import { logger } from '../infrastructure/logger.js';
import { telemetry } from '../infrastructure/telemetry.js';
import { t } from '../i18n';

type OverlapSettings = Pick<AppSettings, 'overlapBehavior' | 'repressGapMs'>;
const normalizeRepressGapMs = (value: unknown): number => typeof value === 'number' && Number.isFinite(value)
  ? Math.max(0, Math.min(1000, Math.round(value))) : DEFAULT_APP_SETTINGS.repressGapMs;

class SettingsStore {
  settings = $state<AppSettings>(createDefaultSettings());
  isWindows = $state(false);
  isMacOS = $state(false);
  isWayland = $state(false);
  private transcriptionWrites = new Map<keyof AppSettings['midiTranscription'], {
    saved: AppSettings['midiTranscription'][keyof AppSettings['midiTranscription']];
    pending: number;
  }>();
  isScanningFolder = $state(false);
  isResettingHotkeys = $state(false);
  hotkeyTriggers = $state<Record<string, string>>({});
  private hotkeyEventsSubscribed = false;
  isResettingSongDefaults = $state(false);
  isResettingNotesDefaults = $state(false);
  isResettingAll = $state(false);
  isGameLocationsExpanded = $state(false);
  isSystemInfoExpanded = $state(false);

  // Derived accessors delegated to the update store.
  get updateAvailable() {
    return updateStore.updateAvailable;
  }
  set updateAvailable(v: boolean) {
    updateStore.updateAvailable = v;
  }

  get latestVersion() {
    return updateStore.latestVersion;
  }
  set latestVersion(v: string) {
    updateStore.latestVersion = v;
  }

  get programVersion() {
    return updateStore.programVersion;
  }
  set programVersion(v: string) {
    updateStore.programVersion = v;
  }

  get isCheckingUpdate() {
    return updateStore.isCheckingUpdate;
  }
  set isCheckingUpdate(v: boolean) {
    updateStore.isCheckingUpdate = v;
  }

  // Storage info state
  storageUsage = $state<StorageUsage | null>(null);
  storageLoading = $state(false);
  storageError = $state('');
  isClearingCache = $state(false);
  private storageRequest = 0;
  dataLocationPath = $state('');

  autoCorrectThresholdTicks = $state<number[]>([0]);

  async refreshAutoCorrectLayouts(value?: number) {
    const layouts = await api.games.getKeyboardLayouts();
    this.autoCorrectThresholdTicks = getAutoCorrectTicks(layouts);
    const previous = this.settings.autoCorrectThreshold;
    this.settings.autoCorrectThreshold = resolveAutoCorrectThreshold(value, this.autoCorrectThresholdTicks);
    if (this.settings.autoCorrectThreshold !== previous) this.save();
  }

  onAutoEnableListenModeChanged?: (enabled: boolean) => void;
  onDoNotRepeatPlayedSongsChanged?: (enabled: boolean) => void;
  private _isHotkeysSuspended = false;
  get hotkeysSuspended() { return this._isHotkeysSuspended; }
  private folderSync: Promise<void> = Promise.resolve();
  private pendingOverlapSettings: Partial<OverlapSettings> | null = null;
  private savingOverlapBehavior = false;


  async init() {
    try {
      const [system, dataDirectory, remote] = await Promise.all([
        api.system?.getSnapshot(),
        api.settings.getDataDirectory(),
        api.settings.getSettings(),
      ]);
      if (system) {
        const { desktopSession } = system.environment;
        this.isWindows = desktopSession === 'windows';
        this.isMacOS = desktopSession === 'macos';
        this.isWayland = desktopSession === 'wayland';
      }
      this.dataLocationPath = dataDirectory;
      if (remote) {
        this.settings = {
          ...createDefaultSettings(), ...remote,
          alerts: { ...DEFAULT_APP_SETTINGS.alerts, ...remote.alerts },
          midiTranscription: { ...DEFAULT_APP_SETTINGS.midiTranscription, ...remote.midiTranscription },
        };
        this.settings.repressGapMs = normalizeRepressGapMs(remote.repressGapMs);
      }
      themeStore.setAccentColor(accentSettings(this.settings.ui).accentColor);
      if (this.settings.theme) {
        themeStore.setTheme(this.settings.theme);
      }
      // Setup only needs preferences and appearance. All backend-dependent work
      // waits until Finish starts the runtime behind the loading screen.
      if (!this.settings.onboardingCompleted) {
        this._isHotkeysSuspended = true;
        return;
      }
      await this.refreshAutoCorrectLayouts(remote?.autoCorrectThreshold);
      if (!this.hotkeyEventsSubscribed) {
        this.hotkeyEventsSubscribed = true;
        api.settings.onHotkeyBindingsChanged?.(bindings => {
          this.hotkeyTriggers = Object.fromEntries(bindings.map(binding => [binding.action, binding.trigger]));
        });
        api.settings.onHotkeyError?.(error => this.reportHotkeyError(error));
      }
      this.syncHotkeys();
      await this.syncSongDefaults();
      updateStore.configureTimer(this.settings, false);
      await telemetry.setEnabled(this.settings.telemetryOptIn);
      logger.setVerbosity(this.settings.crashLogVerbosity);
      logger.setDebugMode(this.settings.debugModeEnabled);
      // Restore the interface and games while the native folder scan runs.
      // Playback waits for this scan before reading the library.
      void this.syncMidiFolder();
    } catch (err) {
      console.warn('[SettingsStore] Failed to load persisted settings:', err);
    }
  }

  syncSongDefaults(strict = false, applyToExisting?: OnboardingSongDefaultsApplication) {
    return api.settings.updateSongDefaults({
      defaultBaseKeyOffset: this.settings.defaultBaseKeyOffset ?? DEFAULT_APP_SETTINGS.defaultBaseKeyOffset,
      defaultKeyOffset: this.settings.defaultKeyOffset ?? DEFAULT_APP_SETTINGS.defaultKeyOffset,
      autoDetectBaseKey: this.settings.autoDetectBaseKey ?? DEFAULT_APP_SETTINGS.autoDetectBaseKey,
      fetchSongDetailsFromSources: this.settings.fetchSongDetailsFromSources,
      resolveSongDetailsFromFilename: this.settings.resolveSongDetailsFromFilename,
      defaultTranspose: this.settings.defaultTranspose ?? DEFAULT_APP_SETTINGS.defaultTranspose,
      defaultSpeed: this.settings.defaultSpeed ?? DEFAULT_APP_SETTINGS.defaultSpeed,
      defaultHoldNotes: this.settings.defaultHoldNotes ?? DEFAULT_APP_SETTINGS.defaultHoldNotes,
      defaultTapThresholdMs: this.settings.defaultTapThresholdMs ?? DEFAULT_APP_SETTINGS.defaultTapThresholdMs,
      defaultMergeNotes: this.settings.defaultMergeNotes ?? DEFAULT_APP_SETTINGS.defaultMergeNotes,
      defaultMergeToleranceMs: this.settings.defaultMergeToleranceMs ?? DEFAULT_APP_SETTINGS.defaultMergeToleranceMs,
      defaultChordDetectionMilliseconds: this.settings.defaultChordDetectionMilliseconds ?? DEFAULT_APP_SETTINGS.defaultChordDetectionMilliseconds,
      defaultEnableKeyChangeMarkers: this.settings.defaultEnableKeyChangeMarkers ?? DEFAULT_APP_SETTINGS.defaultEnableKeyChangeMarkers,
    }, applyToExisting).then(result => {
      if (strict && !result) throw new Error('Unable to save song defaults.');
      return result;
    }).catch(error => {
      if (strict) throw error;
      console.error(error);
    });
  }

  /** Commit the draft before anything can import a song with old defaults. */
  async finishOnboarding(
    draft: Partial<AppSettings>,
    preferences: Pick<UiPreferences, 'locale' | 'animationTiming'> = {},
    applyToExisting?: OnboardingSongDefaultsApplication,
  ) {
    const telemetryOptIn = draft.telemetryOptIn ?? this.settings.telemetryOptIn;
    await this.folderSync;
    await api.songs.watchFolder(null);
    this.settings = { ...this.settings, ...draft, telemetryOptIn: false, onboardingCompleted: false };
    const { ui, activeGameId, selectedInstrumentIds, selectedLayoutIds, ...settings } = this.settings;
    if (!await api.settings.updateSettings(settings)) throw new Error('Unable to save setup preferences.');
    await this.syncSongDefaults(true, applyToExisting);
    const folder = this.settings.midiFolder.trim();
    let count = 0;
    try {
      if (folder) {
        const songs = await api.songs.scanFolder(folder);
        const root = folder.replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase() + '/';
        count = songs.filter(song => song.filePath.replace(/\\/g, '/').toLowerCase().startsWith(root)).length;
        if (this.settings.autoScanMidiFolder) await api.songs.watchFolder(folder);
      }
      if (!await api.settings.updateSettings({
        onboardingCompleted: true,
        telemetryOptIn,
        ui: { ...accentSettings(ui), ...preferences, lastViewedPage: 'songs', selectedPlaylistId: 'songs' },
      })) {
        throw new Error('Unable to save setup completion.');
      }
    } catch (error) {
      await api.songs.watchFolder(null).catch(console.error);
      throw error;
    }
    this.settings.onboardingCompleted = true;
    this.settings.telemetryOptIn = telemetryOptIn;
    logger.setVerbosity(this.settings.crashLogVerbosity);
    logger.setDebugMode(this.settings.debugModeEnabled);
    await telemetry.setEnabled(telemetryOptIn);
    this.onAutoEnableListenModeChanged?.(this.settings.autoEnableListenMode);
    updateStore.configureTimer(this.settings, false);
    return count;
  }

  private hotkeyRevision = 0;
  private lastHotkeyError = '';

  private reportHotkeyError(message: string) {
    if (this.lastHotkeyError !== message) {
      notificationCenter.error(t('settings.toastTitleHotkeysError'), message);
      this.lastHotkeyError = message;
    }
  }

  async syncHotkeys() {
    if (this.isWindows) {
      await api.settings.updateGlobalHotkeys(!this._isHotkeysSuspended && this.settings.hotkeysEnabled,
        this.settings.hotkeys).catch(console.error);
      return;
    }
    const revision = ++this.hotkeyRevision;
    const enabled = !this._isHotkeysSuspended && this.settings.hotkeysEnabled;
    const bindings = this.settings.hotkeys.map(binding => ({ ...binding }));
    try {
      await api.settings.updateGlobalHotkeys(enabled, bindings);
      const actualBindings = await api.settings.getHotkeyBindings?.();
      if (revision === this.hotkeyRevision) {
        this.lastHotkeyError = '';
        if (actualBindings) this.hotkeyTriggers = Object.fromEntries(actualBindings.map(binding => [binding.action, binding.trigger]));
      }
    } catch (error) {
      if (revision === this.hotkeyRevision) this.reportHotkeyError(String(error));
    }
  }

  suspendHotkeys() {
    this._isHotkeysSuspended = true;
    return this.syncHotkeys();
  }

  resumeHotkeys() {
    this._isHotkeysSuspended = false;
    if (this.isWindows && !this.settings.hotkeysEnabled) return Promise.resolve();
    return this.syncHotkeys();
  }

  private save() {
    try {
      // Only explicit setup and session writes may change onboarding and active selections.
      const { ui, onboardingCompleted, activeGameId, selectedInstrumentIds, selectedLayoutIds, midiInputPortId, midiSources, midiTranscription, ...settings } = this.settings;
      api.settings.updateSettings(settings).catch((error) => console.error('[SettingsStore] Save failed:', error));
      this.syncSongDefaults();
    } catch (e) {
      console.warn('[SettingsService] Save failed:', e);
    }
  }

  async saveMidiSources(midiSources: AppSettings['midiSources']) {
    await api.settings.updateSettings({ midiSources });
    this.settings.midiSources = midiSources;
  }

  /** Native writes are ordered. Remember the last successful value for each
   * field so two failed rapid edits roll all the way back to the saved value. */
  async setTranscription<K extends keyof AppSettings['midiTranscription']>(
    key: K, value: AppSettings['midiTranscription'][K],
  ): Promise<boolean> {
    const prefs = this.settings.midiTranscription;
    const entry = this.transcriptionWrites.get(key) ?? { saved: prefs[key], pending: 0 };
    this.transcriptionWrites.set(key, entry);
    entry.pending++;
    prefs[key] = value;
    // Svelte wraps array preferences in proxies. Compare with the stored
    // reference when a failed write needs to undo this particular edit.
    const applied = prefs[key];
    try {
      if (!await api.settings.updateSettings({ midiTranscription: { [key]: value } })) {
        throw new Error(t('converter.preferenceError'));
      }
      entry.saved = value;
      return true;
    } catch (error) {
      if (entry.pending === 1 && prefs[key] === applied) {
        prefs[key] = entry.saved as AppSettings['midiTranscription'][K];
      }
      notificationCenter.error(t('converter.preferenceError'), String(error));
      return false;
    } finally {
      if (--entry.pending === 0) this.transcriptionWrites.delete(key);
    }
  }

  async setAlert(key: keyof AppSettings['alerts'], enabled: boolean) {
    const previous = this.settings.alerts[key];
    const alerts = { ...this.settings.alerts, [key]: enabled };
    this.settings.alerts = alerts;
    try {
      if (!await api.settings.updateSettings({ alerts })) throw new Error(t('settings.saveAlertFailed'));
      return true;
    } catch (error) {
      if (this.settings.alerts[key] === enabled) this.settings.alerts[key] = previous;
      notificationCenter.error(t('common.error'), String(error));
      return false;
    }
  }

  private async saveOverlapSettings(patch: Partial<OverlapSettings>) {
    this.pendingOverlapSettings = { ...this.pendingOverlapSettings, ...patch };
    if (this.savingOverlapBehavior) return;
    this.savingOverlapBehavior = true;
    try {
      // Keep one native write in flight and replace queued switches with the
      // latest values. Editing overlap settings must not resync song defaults or locations.
      while (this.pendingOverlapSettings !== null) {
        const settings = this.pendingOverlapSettings;
        this.pendingOverlapSettings = null;
        try {
          await api.settings.updateSettings(settings);
        } catch (error) {
          console.error('[SettingsStore] Save overlap behavior failed:', error);
        }
      }
    } finally {
      this.savingOverlapBehavior = false;
    }
  }

  applyAccent(accent: AccentSettings) {
    this.settings.ui = { ...this.settings.ui, ...accent };
    themeStore.setAccentColor(accent.accentColor);
    saveUiPreferences(accent);
  }

  update<K extends keyof AppSettings>(key: K, value: AppSettings[K]) {
    if (key === 'repressGapMs') value = normalizeRepressGapMs(value) as AppSettings[K];
    if ((key === 'overlapBehavior' || key === 'repressGapMs') && this.settings[key] === value) return;
    this.settings[key] = value;
    if (key === 'overlapBehavior' || key === 'repressGapMs') {
      void this.saveOverlapSettings({ [key]: value });
      return;
    }
    if (key === 'theme' && typeof value === 'string') {
      themeStore.setTheme(value);
    } else if (key === 'autoEnableListenMode' && typeof value === 'boolean') {
      this.onAutoEnableListenModeChanged?.(value);
    } else if (key === 'doNotRepeatPlayedSongs' && typeof value === 'boolean') {
      this.onDoNotRepeatPlayedSongsChanged?.(value);
    } else if (key === 'hotkeysEnabled') {
      this.syncHotkeys();
    } else if (key === 'autoCheckUpdates' || key === 'updateCheckFrequency' || key === 'autoDownloadUpdates' || key === 'includeBetaUpdates') {
      updateStore.configureTimer(this.settings);
    } else if (key === 'telemetryOptIn') {
      telemetry.setEnabled(this.settings.onboardingCompleted && value as boolean);
    } else if (key === 'crashLogVerbosity') {
      logger.setVerbosity(value as number);
    } else if (key === 'debugModeEnabled') {
      logger.setDebugMode(value as boolean);
    }
    this.save();
    if (key === 'midiFolder' || key === 'autoScanMidiFolder') void this.syncMidiFolder();
    if (key === 'cacheAutoClean' || key === 'cacheMaxSizeMb') void this.refreshStorage();
  }

  updateMultiple(partial: Partial<AppSettings>) {
    this.settings = { ...this.settings, ...partial };
    if (partial.theme) {
      themeStore.setTheme(partial.theme);
    }
    this.save();
    if ('midiFolder' in partial || 'autoScanMidiFolder' in partial) void this.syncMidiFolder();
  }

  // --- Hotkeys ---

  updateHotkey<K extends HotkeyGroup>(group: K, updated: AppSettings[K][number]) {
    const index = this.settings[group].findIndex(h => h.action === updated.action);
    if (index < 0) return;
    this.settings[group][index] = updated;
    this.save();
    if (group === 'hotkeys') void this.syncHotkeys();
  }

  clearHotkey<K extends HotkeyGroup>(group: K, hotkey: AppSettings[K][number]) {
    this.updateHotkey(group, { ...hotkey, key: '', ctrl: false, alt: false, shift: false, meta: false });
  }

  resetHotkeys() {
    this.isResettingHotkeys = true;
    const defaults = createDefaultSettings();
    this.settings.hotkeys = defaults.hotkeys;
    this.settings.inAppHotkeys = defaults.inAppHotkeys;
    this.settings.pianoRollHotkeys = defaults.pianoRollHotkeys;
    this.settings.sheetHotkeys = defaults.sheetHotkeys;
    this.save();
    this.syncHotkeys();
    notificationCenter.info(t('settings.toastTitleHotkeysReset'), t('settings.toastHotkeysResetSuccess'));
    setTimeout(() => {
      this.isResettingHotkeys = false;
    }, 600);
  }

  // --- Game Locations ---

  setGameLocation(gameId: string, path: string) {
    this.settings.gameLocations = {
      ...this.settings.gameLocations,
      [gameId]: path
    };
    api.games.setGameLocation(gameId, path).catch(() => {});
    this.save();
  }

  clearGameLocation(gameId: string) {
    const updated = { ...this.settings.gameLocations };
    delete updated[gameId];
    this.settings.gameLocations = updated;
    api.games.setGameLocation(gameId, '').catch(() => {});
    this.save();
  }

  // --- MIDI Folder ---

  get midiFolderReady() {
    return this.folderSync;
  }

  syncMidiFolder() {
    const folder = this.settings.autoScanMidiFolder ? this.settings.midiFolder.trim() : '';
    // Serialize folder changes so a slow scan cannot leave an older watcher active.
    this.folderSync = this.folderSync.then(async () => {
      await api.songs.watchFolder(folder || null);
      if (folder) await api.songs.scanFolder(folder, { includeSongs: false });
    }).catch((error) => {
      console.error('[SettingsStore] Failed to monitor MIDI folder:', error);
      notificationCenter.error(t('common.error'), String(error));
    });
    return this.folderSync;
  }

  async browseMidiFolder() {
    try {
      const folder = await api.settings.browseFolder();
      if (folder) {
        this.update('midiFolder', folder);
        notificationCenter.success(t('settings.toastTitleBrowse'), folder);
      }
    } catch {
      notificationCenter.info(t('settings.toastTitleBrowse'), t('settings.toastBrowseFolder'));
    }
  }

  async openMidiFolder() {
    await api.settings.openFolderInExplorer(this.settings.midiFolder);
    notificationCenter.info(t('settings.openInExplorer'), this.settings.midiFolder || t('settings.noFolderSelected'));
  }

  async scanMidiFolder() {
    if (this.isScanningFolder) return;
    this.isScanningFolder = true;
    try {
      const res = await api.songs.scanFolder(this.settings.midiFolder || undefined);
      const count = res?.length ?? 0;
      notificationCenter.success(t('settings.toastTitleScan'), t('settings.toastScanComplete', { count }));
    } catch (error) {
      notificationCenter.error(t('common.error'), String(error));
    } finally {
      setTimeout(() => {
        this.isScanningFolder = false;
      }, 1000);
    }
  }

  clearMidiFolder() {
    this.update('midiFolder', '');
    notificationCenter.info(t('settings.clearFolder'), t('settings.noFolderSelected'));
  }

  // --- Data Location ---

  openDataFolder() {
    api.settings.openFolderInExplorer(this.dataLocationPath);
    notificationCenter.info(t('settings.dataLocation'), this.dataLocationPath);
  }

  // --- Storage ---

  async refreshStorage() {
    const request = ++this.storageRequest;
    this.storageLoading = true;
    this.storageError = '';
    try {
      const usage = await api.settings.getStorageUsage();
      if (request === this.storageRequest) this.storageUsage = usage;
    } catch (error) {
      if (request === this.storageRequest) this.storageError = String(error);
    } finally {
      if (request === this.storageRequest) this.storageLoading = false;
    }
  }

  async clearCache() {
    if (this.isClearingCache) return;
    this.isClearingCache = true;
    ++this.storageRequest; // Ignore any scan started before this cleanup.
    try {
      // The WebView can have cached resources even when its disk usage reads zero.
      const [webview, discover] = await Promise.allSettled([
        api.settings.clearWebViewCache(),
        api.settings.clearDiscoverCache(),
      ]);
      if (webview.status === 'fulfilled' && discover.status === 'fulfilled') {
        notificationCenter.success(t('settings.toastTitleCache'), discover.value
          ? t('settings.toastCacheCleared', { size: (discover.value / (1024 * 1024)).toFixed(2) })
          : t('settings.webViewCacheCleared'));
      } else {
        const failures = [];
        if (webview.status === 'rejected') failures.push(`${t('settings.webViewCacheSize')} ${webview.reason}`);
        if (discover.status === 'rejected') failures.push(`${t('settings.discoverCacheSize')} ${discover.reason}`);
        notificationCenter.error(t('settings.clearCache'), failures.join('\n'));
      }
    } catch (error) {
      notificationCenter.error(t('common.error'), String(error));
    } finally {
      await this.refreshStorage();
      this.isClearingCache = false;
    }
  }

  // --- Version & Updates ---

  async checkForUpdates() {
    return updateStore.checkForUpdates(true);
  }

  // --- Debug Mode ---

  toggleDebugMode() {
    this.update('debugModeEnabled', !this.settings.debugModeEnabled);
  }

  // --- Resets ---

  resetSongDefaults() {
    this.isResettingSongDefaults = true;
    this.settings.defaultBaseKeyOffset = DEFAULT_APP_SETTINGS.defaultBaseKeyOffset;
    this.settings.defaultKeyOffset = DEFAULT_APP_SETTINGS.defaultKeyOffset;
    this.settings.autoDetectBaseKey = DEFAULT_APP_SETTINGS.autoDetectBaseKey;
    this.settings.fetchSongDetailsFromSources = DEFAULT_APP_SETTINGS.fetchSongDetailsFromSources;
    this.settings.resolveSongDetailsFromFilename = DEFAULT_APP_SETTINGS.resolveSongDetailsFromFilename;
    this.settings.defaultTranspose = DEFAULT_APP_SETTINGS.defaultTranspose;
    this.settings.defaultSpeed = DEFAULT_APP_SETTINGS.defaultSpeed;
    this.save();
    notificationCenter.info(t('settings.toastTitleSongReset'), t('settings.toastSongResetSuccess'));
    setTimeout(() => {
      this.isResettingSongDefaults = false;
    }, 600);
  }

  resetNotesDefaults() {
    this.isResettingNotesDefaults = true;
    this.settings.defaultHoldNotes = DEFAULT_APP_SETTINGS.defaultHoldNotes;
    this.settings.defaultTapThresholdMs = DEFAULT_APP_SETTINGS.defaultTapThresholdMs;
    this.settings.defaultMergeNotes = DEFAULT_APP_SETTINGS.defaultMergeNotes;
    this.settings.defaultMergeToleranceMs = DEFAULT_APP_SETTINGS.defaultMergeToleranceMs;
    this.save();
    notificationCenter.info(t('settings.toastTitleNotesReset'), t('settings.toastNotesResetSuccess'));
    setTimeout(() => {
      this.isResettingNotesDefaults = false;
    }, 600);
  }

  async resetAllDefaults() {
    this.isResettingAll = true;
    this.pendingOverlapSettings = null;
    try {
      if (!await api.settings.resetSettings()) throw new Error(t('settings.resetDefaultsFailed'));
      // The combined snapshot retains the session, game selections and completion flags.
      const saved = await api.settings.getSettings();
      this.settings = { ...createDefaultSettings(), onboardingCompleted: this.settings.onboardingCompleted, ...saved };
      this.settings.autoCorrectThreshold = getDefaultAutoCorrectThreshold(this.autoCorrectThresholdTicks);
      this.save();
      this.syncHotkeys();
      void this.syncMidiFolder();
      themeStore.setTheme(this.settings.theme);
      themeStore.setAccentColor(accentSettings(this.settings.ui).accentColor);
      this.onDoNotRepeatPlayedSongsChanged?.(this.settings.doNotRepeatPlayedSongs);
      updateStore.configureTimer(this.settings, false);
      logger.setVerbosity(this.settings.crashLogVerbosity);
      logger.setDebugMode(this.settings.debugModeEnabled);
      await telemetry.setEnabled(this.settings.telemetryOptIn);
      return true;
    } catch (error) {
      notificationCenter.error(t('common.error'), String(error));
      return false;
    } finally {
      this.isResettingAll = false;
    }
  }
}

export const settingsStore = new SettingsStore();
