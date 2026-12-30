import { DEFAULT_APP_SETTINGS, DEFAULT_UI_PREFERENCES } from '../../../shared/defaults/settings.js';
import { loadUiPreferences, saveUiPreferences, flushUiPreferences } from '../backend/preferences.js';
import { normalizePlayback } from '../utils/sessionPreferences.js';
import type { AppSettings, MacosPermissionState, UiPreferences } from '../../../shared/types/settings.js';
import type { MidiFile, MidiTrack, TransposeMode, KeyChangeMarker } from '../../../shared/types/midi.js';
import type { PlaybackStatus } from '../../../shared/types/playback.js';
import type { MediaControlAction } from '../../../shared/types/mediaControls.js';
import type { GameInfo } from '../../../shared/types/games.js';
import type { ArrangementState, SongSettingsContext } from '../../../shared/types/ipc.js';
import { api, isTauri, loadedMidiToMidiFile, type RawLoadedMidiFile } from '../backend/index.js';
import { getKeyNoteName, getMarkerNoteDisplay, formatSignedOffset } from '../utils/musicConstants.js';
import { sortLibrarySongs } from '../utils/libraryOrdering.js';
import { notificationCenter } from '../ui/notificationCenter.svelte';
import { PlaybackPositionGate } from '../utils/playbackPosition.js';
import { isAccessibilityError, permissionAlertKey, readMacosPermissions } from '../utils/accessibility.js';
import { uiStore } from './uiStore.svelte.js';
import { conversionProtection } from './conversionProtection.js';
import { gameStore } from './gameStore.svelte.js';
import { libraryStore } from './libraryStore.svelte.js';
import { settingsStore } from './settingsStore.svelte.js';
import { t } from '../i18n';

const STOCK_SOUND_FONTS = {
  default: 'GeneralUser GS.sf2',
  legacy: 'Roland GM.sf2',
};

export interface AutoplayQueueItem {
  uid: string;
  song: MidiFile;
  played: boolean;
  sourcePlaylistId?: string | null;
}

class PlaybackStore {
  // ==========================================
  // Core Playback State
  // ==========================================
  status = $state<PlaybackStatus>('Stopped');
  currentTimeSeconds = $state<number>(0);
  playbackSpeed = $state<number>(DEFAULT_APP_SETTINGS.defaultSpeed);
  volume = $state<number>(DEFAULT_UI_PREFERENCES.playback.volume);
  baseKeyOffset = $state<number>(DEFAULT_APP_SETTINGS.defaultBaseKeyOffset);
  transposeMode = $state<TransposeMode>(DEFAULT_APP_SETTINGS.defaultTranspose);
  holdNotes = $state<boolean>(DEFAULT_APP_SETTINGS.defaultHoldNotes);
  tapThresholdMs = $state<number>(DEFAULT_APP_SETTINGS.defaultTapThresholdMs);
  mergeNotes = $state<boolean>(DEFAULT_APP_SETTINGS.defaultMergeNotes);
  mergeToleranceMs = $state<number>(DEFAULT_APP_SETTINGS.defaultMergeToleranceMs);
  chordDetectionMilliseconds = $state<number>(DEFAULT_APP_SETTINGS.defaultChordDetectionMilliseconds);
  enableKeyChangeMarkers = $state<boolean>(DEFAULT_APP_SETTINGS.defaultEnableKeyChangeMarkers);
  isShuffled = $state<boolean>(DEFAULT_UI_PREFERENCES.playback.isShuffled);
  isAutoplay = $state<boolean>(DEFAULT_UI_PREFERENCES.playback.isAutoplay);
  autoplaySourcePlaylistId = $state<string | null>(DEFAULT_UI_PREFERENCES.playback.autoplaySourcePlaylistId);
  loopMode = $state<'off' | 'all' | 'single'>(DEFAULT_UI_PREFERENCES.playback.loopMode);
  isListenMode = $state<boolean>(DEFAULT_UI_PREFERENCES.playback.isListenMode);
  listenModeLocked = $state(false);
  private permissionHistory: MacosPermissionState = {};
  private permissionRevision = 0;
  private permissionOffered = new Set<keyof AppSettings['alerts']>();
  synthMode = $state<'adapted' | 'raw'>(DEFAULT_UI_PREFERENCES.playback.synthMode);
  trackVolumes = $state<Record<number, number>>({});
  private trackSolo = $state.raw<{ index: number; previousMutes: Set<number> } | null>(null);
  soundFontId = $state<string>('default');
  soundFontGapFilling = $state(true);
  soundFontOrder = $state<string[]>(['default', 'legacy']);
  soundFontBusy = $state(false);
  availableSoundFonts = $state<string[]>([]);
  availablePresetSoundFonts = $state<string[]>(Object.keys(STOCK_SOUND_FONTS));
  customSoundFontPath = $state<string>('');
  customSoundFontName = $state<string>('General User');

  // Active playing notes for visualizers (piano keys / card glow / piano roll)
  arrangement = $state<ArrangementState | null>(null);
  activeNotes = $state<{ pitch: number; trackId: number }[]>([]);
  private instrumentVisualListeners = new Set<() => void>();

  onInstrumentVisualUpdate(listener: () => void) {
    this.instrumentVisualListeners.add(listener);
    return () => { this.instrumentVisualListeners.delete(listener); };
  }

  // Queue & Active Track
  queue = $state<MidiFile[]>([]);
  autoplayQueue = $state<AutoplayQueueItem[]>([]);
  activeQueueIndex = $state<number>(-1);
  activeTrackSource = $state<'queue' | 'autoplay' | null>(null);
  activeAutoplayUid = $state<string | null>(null);
  queuePlaylistId = $state<string | null>(null);
  playedSongIds = $state<string[]>([]);
  activeSong = $state<MidiFile | null>(null);
  isChangingSongContext = $state(false);
  private loadedSongContext: SongSettingsContext | null = null;
  private contextRevision = 0;
  private contextRefresh: Promise<void> = Promise.resolve();
  historyStack = $state<MidiFile[]>([]);
  private historyLocations: Array<{ source: 'queue' | 'autoplay'; autoplayUid: string | null }> = [];
  shuffledQueue = $state<MidiFile[]>([]);
  private dismissedAutoplayIds = new Set<string>();
  private queueResumeIndex: number | null = null;
  private autoplaySeq = 0;
  private _songFinishTimer: any = null;
  private _currentLoadedPath: string | null = null;
  private pendingReplacement: { song: MidiFile; previousKey: number } | null = null;
  private _engineSettingsSynced = false;
  private _enginePositionSynced = false;
  private _transitioningPlayRequest: number | null = null;
  private queueWrites: Promise<void> = Promise.resolve();
  private queueWriteError: unknown = null;
  private retryShuffleOnly = false;
  private queueRevision = 0;
  private queueReadId = 0;
  private nextAfterRemovalId: string | null = null;
  private playRequestRevision = 0;
  private removedActiveSongId: string | null = null;
  private lastSessionSnapshot = '';

  // Derived properties
  get keyOffset() {
    return this.activeSong?.keyOffset ?? 0;
  }

  // Pads infer harmony from the full register. Keep the song's saved
  // keyboard setting intact when switching between layouts.
  get effectiveTransposeMode(): TransposeMode {
    return gameStore.isChordPadsMode ? 'Ignore' : this.transposeMode;
  }

  get isAutoCorrectActive() {
    if (!this.activeSong || this.effectiveTransposeMode !== 'Smart') return false;
    const threshold = settingsStore.settings.autoCorrectThreshold;
    const instrument = gameStore.activeInstrument;
    const keyCount = instrument?.keyCount ?? instrument?.notes?.length ?? 0;
    // Only apply the detected base to instruments covered by auto-correction.
    return threshold > 0 && keyCount > 0 && keyCount <= threshold;
  }

  get keyOffsetBase() {
    return this.isAutoCorrectActive ? this.baseKeyOffset : 0;
  }

  get effectiveKeyOffset() {
    return this.keyOffset + this.keyOffsetBase;
  }

  get activeKeyMarker(): KeyChangeMarker | null {
    if (!this.enableKeyChangeMarkers) return null;
    const timeMs = this.currentTimeSeconds * 1000;
    let active: KeyChangeMarker | null = null;
    for (const marker of this.activeSong?.keyMarkers ?? []) {
      if (marker.timeMs <= timeMs && (!active || marker.timeMs >= active.timeMs)) active = marker;
    }
    return active;
  }

  get currentKey() {
    const marker = this.activeKeyMarker;
    return { marker, offset: marker?.keyOffset ?? this.effectiveKeyOffset };
  }

  get activeKeyAdjustment() {
    const key = this.currentKey;
    // Show Smart's indicator only while the threshold allows auto-correction.
    return key.marker || this.isAutoCorrectActive ? key : null;
  }

  isPlaying = $derived(this.status === 'Playing');
  isPaused = $derived(this.status === 'Paused');
  windowTitle = $derived.by(() => {
    const appName = t('titleBar.appName');
    if (this.isPlaying && this.activeSong) {
      const title = this.activeSong.title?.trim();
      const artist = this.activeSong.artist?.trim();
      const hasArtist = Boolean(
        artist &&
        artist !== 'Unknown Artist' &&
        artist !== t('player.unknownArtist')
      );
      if (title) {
        return hasArtist ? `${title} • ${artist}` : title;
      }
    }
    return appName;
  });
  durationSeconds = $derived(
    this.activeSong
      ? (this.activeSong.durationSeconds ?? (this.activeSong.durationMs ? this.activeSong.durationMs / 1000 : 120))
      : 0
  );

  // Dynamic Playability Metrics (matching WPF TrackViewModel)
  totalNotes = $derived.by(() => {
    if (!this.activeSong?.tracks) return 0;
    return this.activeSong.tracks
      .filter(t => !this.isTrackMuted(t.index ?? (t.id ? t.id - 1 : 0)))
      .reduce((sum, t) => sum + (t.noteCount || t.notes?.length || 0), 0);
  });

  accessibleNotes = $derived.by(() => {
    if (!this.activeSong || this.totalNotes === 0) return 0;

    const activeInst = gameStore.activeInstrument;
    const keyOffset = this.effectiveKeyOffset;
    const transpose = this.effectiveTransposeMode;

    const minMidi = activeInst?.minMidiNote ?? 48;
    const maxMidi = activeInst?.maxMidiNote ?? 83;
    const availableSet = new Set<number>();

    if (activeInst?.keyCount === 21) {
      const intervals = [0, 2, 4, 5, 7, 9, 11];
      for (let oct = 0; oct < 3; oct++) {
        for (const int of intervals) {
          const note = minMidi + oct * 12 + int;
          if (note <= maxMidi) availableSet.add(note);
        }
      }
    } else {
      for (let n = minMidi; n <= maxMidi; n++) {
        availableSet.add(n);
      }
    }

    if (this.activeSong.notes && this.activeSong.notes.length > 0) {
      let accessible = 0;
      for (const note of this.activeSong.notes) {
        const trkIdx = note.trackIndex ?? (note.trackId ? note.trackId - 1 : 0);
        if (this.isTrackMuted(trkIdx)) continue;

        const noteNumber = (note.pitch ?? note.noteNumber ?? 60) + keyOffset;
        if (transpose === 'Ignore') {
          if (availableSet.has(noteNumber)) accessible++;
        } else if (transpose === 'Up' || transpose === 'Down') {
          let folded = noteNumber;
          while (folded < minMidi) folded += 12;
          while (folded > maxMidi) folded -= 12;
          if (availableSet.has(folded)) accessible++;
        } else {
          accessible++;
        }
      }
      return accessible;
    }

    let totalAccessible = 0;
    for (const track of this.activeSong.tracks) {
      const trkIdx = track.index ?? (track.id ? track.id - 1 : 0);
      if (this.isTrackMuted(trkIdx)) continue;
      const count = track.noteCount || track.notes?.length || 0;
      const pct = (track.playablePercentage ?? 100) / 100;
      totalAccessible += Math.round(count * pct);
    }
    return totalAccessible;
  });

  playablePercentage = $derived.by(() => {
    if (this.totalNotes === 0) return 100;
    return Math.min(100, Math.max(0, (this.accessibleNotes / this.totalNotes) * 100));
  });

  getTrackPlayablePercentage(track: MidiTrack): number {
    const total = track.noteCount || track.notes?.length || 0;
    if (total === 0) return 100;

    const activeInst = gameStore.activeInstrument;
    const keyOffset = this.effectiveKeyOffset;
    const transpose = this.effectiveTransposeMode;

    const minMidi = activeInst?.minMidiNote ?? 48;
    const maxMidi = activeInst?.maxMidiNote ?? 83;
    const availableSet = new Set<number>();

    if (activeInst?.keyCount === 21) {
      const intervals = [0, 2, 4, 5, 7, 9, 11];
      for (let oct = 0; oct < 3; oct++) {
        for (const int of intervals) {
          const note = minMidi + oct * 12 + int;
          if (note <= maxMidi) availableSet.add(note);
        }
      }
    } else {
      for (let n = minMidi; n <= maxMidi; n++) {
        availableSet.add(n);
      }
    }

    const trackNotes = track.notes || this.activeSong?.notes?.filter(n => (n.trackIndex ?? (n.trackId ? n.trackId - 1 : 0)) === track.index) || [];
    if (trackNotes.length > 0) {
      let accessible = 0;
      for (const note of trackNotes) {
        const noteNumber = (note.pitch ?? note.noteNumber ?? 60) + keyOffset;
        if (transpose === 'Ignore') {
          if (availableSet.has(noteNumber)) accessible++;
        } else if (transpose === 'Up' || transpose === 'Down') {
          let folded = noteNumber;
          while (folded < minMidi) folded += 12;
          while (folded > maxMidi) folded -= 12;
          if (availableSet.has(folded)) accessible++;
        } else {
          accessible++;
        }
      }
      return Math.round((accessible / trackNotes.length) * 100);
    }

    return track.playablePercentage ?? 100;
  }

  // Pedals
  pedals = $state({
    enabled: DEFAULT_UI_PREFERENCES.pedalsEnabled,
    sustain: false,
    sostenuto: false,
    unaCorda: false,
  });

  supportsPedals = $derived.by(() => {
    if (!gameStore.activeGame) return true;
    const instruments = gameStore.activeGame.instruments;
    if (!instruments || instruments.length === 0) return true;
    return instruments.some(inst => inst.supportsSustain);
  });

  togglePedals() {
    if (!this.supportsPedals) return;
    this.pedals.enabled = !this.pedals.enabled;
    saveUiPreferences({ pedalsEnabled: this.pedals.enabled });
  }

  // Key Change Markers State
  selectedMarkerId = $state<string | null>(null);
  selectedKeyOffset = $state<number>(0);
  selectedMarker = $derived(
    this.activeSong?.keyMarkers?.find(m => m.id === this.selectedMarkerId) ?? null
  );

  private positionGate = new PlaybackPositionGate();
  private pendingSeek: { seconds: number; id: number } | null = null;
  private seekTimer: ReturnType<typeof setTimeout> | null = null;
  private pendingSeekCompletions: (() => void)[] = [];
  isScrubbing = $state(false);
  seekRevision = $state(0);

  cancelSeekAnim() {
    this.pendingSeek = null;
    if (this.seekTimer) clearTimeout(this.seekTimer);
    this.seekTimer = null;
    this.positionGate.reset();
    for (const complete of this.pendingSeekCompletions.splice(0)) complete();
  }

  beginScrub() {
    this.isScrubbing = true;
  }

  endScrub() {
    if (!this.isScrubbing) return;
    this.isScrubbing = false;
    void this.seek(this.currentTimeSeconds, { immediate: true });
  }

  async initialize(onProgress?: (status: string) => void, onSpeedShortcut?: (action: 'SpeedUp' | 'SpeedDown') => Promise<void>) {
    try {
      this.disposeListeners();
      const gen = this.listenerGeneration;
      onProgress?.('startup.interface');
      await uiStore.init();
      onProgress?.('startup.songsAndGames');
      await gameStore.init();
      await settingsStore.midiFolderReady;
      libraryStore.onSongsUnavailable = async (ids) => {
        await this.prepareSongRemoval(ids);
      };
      libraryStore.onMetadataReloaded = songs => this.refreshLibraryMetadata(songs);
      await libraryStore.init();
      this.registerListener(gameStore.onSettingsContextChange(() => {
        void this.refreshSongSettingsContext().catch(error => {
          notificationCenter.error('Unable to load song settings', String(error));
        });
      }));
      settingsStore.onDoNotRepeatPlayedSongsChanged = () => {
        this.refreshAutoplayLookahead();
      };

      onProgress?.('startup.player');
      // Subscribe to backend events
      this.registerListener(api.playback.onArrangement?.(state => {
        this.arrangement = state;
        this.instrumentVisualListeners.forEach(listener => listener());
      }));
      this.registerListener(api.playback.onTimeUpdate((position) => {
        if (this._transitioningPlayRequest === this.playRequestRevision) return;
        if (!this.positionGate.accepts(position) || this.isScrubbing) return;
        // Ignore stale engine updates if the active song does not match what the engine has loaded
        if (isTauri && this._currentLoadedPath !== this.activeSong?.filePath) return;
        this.currentTimeSeconds = position.timeMs / 1000;
      }));

      if (api.playback.onTrackNoteEvent) {
        this.registerListener(api.playback.onTrackNoteEvent((trackNotes) => {
          if (!trackNotes || trackNotes.length === 0) {
            this.activeNotes = [];
          } else {
            this.activeNotes = trackNotes.map(n => ({ pitch: n.pitch, trackId: n.trackIndex }));
          }
          this.instrumentVisualListeners.forEach(listener => listener());
        }));
      }

      this.registerListener(api.playback.onPedalState((state) => {
        this.pedals.sustain = state.sustain;
        this.pedals.sostenuto = state.sostenuto;
        this.pedals.unaCorda = state.unaCorda;
      }));

      this.registerListener(api.playback.onNoteEvent((activePitches) => {
        if (!api.playback.onTrackNoteEvent) {
          if (!activePitches || activePitches.length === 0) {
            this.activeNotes = [];
          } else {
            this.activeNotes = activePitches.map((p, idx) => ({ pitch: p, trackId: (idx % 3) + 1 }));
          }
          this.instrumentVisualListeners.forEach(listener => listener());
        }
      }));

      this.registerListener(api.playback.onStateChanged((status) => {
        if (status === 'Stopped' && this._transitioningPlayRequest === this.playRequestRevision) return;
        this.status = status;
        if (status === 'Stopped') this.applyPendingReplacement();
      }));

      if (typeof window !== 'undefined' && ('__TAURI_INTERNALS__' in window || '__TAURI__' in window)) {
        import('@tauri-apps/api/event').then(async ({ listen }) => {
          const unsubs = await Promise.all([
            listen('playback:accessibility_required', () => void this.handleAccessibilityFailure()),
            listen<RawLoadedMidiFile>('playback:song_loaded', (event) => {
              if (event.payload) {
                const loadedSong = loadedMidiToMidiFile(event.payload);
                if (this._currentLoadedPath !== loadedSong.filePath) {
                  this._currentLoadedPath = loadedSong.filePath;
                  this._engineSettingsSynced = false;
                  this._enginePositionSynced = false;
                }
                if (this.activeSong && (this.activeSong.id === loadedSong.id || this.activeSong.filePath === loadedSong.filePath)) {
                  this.applySongNotes(loadedSong);
                  void this.syncTrackSettings().catch(console.error);
                }
              }
            }),
            listen('playback:finished', () => {
              if (this._songFinishTimer) clearTimeout(this._songFinishTimer);
              this._songFinishTimer = setTimeout(() => {
                this.handleSongFinished().catch(console.error);
              }, 800);
            }),
            listen('playback:next', () => {
              this.nextTrack(true).catch(console.error);
            }),
            listen('playback:prev', () => {
              this.prevTrack().catch(console.error);
            }),
            listen('playback:toggle_play', () => {
              this.togglePlay().catch(console.error);
            }),
            listen('playback:speed_up', () => {
              (onSpeedShortcut ? onSpeedShortcut('SpeedUp') : this.increaseSpeed()).catch(console.error);
            }),
            listen('playback:speed_down', () => {
              (onSpeedShortcut ? onSpeedShortcut('SpeedDown') : this.decreaseSpeed()).catch(console.error);
            }),
            listen('converter:dismiss', () => { conversionProtection.interrupt(); }),
            listen('playback:panic', () => {
              this.stop().catch(console.error);
            }),
            listen('queue:updated', () => {
              this.loadQueueFromDb().catch(console.error);
            }),
          ]);
          if (this.listenerGeneration !== gen) {
            for (const unsub of unsubs) {
              try { unsub(); } catch { /* ignore */ }
            }
          } else {
            for (const unsub of unsubs) {
              this.registerListener(unsub);
            }
          }
        }).catch(console.error);
      }

      onProgress?.('startup.queue');
      await this.loadQueueFromDb();
      this.loadedSongContext = gameStore.songSettingsContext;

      onProgress?.('startup.preferences');
      const preferences = await loadUiPreferences();
      this.stopSoundFontMonitoring();
      this.removeSoundFontListener = api.playback.onSoundFontsChanged(() => {
        void this.applySoundFontConfiguration().catch(error => {
          notificationCenter.error(t('settings.soundFontLoadFailed'), String(error));
        });
      });
      await this.restoreSession(preferences);
      if (!await gameStore.hasPlaybackMapping()) this.notifyMissingLayout();

      // Subscribe to process monitor updates for mid-playback focus loss or process exit
      this.registerListener(gameStore.onGameStatusChange((activeGame) => {
        if (activeGame) this.handleGameStatusUpdate(activeGame);
      }));
    } catch (e) {
      console.warn('PlaybackState initialize fallback:', e);
    }
  }

  async restoreSession(preferences: UiPreferences) {
    const saved = normalizePlayback(preferences.playback ?? {});
    this.pedals.enabled = preferences.pedalsEnabled ?? DEFAULT_UI_PREFERENCES.pedalsEnabled;
    this.volume = saved.volume;
    this.isListenMode = saved.isListenMode;
    if (settingsStore.isMacOS) {
      this.permissionHistory = { ...preferences.macosPermissions };
      await this.refreshMacosPermissions('startup');
    }
    this.synthMode = saved.synthMode;
    this.soundFontGapFilling = saved.soundFontGapFilling;
    this.soundFontOrder = saved.soundFontOrder;
    this.soundFontId = saved.soundFontId;
    this.isShuffled = saved.isShuffled;
    this.isAutoplay = saved.isAutoplay;
    this.autoplaySourcePlaylistId = saved.autoplaySourcePlaylistId
      && libraryStore.playlists.some(playlist => playlist.id === saved.autoplaySourcePlaylistId)
      ? saved.autoplaySourcePlaylistId : null;
    this.loopMode = saved.loopMode;
    this.queuePlaylistId = libraryStore.playlists.some(playlist => playlist.id === saved.queuePlaylistId)
      ? saved.queuePlaylistId : null;
    const playlistId = preferences.selectedPlaylistId;
    libraryStore.selectedPlaylistId = libraryStore.playlists.some(playlist => playlist.id === playlistId)
      ? playlistId! : DEFAULT_UI_PREFERENCES.selectedPlaylistId;

    this.autoplayQueue = [];
    this.activeAutoplayUid = null;
    this.queueResumeIndex = null;
    this.playedSongIds = [];
    this.dismissedAutoplayIds.clear();
    this.historyLocations = [];

    this.restoreShuffledQueue();
    const restoredSong = saved.activeSongId
      ? [...this.queue, ...libraryStore.songs].find(song => song.id === saved.activeSongId && !song.isMissing)
      : null;
    if (restoredSong) this.loadSong(restoredSong, { restoreViewport: true });
    else {
      if (this.activeSong) this.clearActiveSongState();
      this.holdNotes = settingsStore.settings.defaultHoldNotes;
      this.tapThresholdMs = settingsStore.settings.defaultTapThresholdMs;
      this.mergeNotes = settingsStore.settings.defaultMergeNotes ?? DEFAULT_APP_SETTINGS.defaultMergeNotes;
      this.mergeToleranceMs = settingsStore.settings.defaultMergeToleranceMs ?? DEFAULT_APP_SETTINGS.defaultMergeToleranceMs;
      this.chordDetectionMilliseconds = settingsStore.settings.defaultChordDetectionMilliseconds ?? DEFAULT_APP_SETTINGS.defaultChordDetectionMilliseconds;
    }
    this.currentTimeSeconds = restoredSong ? Math.min(saved.positionSeconds, this.durationSeconds) : 0;
    this.syncQueueIndex();
    this.activeTrackSource = this.activeSong && this.queue.some(song => song.id === this.activeSong!.id) ? 'queue' : null;
    this.ensureAutoplayLookahead();
    // Restore a preview only; the engine loads the song and seeks when Play is pressed.
    this.status = 'Stopped';
    await Promise.all([
      api.playback.setVolume(Math.round(this.volume * 100)),
      this.syncListenMode(this.isListenMode),
      api.playback.setSynthMode(this.synthMode),
      this.syncNoteTiming(),
      this.syncNoteProcessing(),
    ]);
    await this.applySoundFontConfiguration().catch(error => {
      notificationCenter.error(t('settings.soundFontLoadFailed'), String(error));
    });
  }

  persistSession(positionSeconds: number, force = false) {
    const playback = {
      activeSongId: this.activeSong?.id ?? null,
      positionSeconds,
      queuePlaylistId: this.queuePlaylistId,
      isShuffled: this.isShuffled,
      isAutoplay: this.isAutoplay,
      autoplaySourcePlaylistId: this.autoplaySourcePlaylistId,
      loopMode: this.loopMode,
      isListenMode: this.isListenMode,
      synthMode: this.synthMode,
      soundFontGapFilling: this.soundFontGapFilling,
      soundFontOrder: [...this.soundFontOrder],
      soundFontId: this.soundFontId,
      volume: this.volume,
    };
    const snapshot = JSON.stringify(playback);
    if (!force && snapshot === this.lastSessionSnapshot) return;
    this.lastSessionSnapshot = snapshot;
    saveUiPreferences({ playback });
  }

  async flushPersistence() {
    await this.soundFontWrites.catch(() => {});
    // A final settings write also drains earlier game/layout/settings writes.
    this.persistSession(this.currentTimeSeconds, true);
    await Promise.all([this.queueWrites, this.flushSongSettings(), flushUiPreferences()]);
    if (this.queueWriteError) {
      await this.persistQueue(this.retryShuffleOnly);
      if (this.queueWriteError) throw this.queueWriteError;
    }
  }

  private _saveSettingsTimer: any = null;
  private pendingSongSave: (() => Promise<void>) | null = null;
  private songSettingsWrites: Promise<void> = Promise.resolve();

  async prepareSongRemoval(ids: string[]) {
    const idSet = new Set(ids);
    this.autoplayQueue = this.autoplayQueue.filter(item => !idSet.has(item.song.id));
    this.playedSongIds = this.playedSongIds.filter(id => !idSet.has(id));
    ids.forEach(id => this.dismissedAutoplayIds.delete(id));
    if (this.activeTrackSource === 'autoplay' && this.activeSong && idSet.has(this.activeSong.id)) {
      this.activeTrackSource = null;
      this.activeAutoplayUid = null;
    }
    await Promise.all([this.queueWrites, this.flushSongSettings()]);
    if (this.queueWriteError) throw this.queueWriteError;
    if (this.activeSong && ids.includes(this.activeSong.id)) {
      await this.stop();
      this.clearActiveSongState();
    }
  }

  private clearActiveSongState() {
    this.trackSolo = null;
    this.activeSong = null;
    this.pendingReplacement = null;
    uiStore.studioFitSongId = null;
    this._currentLoadedPath = null;
    this._engineSettingsSynced = false;
    this._enginePositionSynced = false;
    this._transitioningPlayRequest = null;
    this.cancelSeekAnim();
    this.selectedMarkerId = null;
    this.trackVolumes = {};
    this.arrangement = null;
    this.isScrubbing = false;
    this.instrumentVisualListeners.forEach(listener => listener());
  }

  async prepareForUpdate() {
    this.persistSession(this.currentTimeSeconds, true);
    await Promise.all([this.stop(), this.queueWrites, this.flushSongSettings(), flushUiPreferences()]);
    if (this.queueWriteError) {
      await this.persistQueue(this.retryShuffleOnly);
      if (this.queueWriteError) throw this.queueWriteError;
    }
  }

  private flushSongSettings() {
    if (this._saveSettingsTimer) clearTimeout(this._saveSettingsTimer);
    this._saveSettingsTimer = null;
    const save = this.pendingSongSave;
    this.pendingSongSave = null;
    if (save) {
      this.songSettingsWrites = this.songSettingsWrites.then(save, save).catch(error => {
        this.pendingSongSave ??= save;
        throw error;
      });
    }
    return this.songSettingsWrites;
  }

  scheduleAutoSaveSongSettings() {
    const context = this.loadedSongContext ?? gameStore.songSettingsContext;
    if (!this.activeSong?.id || !context || this.isChangingSongContext) return;
    if (JSON.stringify(context) !== JSON.stringify(gameStore.songSettingsContext)) return;
    const song = this.activeSong;
    const scope = { kind: 'instrument' as const, ...context };
    if (this._saveSettingsTimer) {
      clearTimeout(this._saveSettingsTimer);
    }
    let transposeVal = 1;
    if (this.transposeMode === 'Ignore') transposeVal = 0;
    else if (this.transposeMode === 'Smart') transposeVal = 1;
    else if (this.transposeMode === 'Up') transposeVal = 2;
    else if (this.transposeMode === 'Down') transposeVal = 3;

    const keyChangesJson = song.keyMarkers && song.keyMarkers.length > 0
      ? JSON.stringify(song.keyMarkers.map(m => ({
          TimeMs: m.timeMs ?? Math.round((m.time ?? 0) * 1000),
          KeyOffset: m.keyOffset,
          Transpose: m.transpose ?? null,
          Label: getMarkerNoteDisplay(m.keyOffset, m.label || m.noteDisplay || m.key)
        })))
      : null;

    // Solo only affects the live mix, even when another song setting is saved.
    const disabledTracks = song.tracks
      ?.filter(t => this.trackSolo?.previousMutes.has(t.index) ?? (this.getTrackLevel(t) === 0))
      .map(t => t.index)
      .join(',') || null;

    const settings = {
      key: song.keyOffset ?? 0,
      baseKey: song.baseKey === null ? null : this.baseKeyOffset,
      transpose: transposeVal,
      disabledTracks,
      keyChanges: keyChangesJson,
      speed: this.playbackSpeed,
      bpm: song.bpmOverride ?? null,
      mergeNotes: this.mergeNotes,
      mergeMilliseconds: this.mergeToleranceMs,
      holdNotes: this.holdNotes,
      tapThresholdMs: this.tapThresholdMs,
      chordDetectionMilliseconds: this.chordDetectionMilliseconds,
      enableKeyChangeMarkers: this.enableKeyChangeMarkers,
    };
    song.disabledTracks = disabledTracks;
    this.updateSongCopies(song);
    // Snapshot before the debounce: changing songs or instruments cannot redirect this write.
    const snapshot = structuredClone(settings);
    this.pendingSongSave = async () => {
      try {
        const saved = await api.songs.saveSongSettings(song.id, snapshot, scope);
        if (!saved) throw new Error('Song settings could not be saved.');
        console.log('[PlaybackState] Auto-saved song settings for:', song.title);
      } catch (e) {
        console.error('[PlaybackState] Failed to auto-save song settings:', e);
        throw e;
      }
    };
    this._saveSettingsTimer = setTimeout(() => {
      void this.flushSongSettings().catch(() => {});
    }, 400);
  }

  loadSong(song: MidiFile, { restoreViewport = false } = {}) {
    if (this.isChangingSongContext) return;
    const replaced = this.pendingReplacement?.song.id === song.id;
    this.applyPendingReplacement(false);
    void this.flushSongSettings().catch(error => notificationCenter.error('Unable to save song settings', String(error)));
    this.loadedSongContext = gameStore.songSettingsContext;
    this.cancelSongFinish();
    this.nextAfterRemovalId = null;
    this.removedActiveSongId = null;
    this.cancelSeekAnim();
    this.selectedMarkerId = null;
    const previousSong = this.activeSong;
    this.trackSolo = null;
    this.activeSong = loadedMidiToMidiFile(song);
    if (previousSong?.id !== song.id) {
      // The time scale is independent of song length. Only pitch fitting needs the notes.
      if (!restoreViewport) uiStore.studio.zoomX = DEFAULT_UI_PREFERENCES.studio.zoomX;
      uiStore.studioFitSongId = restoreViewport ? null : song.id;
    }
    if (!replaced && !this.activeSong.notes.length && previousSong?.id === song.id && previousSong.filePath === song.filePath) {
      this.applySongNotes(previousSong);
    }
    this.applyTrackSettings(this.activeSong);
    this.currentTimeSeconds = 0;
    this.activeNotes = [];
    this.trackVolumes = {};

    if (song.baseKeyOffset !== undefined) {
      this.baseKeyOffset = song.baseKeyOffset;
    } else if (song.baseKey !== undefined) {
      this.baseKeyOffset = song.baseKey ?? 0;
    }
    if (song.transposeMode !== undefined) {
      this.transposeMode = song.transposeMode;
    }
    if (song.speed !== undefined) {
      this.playbackSpeed = song.speed;
    }
    this.mergeNotes = song.mergeNotes ?? DEFAULT_APP_SETTINGS.defaultMergeNotes;
    this.mergeToleranceMs = song.mergeToleranceMs ?? DEFAULT_APP_SETTINGS.defaultMergeToleranceMs;
    if (song.holdNotes !== undefined) {
      this.holdNotes = song.holdNotes;
    }
    this.tapThresholdMs = song.tapThresholdMs ?? DEFAULT_APP_SETTINGS.defaultTapThresholdMs;
    void this.syncNoteTiming();
    this.chordDetectionMilliseconds = song.chordDetectionMilliseconds ?? DEFAULT_APP_SETTINGS.defaultChordDetectionMilliseconds;
    // A preview selection must not reprocess the previously loaded native song.
    // Play reapplies these settings after the selected file has loaded.
    if (!isTauri || this._currentLoadedPath === song.filePath) void this.syncNoteProcessing();
    if (song.enableKeyChangeMarkers !== undefined) {
      this.enableKeyChangeMarkers = song.enableKeyChangeMarkers;
    }
    if (song.keyMarkers && song.keyMarkers.length > 0) {
      this.activeSong.keyMarkers = [...song.keyMarkers];
    } else {
      this.activeSong.keyMarkers = [];
    }
    api.playback.setKeyMarkers(this.activeSong.keyMarkers);
    api.playback.setKeyMarkersEnabled(this.enableKeyChangeMarkers);
    void this.loadSongNotes();
  }

  private applySongNotes(parsed: MidiFile) {
    const song = this.activeSong;
    if (!song) return;
    const previousTracks = new Map(song.tracks.map(track => [track.index, track]));
    song.tracks = parsed.tracks.map(track => ({
      ...track,
      // Leave defaults to the views so an unassigned track follows the current accent.
      color: previousTracks.get(track.index)?.color || track.color,
      isMuted: previousTracks.get(track.index)?.isMuted ?? track.isMuted,
      muted: previousTracks.get(track.index)?.muted ?? track.muted,
    }));
    this.applyTrackSettings(song);
    song.notes = parsed.notes;
    song.durationSeconds = parsed.durationSeconds;
    song.durationMs = parsed.durationMs;
    song.nativeBpm = parsed.nativeBpm ?? parsed.bpm;
    song.bpm = song.bpmOverride ?? song.nativeBpm;
  }

  private async loadSongNotes(replaced = false) {
    const song = this.activeSong;
    if (!isTauri || !song?.filePath || song.isMissing) return;
    if (!replaced && (song.notes.length || song.tracks.some(track => track.notes?.length))) return;
    const hash = song.fileHash;
    try {
      const parsed = await api.songs.readMidiFile(song.filePath);
      // Discard reads for a previous selection or revision of the same file.
      if (this.activeSong !== song || song.fileHash !== hash) return;
      this.applySongNotes(parsed);
    } catch (error) {
      if (this.activeSong === song && song.fileHash === hash) notificationCenter.error('Unable to load song notes', String(error));
    }
  }

  async setPlaybackSpeed(speed: number) {
    this.playbackSpeed = speed;
    if (this.activeSong) {
      this.activeSong.speed = speed;
    }
    await api.playback.setSpeed(this.enginePlaybackSpeed);
    this.scheduleAutoSaveSongSettings();
  }

  async increaseSpeed(step = 0.1) {
    const newSpeed = Math.round(Math.min(4.0, this.playbackSpeed + step) * 10) / 10;
    await this.setPlaybackSpeed(newSpeed);
    notificationCenter.info('Playback Speed', `${newSpeed.toFixed(1)}x`);
  }

  async decreaseSpeed(step = 0.1) {
    const newSpeed = Math.round(Math.max(0.1, this.playbackSpeed - step) * 10) / 10;
    await this.setPlaybackSpeed(newSpeed);
    notificationCenter.info('Playback Speed', `${newSpeed.toFixed(1)}x`);
  }

  setHoldNotes(val: boolean) {
    this.holdNotes = val;
    void this.syncNoteTiming();
    if (this.activeSong) {
      this.activeSong.holdNotes = val;
    }
    this.scheduleAutoSaveSongSettings();
  }

  setBpmOverride(value: number | null) {
    if (value !== null && (!Number.isFinite(value) || value <= 0 || value > 999)) return;
    if (this.activeSong) {
      this.activeSong.bpmOverride = value;
      this.activeSong.bpm = value ?? this.activeSong.nativeBpm ?? this.activeSong.bpm;
    }
    void api.playback.setSpeed(this.enginePlaybackSpeed)
      .catch(error => notificationCenter.error('Unable to update BPM', String(error)));
    this.scheduleAutoSaveSongSettings();
  }

  setMergeNotes(value: boolean) {
    this.mergeNotes = value;
    if (this.activeSong) this.activeSong.mergeNotes = value;
    void this.syncNoteProcessing();
    this.scheduleAutoSaveSongSettings();
  }

  setMergeToleranceMs(value: number) {
    if (!Number.isInteger(value) || value < 1 || value > 1000) return;
    this.mergeToleranceMs = value;
    if (this.activeSong) this.activeSong.mergeToleranceMs = value;
    void this.syncNoteProcessing();
    this.scheduleAutoSaveSongSettings();
  }

  private syncNoteTiming() {
    return api.playback.setNoteTiming(this.holdNotes, this.tapThresholdMs)
      .catch(error => notificationCenter.error('Unable to update note timing', String(error)));
  }

  private syncNoteProcessing() {
    // Controls and Edit can update a preview before its file replaces the engine song.
    if (isTauri && (!this.activeSong || this._currentLoadedPath !== this.activeSong.filePath)) return Promise.resolve(true);
    return api.playback.setNoteProcessing(this.mergeNotes, this.mergeToleranceMs,
      this.chordDetectionMilliseconds)
      .catch(error => notificationCenter.error('Unable to update note processing', String(error)));
  }

  setTapThresholdMs(value: number) {
    if (!Number.isInteger(value) || value < 0 || value > 10_000) return;
    this.tapThresholdMs = value;
    if (this.activeSong) this.activeSong.tapThresholdMs = value;
    void this.syncNoteTiming();
    this.scheduleAutoSaveSongSettings();
  }

  setChordDetectionMilliseconds(value: number) {
    if (!Number.isFinite(value)) return;
    this.chordDetectionMilliseconds = Math.max(0, Math.min(500, Math.round(value)));
    if (this.activeSong) this.activeSong.chordDetectionMilliseconds = this.chordDetectionMilliseconds;
    void this.syncNoteProcessing();
    this.scheduleAutoSaveSongSettings();
  }

  setKeyChangeMarkersEnabled(val: boolean) {
    this.enableKeyChangeMarkers = val;
    if (this.activeSong) {
      this.activeSong.enableKeyChangeMarkers = val;
    }
    api.playback.setKeyMarkersEnabled(val);
    this.scheduleAutoSaveSongSettings();
  }

  setBaseKeyOffset(offset: number) {
    this.baseKeyOffset = offset;
    if (this.activeSong) {
      this.activeSong.baseKeyOffset = offset;
      this.activeSong.baseKey = offset;
    }
    void this.syncKeyOffset();
    this.scheduleAutoSaveSongSettings();
  }

  setKeyOffset(offset: number) {
    if (!this.activeSong) return;
    this.activeSong.keyOffset = offset;
    void this.syncKeyOffset();
    this.scheduleAutoSaveSongSettings();
  }

  syncKeyOffset() {
    return api.playback.setKeyOffset(this.effectiveKeyOffset);
  }

  syncPitchSettings() {
    return Promise.all([
      api.playback.setTransposeMode(this.effectiveTransposeMode),
      this.syncKeyOffset(),
    ]);
  }

  setTransposeMode(mode: TransposeMode) {
    this.transposeMode = mode;
    if (this.activeSong) {
      this.activeSong.transposeMode = mode;
    }
    void this.syncPitchSettings();
    this.scheduleAutoSaveSongSettings();
  }

  get soloTrackIndex() {
    return this.trackSolo?.index ?? null;
  }

  async toggleTrackSolo(index: number) {
    const tracks = this.activeSong?.tracks;
    if (!tracks?.some(track => track.index === index)) return;
    const previousMutes = this.trackSolo?.previousMutes
      ?? new Set(tracks.filter(track => this.getTrackLevel(track) === 0).map(track => track.index));
    const restore = this.soloTrackIndex === index;
    this.trackSolo = restore ? null : { index, previousMutes };
    await Promise.all(tracks.map(track => {
      const muted = restore ? previousMutes.has(track.index) : track.index !== index;
      return this.applyTrackMute(track, muted);
    }));
  }

  private async applyTrackMute(track: MidiTrack, muted: boolean) {
    const trackIndex = track.index;
    track.isMuted = track.muted = muted;
    // If enabling a track whose volume is currently 0, restore volume to 1.0
    if (!muted && this.getTrackVolume(trackIndex) === 0) {
      this.trackVolumes[trackIndex] = 1.0;
      await api.playback.setTrackVolume(trackIndex, 1.0);
    }
    await api.playback.setTrackMuted(trackIndex, muted);
  }

  async setTrackMuted(trackIndex: number, muted: boolean) {
    const track = this.activeSong?.tracks.find(t => t.index === trackIndex);
    if (!track) return;
    if (this.trackSolo) {
      // A manual toggle ends Solo without saving the other temporary mutes.
      const { index, previousMutes } = this.trackSolo;
      if (muted) previousMutes.add(trackIndex);
      else previousMutes.delete(trackIndex);
      await this.toggleTrackSolo(index);
    } else {
      await this.applyTrackMute(track, muted);
    }
    this.scheduleAutoSaveSongSettings();
  }

  async setVolume(volume: number) {
    this.volume = Math.max(0, Math.min(2, volume));
    await api.playback.setVolume(Math.round(this.volume * 100));
  }


  private rememberGrant(permission: keyof MacosPermissionState) {
    // The next denial after a grant is a loss, even within the same session.
    this.permissionOffered.delete(permissionAlertKey(permission, true));
    if (this.permissionHistory[permission]) return;
    this.permissionHistory[permission] = true;
    saveUiPreferences({ macosPermissions: { [permission]: true } });
  }

  async setPermissionReminder(key: keyof AppSettings['alerts'], enabled: boolean) {
    const saved = await settingsStore.setAlert(key, enabled);
    // Re-enabling a reminder in Settings should work at the next check, even in this session.
    if (saved && enabled) this.permissionOffered.delete(key);
  }

  private offerPermission(permission: keyof MacosPermissionState) {
    const lost = !!this.permissionHistory[permission];
    const key = permissionAlertKey(permission, lost);
    if (this.permissionOffered.has(key) || settingsStore.settings.alerts[key] === false) return false;
    this.permissionOffered.add(key);
    uiStore.requestAccessibility({ screenRecording: permission === 'screenRecording', lost });
    return true;
  }

  private async lockListenMode(missed: boolean, restoring = false) {
    const notify = missed && !this.listenModeLocked;
    const wasInGame = !this.isListenMode;
    this.listenModeLocked = true;
    this.isListenMode = true;
    if (notify) notificationCenter.warning(t('accessibility.noPermission'), t('accessibility.listenOnly'));
    if ((wasInGame || notify) && !restoring) {
      this.playRequestRevision++;
      try {
        await api.playback.setListenMode(true);
      } catch (error) {
        notificationCenter.error(t('player.playbackUnavailable'), String(error));
      }
    }
  }

  /** Late keyboard/MIDI errors override any permission query already in flight. */
  async handleAccessibilityFailure() {
    if (!settingsStore.isMacOS) return;
    ++this.permissionRevision;
    const locked = this.lockListenMode(true);
    this.offerPermission('accessibility');
    await locked;
  }

  async refreshMacosPermissions(
    reason: 'startup' | 'focus' | 'play' | 'toggle' | 'requested',
    playRequest?: number,
  ): Promise<boolean> {
    if (!settingsStore.isMacOS) return true;
    const revision = ++this.permissionRevision;
    const game = gameStore.activeGame;
    const usesTitles = !!game?.isRunning && !!game.windowNames?.some(title => title.trim());
    const restoring = reason === 'startup';
    const stale = () => revision !== this.permissionRevision || (playRequest !== undefined &&
      (playRequest !== this.playRequestRevision || this.isListenMode || game !== gameStore.activeGame || !game?.isRunning));
    let access: MacosPermissionState;
    try {
      access = await readMacosPermissions(api.system, reason !== 'toggle' && (usesTitles || !!uiStore.permissionPrompt));
    } catch (error) {
      if (stale()) return false;
      notificationCenter.error(t('accessibility.checkFailed'), String(error));
      await this.lockListenMode(false, restoring);
      return false;
    }
    if (stale()) return false;

    if (access.screenRecording) this.rememberGrant('screenRecording');
    if (!access.accessibility) {
      const locked = this.lockListenMode(reason === 'play' || reason === 'toggle', restoring);
      this.offerPermission('accessibility');
      await locked;
      return false;
    }

    this.listenModeLocked = false;
    this.rememberGrant('accessibility');
    if (reason === 'toggle') return true;
    if (usesTitles && access.screenRecording === false) {
      // A queued prompt must survive focus checks while an unrelated editor is open.
      if (uiStore.permissionPrompt?.screenRecording) return false;
      // Only introduce this optional permission during game playback or after Accessibility.
      if ((reason === 'play' || uiStore.activeDialog === 'accessibility' || this.permissionHistory.screenRecording)
        && this.offerPermission('screenRecording')) return false;
    }
    uiStore.clearPermissionDialog();
    return true;
  }

  private async syncListenMode(enabled: boolean) {
    const applied = await api.playback.setListenMode(enabled);
    if (settingsStore.isMacOS && !enabled && !applied) {
      await this.handleAccessibilityFailure();
      return false;
    }
    return true;
  }

  async setListenMode(enabled: boolean) {
    if (this.isListenMode === enabled) return true;
    if (!enabled && conversionProtection.pending) return false;
    if (settingsStore.isWindows && !conversionProtection.active && !enabled) {
      conversionProtection.heldSong = false;
      this.isListenMode = false;
      try { await api.playback.setListenMode(false); }
      catch (e) { this.isListenMode = true; throw e; }
      if (this.isPlaying && gameStore.activeGame?.isRunning && !gameStore.activeGame.isFocused &&
          !gameStore.activeGame.requiresManualFocus) await gameStore.focusActiveGame();
      return true;
    }
    if (!enabled && settingsStore.isMacOS && !await this.refreshMacosPermissions('toggle')) return false;
    if (!enabled) {
      const revision = this.playRequestRevision;
      const song = this.activeSong?.id;
      const valid = () => this.isListenMode && this.playRequestRevision === revision && this.activeSong?.id === song;
      const game = gameStore.activeGame;
      const routesSong = this.isPlaying && !!(game?.isRunning || game?.requiresManualFocus);
      if (!await conversionProtection.beforeMode(routesSong, valid) || !valid()) return false;
      if (this.isPlaying && settingsStore.isWindows && gameStore.activeGame?.isRunning &&
          !gameStore.activeGame.isFocused && !gameStore.activeGame.requiresManualFocus && !conversionProtection.restoredFocus) {
        if (!await gameStore.focusActiveGame() || !valid()) return false;
      }
    } else {
      conversionProtection.interrupt();
      conversionProtection.endSong();
      conversionProtection.endLive();
    }
    if (settingsStore.isWindows) {
      await api.playback.setListenMode(enabled);
      this.isListenMode = enabled;
      return true;
    }
    if (!await this.syncListenMode(enabled)) return false;
    if (!enabled && this.listenModeLocked) {
      await this.syncListenMode(true);
      return false;
    }
    this.isListenMode = enabled;
    return true;
  }

  async toggleListenMode() {
    const target = !this.isListenMode;
    const wasPlaying = this.isPlaying;

    // If user turns Listen Mode off while currently playing and no game is running,
    // pause immediately so auto-enable doesn't flip it back on mid-playback.
    if (!target && this.isPlaying) {
      const isGameRunning = gameStore.activeGame?.isRunning ?? false;
      if (!isGameRunning && !gameStore.activeGame?.requiresManualFocus) {
        if (!await this.setListenMode(false)) return;
        await this.pause();
        const gameName = gameStore.activeGame?.displayName || 'Game';
        notificationCenter.info(
          'Playback paused',
          `${gameName} is not running.`
        );
        return;
      }
    }

    if (!await this.setListenMode(target)) return;

    if (!target && wasPlaying && (!settingsStore.isWindows || !this.isPlaying || conversionProtection.heldSong)) {
      await this.play();
    }
  }

  private _lastActiveGameRunning: boolean | null = null;
  private _lastActiveGameFocused: boolean | null = null;

  handleGameStatusUpdate(activeGame: GameInfo) {
    const isRunning = activeGame?.isRunning ?? false;
    const isFocused = activeGame?.isFocused ?? false;
    const gameName = activeGame?.displayName || 'Game';

    // Mid-playback checks when playing in Game Mode (keystroke simulation):
    if (!conversionProtection.pending && this.isPlaying && !this.isListenMode && !activeGame.requiresManualFocus) {
      if (this._lastActiveGameRunning === true && !isRunning) {
        this.pause();
        notificationCenter.info('Playback paused', `${gameName} is not running.`);
      } else if (this._lastActiveGameFocused === true && !isFocused) {
        this.pause();
        notificationCenter.info('Playback paused', `${gameName} lost focus.`);
      }
    }

    this._lastActiveGameRunning = isRunning;
    this._lastActiveGameFocused = isFocused;
  }

  async setSynthMode(mode: 'adapted' | 'raw') {
    this.synthMode = mode;
    await api.playback.setSynthMode(mode);
    notificationCenter.info(
      'Synthesizer Mode',
      mode === 'adapted' ? 'Game Preview (Transposed & Snapped)' : 'Full Chromatic (Raw MIDI)'
    );
  }

  async setTrackVolume(trackIndex: number, volume: number) {
    const clamped = Math.max(0, Math.min(1, volume));
    this.trackVolumes[trackIndex] = clamped;
    const track = this.activeSong?.tracks.find(t => t.index === trackIndex);
    await api.playback.setTrackVolume(trackIndex, clamped);
    if (track && this.getTrackVolume(trackIndex) === clamped && this.activeSong?.tracks.includes(track)
      && (clamped === 0 || track.isMuted || track.muted)) {
      await this.setTrackMuted(trackIndex, clamped === 0);
    }
  }

  getTrackVolume(trackIndex: number): number {
    return this.trackVolumes[trackIndex] ?? 1.0;
  }

  // Keep the previous fader setting available when unmuting.
  getTrackLevel(track: MidiTrack): number {
    return (track.muted ?? track.isMuted) ? 0 : this.getTrackVolume(track.index);
  }

  isTrackMuted(trackIndex: number): boolean {
    if (this.trackVolumes[trackIndex] === 0) return true;
    if (this.activeSong?.tracks) {
      const track = this.activeSong.tracks.find(t => t.index === trackIndex || t.id === trackIndex + 1 || t.id === trackIndex);
      if (track) return Boolean(track.muted ?? track.isMuted ?? false);
    }
    return false;
  }

  private soundFontWrites: Promise<unknown> = Promise.resolve();
  private missingStockSoundFonts = '';
  private removeSoundFontListener: (() => void) | undefined;
  private playbackListeners: Array<() => void> = [];
  private listenerGeneration = 0;

  private registerListener(unsub: unknown) {
    if (typeof unsub === 'function') {
      this.playbackListeners.push(unsub as () => void);
    }
  }

  disposeListeners() {
    this.listenerGeneration++;
    this.cancelSongFinish();
    for (const unsub of this.playbackListeners.splice(0)) {
      try {
        unsub();
      } catch {
        // Ignore errors during listener teardown.
      }
    }
  }

  stopSoundFontMonitoring() {
    this.removeSoundFontListener?.();
    this.removeSoundFontListener = undefined;
  }

  get installedSoundFonts() {
    return [...this.availablePresetSoundFonts, ...this.availableSoundFonts];
  }

  soundFontLabel(id: string) {
    return id === 'default' ? 'General User' : id === 'legacy' ? 'Roland GM' : id.split(/[\\/]/).pop()!.replace(/\.sf2$/i, '');
  }

  async refreshSoundFonts() {
    const [custom, presets] = await Promise.all([
      api.playback.listSoundFonts(), api.playback.listPresetSoundFonts(),
    ]);
    this.availableSoundFonts = custom;
    this.availablePresetSoundFonts = presets;
    const missing = Object.entries(STOCK_SOUND_FONTS)
      .filter(([id]) => !presets.includes(id)).map(([, filename]) => filename).join('\n');
    if (missing && missing !== this.missingStockSoundFonts) {
      notificationCenter.error(t('settings.stockSoundFontsMissing'), missing);
    }
    this.missingStockSoundFonts = missing;
    const installed = this.installedSoundFonts;
    this.soundFontOrder = [...new Set([...this.soundFontOrder, ...installed])].filter(id => installed.includes(id));
    if (!installed.includes(this.soundFontId)) this.soundFontId = this.soundFontOrder[0] ?? '';
    this.customSoundFontName = this.soundFontLabel(this.soundFontGapFilling ? this.soundFontOrder[0] ?? '' : this.soundFontId);
  }

  async applySoundFontConfiguration(order?: string[], gapFilling?: boolean, selected?: string) {
    const write = this.soundFontWrites.catch(() => {}).then(async () => {
      this.soundFontBusy = true;
      try {
        await this.refreshSoundFonts();
        const availableOrder = [...new Set([...(order ?? this.soundFontOrder), ...this.installedSoundFonts])]
          .filter(id => this.installedSoundFonts.includes(id));
        const requestedSelected = selected ?? this.soundFontId;
        const availableSelected = availableOrder.includes(requestedSelected) ? requestedSelected : availableOrder[0] ?? '';
        const useGapFilling = gapFilling ?? this.soundFontGapFilling;
        const names = useGapFilling ? availableOrder : availableSelected ? [availableSelected] : [];
        if (!await api.playback.configureSoundFontStack(names)) throw new Error('SoundFont configuration failed');
        this.soundFontOrder = availableOrder;
        this.soundFontGapFilling = useGapFilling;
        this.soundFontId = availableSelected;
        this.customSoundFontName = this.soundFontLabel(useGapFilling ? availableOrder[0] ?? '' : availableSelected);
        this.persistSession(this.currentTimeSeconds, true);
      } finally { this.soundFontBusy = false; }
    });
    this.soundFontWrites = write;
    return write;
  }

  async loadPresetSoundFont(preset: 'default' | 'legacy') { await this.loadSoundFont(preset); }

  async loadSoundFont(name: string) {
    await this.applySoundFontConfiguration(this.soundFontOrder, this.soundFontGapFilling, name);
  }

  async addSoundFont(path: string) {
    const fileName = await api.playback.addSoundFont(path);
    await this.refreshSoundFonts();
    await this.applySoundFontConfiguration(this.soundFontOrder, this.soundFontGapFilling, fileName);
    notificationCenter.success('SoundFont Added', this.soundFontLabel(fileName));
  }

  async deleteSoundFont(name: string) {
    await api.playback.deleteSoundFont(name);
    await this.refreshSoundFonts();
    await this.applySoundFontConfiguration();
  }

  async loadCustomSoundFont(path: string) { await this.addSoundFont(path); }

  async resetSoundFont() {
    await this.applySoundFontConfiguration([...Object.keys(STOCK_SOUND_FONTS), ...this.availableSoundFonts], true, 'default');
  }

  async resetAudioPreferences() {
    const defaults = DEFAULT_UI_PREFERENCES.playback;
    // Replace the values captured by playback checkpoints before awaiting device I/O.
    this.pedals.enabled = DEFAULT_UI_PREFERENCES.pedalsEnabled;
    this.synthMode = defaults.synthMode;
    this.soundFontGapFilling = defaults.soundFontGapFilling;
    this.soundFontId = defaults.soundFontId;
    this.soundFontOrder = [...defaults.soundFontOrder];
    await Promise.all([
      this.setVolume(defaults.volume),
      api.playback.setSynthMode(this.synthMode),
      this.applySoundFontConfiguration(),
    ]);
  }

  async loadQueueFromDb() {
    const readId = ++this.queueReadId;
    const revision = this.queueRevision;
    try {
      await this.queueWrites;
      // Do not replace an unsaved edit with an older snapshot before the close retry.
      if (this.queueWriteError) return;
      const dbQueue = await api.queue.getQueue();
      if (readId === this.queueReadId && revision === this.queueRevision && Array.isArray(dbQueue)) {
        this.queue = dbQueue;
        this.restoreShuffledQueue();
        this.syncQueueIndex();
      }
    } catch (e) {
      console.warn('[PlaybackState] Failed to load queue from DB:', e);
    }
  }

  get hasPlayableSong(): boolean {
    return Boolean(this.activeSong || this.playbackQueue.length || this.autoplayQueue.length);
  }

  get hasUpcomingAutoplay(): boolean {
    return this.autoplayQueue.some(item => !item.played);
  }

  get isAutoplayDisabledByLoop(): boolean {
    return this.loopMode !== 'off';
  }

  get isAutoplayActive(): boolean {
    return this.isAutoplay && !this.isAutoplayDisabledByLoop;
  }

  get canGoNext(): boolean {
    if (this.hasUpcomingAutoplay) return true;
    if (this.activeTrackSource === 'autoplay') {
      const apIdx = this.activeAutoplayIndex;
      if (apIdx !== -1 && apIdx < this.autoplayQueue.length - 1) return true;
      if (this.queueResumeIndex !== null && this.queueResumeIndex < this.playbackQueue.length) return true;
      if (this.loopMode === 'all' && (this.playbackQueue.length > 0 || this.autoplayQueue.length > 0)) return true;
      return false;
    }
    if (this.playbackQueue.length === 0) return false;
    if (this.playbackQueue.length === 1 && this.loopMode !== 'all') return false;
    return true;
  }

  get autoplaySourcePlaylistTitle(): string | null {
    let id = this.autoplaySourcePlaylistId;
    if (this.autoplayQueue.length > 0) {
      const firstSource = this.autoplayQueue[0].sourcePlaylistId ?? null;
      const uniform = this.autoplayQueue.every(item => (item.sourcePlaylistId ?? null) === firstSource);
      id = uniform ? firstSource : null;
    }
    if (!id || id === 'songs' || id === 'all-songs') return null;
    return libraryStore.playlists.find(playlist => playlist.id === id)?.title ?? null;
  }

  private get activeAutoplayIndex(): number {
    return this.activeTrackSource === 'autoplay' && this.activeAutoplayUid
      ? this.autoplayQueue.findIndex(item => item.uid === this.activeAutoplayUid)
      : -1;
  }

  private get playbackQueue(): MidiFile[] {
    return this.isShuffled ? this.shuffledQueue : this.queue;
  }

  private syncQueueIndex() {
    this.activeQueueIndex = this.playbackQueue.findIndex(s => s.id === this.activeSong?.id);
    if (this.activeQueueIndex === -1 && this.removedActiveSongId === this.activeSong?.id) {
      const next = this.playbackQueue.findIndex(s => s.id === this.nextAfterRemovalId);
      this.activeQueueIndex = next === -1 ? this.playbackQueue.length - 1 : next - 1;
    }
  }

  private cancelSongFinish() {
    if (this._songFinishTimer) clearTimeout(this._songFinishTimer);
    this._songFinishTimer = null;
  }

  private persistQueue(shuffleOnly = false) {
    const ids = this.queue.map(s => s.id);
    const shuffledIds = this.isShuffled ? this.shuffledQueue.map(s => s.id) : [];
    ++this.queueRevision;
    this.queueWrites = this.queueWrites.then(async () => {
      // A shuffle toggle cannot replace queue members hidden by a missing file.
      // If a previous membership edit failed, retry it with the latest sequence.
      this.retryShuffleOnly = shuffleOnly && (!this.queueWriteError || this.retryShuffleOnly);
      if (!await api.queue.setQueue(ids, shuffledIds, this.retryShuffleOnly)) throw new Error('Queue could not be saved.');
      this.queueWriteError = null;
    }).catch(error => {
      this.queueWriteError = error;
      console.error('[PlaybackStore] Queue save failed:', error);
      notificationCenter.error('Unable to save queue', String(error));
    });
    return this.queueWrites;
  }

  setQueueList(songs: MidiFile[], startIndex = 0, playlistId: string | null = null) {
    this.queue = songs.filter((song, index) => songs.findIndex(s => s.id === song.id) === index);
    this.queuePlaylistId = playlistId;
    this.nextAfterRemovalId = null;
    this.removedActiveSongId = null;
    this.historyStack = [];
    this.historyLocations = [];
    this.autoplayQueue = [];
    this.activeTrackSource = null;
    this.activeAutoplayUid = null;
    this.queueResumeIndex = null;
    this.dismissedAutoplayIds.clear();
    this.updateShuffledQueue(this.queue[startIndex]?.id);
    this.syncQueueIndex();
    return this.persistQueue();
  }

  async playPlaylist(songs: MidiFile[], playlistId: string) {
    if (songs.length === 0) return;
    if (this.queuePlaylistId === playlistId && songs.some(s => s.id === this.activeSong?.id)
      && this.queue.some(s => s.id === this.activeSong?.id)) {
      await this.togglePlay();
      return;
    }

    this.autoplaySourcePlaylistId = playlistId === 'all-songs' ? 'songs' : playlistId;
    await this.setQueueList(songs, 0, playlistId);
    await this.play(songs[0]);
  }

  private notifyMissingLayout() {
    notificationCenter.error(t('player.playbackUnavailable'), t('player.chooseValidLayout'));
  }

  private async canStartPlayback(request: number) {
    let mappingReady: boolean;
    do {
      if (this.isChangingSongContext) await this.contextRefresh;
      mappingReady = await gameStore.hasPlaybackMapping();
      if (request !== this.playRequestRevision) return false;
    } while (this.isChangingSongContext);
    if (!mappingReady) this.notifyMissingLayout();
    return mappingReady;
  }

  async play(
    song?: MidiFile,
    options?: { source?: 'queue' | 'autoplay'; autoplayUid?: string | null },
  ): Promise<boolean> {
    if (conversionProtection.pending) {
      if (song) conversionProtection.interrupt();
      return false;
    }
    const playRequest = ++this.playRequestRevision;
    const originalContext = this.contextRevision;
    const wasChangingContext = this.isChangingSongContext;
    if (!await this.canStartPlayback(playRequest)) return false;
    if (song && (wasChangingContext || originalContext !== this.contextRevision)) {
      const requestedId = song.id;
      song = libraryStore.songs.find(entry => entry.id === requestedId) ?? song;
    }

    let targetSource: 'queue' | 'autoplay';
    let targetAutoplayUid: string | null = null;
    if (options?.source) {
      targetSource = options.source;
      targetAutoplayUid = options.source === 'autoplay' ? (options.autoplayUid ?? null) : null;
    } else if (song) {
      targetSource = 'queue';
    } else if (this.activeTrackSource === 'autoplay' && this.activeSong) {
      targetSource = 'autoplay';
      targetAutoplayUid = this.activeAutoplayUid;
    } else if (!this.activeSong && this.playbackQueue.length === 0 && this.autoplayQueue.length > 0) {
      const nextAp = this.autoplayQueue.find(item => !item.played) ?? this.autoplayQueue[0];
      targetSource = 'autoplay';
      targetAutoplayUid = nextAp?.uid ?? null;
    } else {
      targetSource = 'queue';
    }

    let targetSong = song || this.activeSong || this.playbackQueue[0]
      || (targetSource === 'autoplay'
        ? (this.autoplayQueue.find(item => item.uid === targetAutoplayUid)?.song ?? this.autoplayQueue[0]?.song)
        : undefined);
    if (!targetSong) return false;
    this.cancelSongFinish();

    // Check game running state if not in listen mode (matching WPF StartPlayback / HandleGameNotRunning)
    if (!this.isListenMode && !gameStore.activeGame?.requiresManualFocus) {
      const isGameRunning = gameStore.activeGame?.isRunning ?? false;
      if (!isGameRunning) {
        const gameName = gameStore.activeGame?.displayName || 'Game';
        if (settingsStore.settings.autoEnableListenMode) {
          await this.setListenMode(true);
          notificationCenter.warning(
            'Game not running',
            `${gameName} is not running.\nEnabled Listen Mode.`
          );
        } else {
          notificationCenter.warning(
            'Game not running',
            `${gameName} is not running.`
          );
          return false;
        }
      } else {
        // Ask while AMP is still in front. Granting access never starts a song.
        if (settingsStore.isMacOS) {
          if (uiStore.activeDialog === 'accessibility' || !await this.refreshMacosPermissions('play', playRequest)) return false;
        }
      }
    }
    if (!this.isListenMode) {
      const originalSong = this.activeSong?.id;
      const valid = () => playRequest === this.playRequestRevision && !this.isListenMode &&
        originalSong === this.activeSong?.id && originalContext === this.contextRevision;
      if (!await conversionProtection.beforeOutput({ song: true, live: false, playing: this.isPlaying, valid }) || !valid()) return false;
      if (!gameStore.activeGame?.requiresManualFocus && !gameStore.activeGame?.isFocused && !conversionProtection.restoredFocus) {
        if (!await gameStore.focusActiveGame()) {
          notificationCenter.error(t('player.playbackUnavailable'), t('converter.focusFailed'));
          return false;
        }
      }
    }

    if (playRequest !== this.playRequestRevision) return false;
    if (this.isChangingSongContext) {
      if (!await this.canStartPlayback(playRequest)) return false;
    }
    if (originalContext !== this.contextRevision) {
      targetSong = libraryStore.songs.find(entry => entry.id === targetSong.id) ?? targetSong;
    }
    const prevSource = this.activeTrackSource;
    const prevAutoplayUid = this.activeAutoplayUid;
    const prevQueueResumeIndex = this.queueResumeIndex;
    const restoreSourceState = () => {
      if (playRequest === this.playRequestRevision) {
        this.activeTrackSource = prevSource;
        this.activeAutoplayUid = prevAutoplayUid;
        this.queueResumeIndex = prevQueueResumeIndex;
      }
    };

    const isNewSong = !this.activeSong || this.activeSong.id !== targetSong.id;

    if (song || isNewSong) {
      this.cancelSeekAnim();
      this.loadSong(targetSong);
    }
    const isPathLoaded = this._currentLoadedPath === targetSong.filePath;

    if (targetSource === 'queue') {
      // A song play adds only that song. Playlist play explicitly replaces the queue.
      if (!this.queue.some(s => s.id === targetSong.id)) {
        this.queuePlaylistId = null;
        await this.addToQueue(targetSong);
        if (playRequest !== this.playRequestRevision) return false;
      }
      this.activeTrackSource = 'queue';
      this.activeAutoplayUid = null;
      this.queueResumeIndex = null;
      this.removeUnplayedAutoplaySong(targetSong.id);
    } else {
      this.activeTrackSource = 'autoplay';
      this.activeAutoplayUid = targetAutoplayUid;
      if (this.queueResumeIndex === null) {
        this.queueResumeIndex = this.playbackQueue.length;
      }
    }
    this.syncQueueIndex();

    let loadedFreshFile = false;
    if (targetSong.filePath && isTauri) {
      const needsLoad = isNewSong || !isPathLoaded;
      const needsSync = needsLoad || !this._engineSettingsSynced || !this._enginePositionSynced;
      if (needsLoad || needsSync) {
        if (needsLoad || !this._enginePositionSynced) this._transitioningPlayRequest = playRequest;
        try {
          if (needsLoad) {
            await api.playback.loadMidiFile(targetSong.filePath);
            if (playRequest !== this.playRequestRevision) return false;
            this._currentLoadedPath = targetSong.filePath;
            this._engineSettingsSynced = false;
            this._enginePositionSynced = false;
            loadedFreshFile = true;
          }
          if (needsLoad || !this._engineSettingsSynced) {
            // Loading clears the engine's markers and mutes; apply this song's settings afterwards.
            await api.playback.setKeyMarkers(this.activeSong?.keyMarkers ?? []);
            await api.playback.setKeyMarkersEnabled(this.enableKeyChangeMarkers);
            await this.syncNoteTiming();
            await this.syncNoteProcessing();
            await api.playback.setSpeed(this.enginePlaybackSpeed);
            await this.syncPitchSettings();
            await this.syncTrackSettings();
            if (playRequest !== this.playRequestRevision) return false;
            this._engineSettingsSynced = true;
          }
          if (needsLoad || !this._enginePositionSynced) {
            // Studio can seek before the engine loads this song. Keep that position on Play.
            if (isNewSong) {
              this.cancelSeekAnim();
              this.currentTimeSeconds = 0;
            } else if (this.currentTimeSeconds > 0) {
              await this.seek(this.currentTimeSeconds);
              if (playRequest !== this.playRequestRevision) return false;
            } else {
              this.cancelSeekAnim();
            }
            this._enginePositionSynced = true;
          }
        } catch (e) {
          if (loadedFreshFile && playRequest === this.playRequestRevision) this.status = 'Stopped';
          restoreSourceState();
          notificationCenter.error('Unable to load song', String(e));
          return false;
        } finally {
          if (this._transitioningPlayRequest === playRequest) this._transitioningPlayRequest = null;
        }
      }
    }

    if (song && !isNewSong && isPathLoaded) await this.seek(0);

    // The selection or transport request can change while a MIDI file is loading.
    if (!await this.canStartPlayback(playRequest) || (!this.isListenMode && !conversionProtection.sameGame())) {
      if (loadedFreshFile && playRequest === this.playRequestRevision) this.status = 'Stopped';
      restoreSourceState();
      return false;
    }
    if (!this.isListenMode && gameStore.activeGame?.requiresManualFocus) {
      notificationCenter.info('Switch to your game', 'Allow keyboard access if prompted, then switch to the game within 30 seconds. Playback starts after AMP loses focus.');
    }
    const previousStatus = loadedFreshFile ? 'Stopped' : this.status;
    this.status = 'Playing';
    try {
      if (!await api.playback.play(targetSong.id)) throw new Error(t('player.chooseValidLayout'));
      if (playRequest !== this.playRequestRevision) return false;
      this.markSongPlayed(targetSong.id);
      if (targetSource === 'autoplay' && targetAutoplayUid) {
        const entry = this.autoplayQueue.find(item => item.uid === targetAutoplayUid);
        if (entry) {
          entry.played = true;
          this.trimOldAutoplayHistory();
        }
      }
      this.ensureAutoplayLookahead();
      return true;
    } catch (error) {
      if (playRequest !== this.playRequestRevision) return false;
      if (this.status === 'Playing') this.status = previousStatus;
      restoreSourceState();
      if (settingsStore.isMacOS && !this.isListenMode && await isAccessibilityError(api.system, error)) {
        if (playRequest === this.playRequestRevision) await this.handleAccessibilityFailure();
      } else if (!String(error).includes('cancelled')) notificationCenter.error('Unable to start playback', String(error));
      return false;
    }
  }

  async playAutoplayItem(uid: string) {
    const item = this.autoplayQueue.find(entry => entry.uid === uid);
    if (!item) return;
    if (this.activeTrackSource === 'autoplay' && this.activeAutoplayUid === uid) {
      await this.togglePlay();
      return;
    }
    await this.play(item.song, { source: 'autoplay', autoplayUid: uid });
  }

  async pause() {
    conversionProtection.interrupt();
    conversionProtection.endSong();
    this.playRequestRevision++;
    this._transitioningPlayRequest = null;
    this.cancelSongFinish();
    this.status = 'Paused';
    await api.playback.pause();
  }

  async togglePlay() {
    if (conversionProtection.pending) return;
    if (this.isPlaying) {
      await this.pause();
    } else {
      await this.play();
    }
  }

  async handleMediaControl(command: MediaControlAction) {
    switch (command.action) {
      // OS play and pause commands are idempotent, unlike a play/pause key.
      case 'play': if (!this.isPlaying) await this.play(); break;
      case 'pause': if (this.isPlaying) await this.pause(); break;
      case 'toggle': await this.togglePlay(); break;
      case 'stop': await this.stop(); break;
      case 'next': await this.nextTrack(true); break;
      case 'previous': await this.prevTrack(); break;
      case 'seek':
        if (Number.isFinite(command.seconds)) await this.seek(command.seconds);
        break;
      case 'seekBy':
        if (Number.isFinite(command.seconds)) await this.seek(this.currentTimeSeconds + command.seconds);
        break;
      case 'volume':
        if (Number.isFinite(command.volume)) await this.setVolume(command.volume);
        break;
    }
  }

  async stop() {
    conversionProtection.interrupt();
    conversionProtection.endSong();
    this.playRequestRevision++;
    this._transitioningPlayRequest = null;
    this.cancelSongFinish();
    this.cancelSeekAnim();
    this.status = 'Stopped';
    this.applyPendingReplacement();
    this.currentTimeSeconds = 0;
    this.activeNotes = [];
    this.instrumentVisualListeners.forEach(listener => listener());
    await api.playback.stop();
  }

  async seek(seconds: number, _options?: { immediate?: boolean }) {
    this.seekRevision++;
    const target = Math.max(0, Math.min(this.durationSeconds, seconds));
    this.currentTimeSeconds = target;
    const id = this.positionGate.requestSeek();
    // A preview has notes without an engine song. An empty engine would acknowledge
    // zero (or a different song's position), overwriting the Studio playhead.
    if (isTauri && this._currentLoadedPath !== this.activeSong?.filePath) return;
    this.pendingSeek = { seconds: target, id };
    const completion = new Promise<void>(resolve => this.pendingSeekCompletions.push(resolve));
    // Collapse bursts of pointer events into one native seek per frame.
    if (!this.seekTimer) {
      this.seekTimer = setTimeout(() => {
        this.seekTimer = null;
        const request = this.pendingSeek;
        const completions = this.pendingSeekCompletions.splice(0);
        this.pendingSeek = null;
        if (!request) {
          completions.forEach(complete => complete());
          return;
        }
        api.playback.seek(Math.round(request.seconds * 1000), request.id).catch(error => {
          this.positionGate.cancelRequest(request.id);
          console.error('[PlaybackStore] Seek failed:', error);
        }).finally(() => completions.forEach(complete => complete()));
      }, 16);
    }
    return completion;
  }

  getAnimatedTime(_isDragging = false): number {
    // Seeking is direct manipulation, not a transition between two positions.
    return this.currentTimeSeconds;
  }

  addToQueue(songs: MidiFile | MidiFile[]) {
    const incoming = Array.isArray(songs) ? songs : [songs];
    const ids = new Set(this.queue.map(s => s.id));
    const added = incoming.filter(song => {
      if (ids.has(song.id)) return false;
      ids.add(song.id);
      return true;
    });
    if (added.length === 0) return this.queueWrites;
    this.queue = [...this.queue, ...added];
    this.syncShuffledQueue();
    this.syncQueueIndex();
    if (added.some(song => this.removeUnplayedAutoplaySong(song.id))) {
      this.ensureAutoplayLookahead();
    }
    return this.persistQueue();
  }

  playNext(songs: MidiFile | MidiFile[]) {
    const incoming = Array.isArray(songs) ? songs : [songs];
    const currentIsQueued = this.activeTrackSource !== 'autoplay'
      && this.queue.some(s => s.id === this.activeSong?.id);
    const seen = new Set<string>();
    const next = incoming.filter(song => {
      if ((currentIsQueued && song.id === this.activeSong?.id) || seen.has(song.id)) return false;
      seen.add(song.id);
      return true;
    });
    if (next.length === 0) return this.queueWrites;
    const insertNext = (list: MidiFile[]) => {
      const filtered = list.filter(s => !seen.has(s.id));
      let insertIndex: number;
      if (this.activeTrackSource === 'autoplay') {
        insertIndex = Math.min(this.queueResumeIndex ?? filtered.length, filtered.length);
      } else {
        const index = filtered.findIndex(s => s.id === this.activeSong?.id);
        const successor = filtered.findIndex(s => s.id === this.nextAfterRemovalId);
        insertIndex = index !== -1 ? index + 1
          : this.removedActiveSongId === this.activeSong?.id
            ? (successor === -1 ? filtered.length : successor) : 0;
      }
      filtered.splice(insertIndex, 0, ...next);
      return filtered;
    };
    this.queue = insertNext(this.queue);
    if (this.isShuffled) this.shuffledQueue = insertNext(this.shuffledQueue);
    if (this.removedActiveSongId === this.activeSong?.id) this.nextAfterRemovalId = next[0].id;
    this.syncQueueIndex();
    if (next.some(song => this.removeUnplayedAutoplaySong(song.id))) {
      this.ensureAutoplayLookahead();
    }
    return this.persistQueue();
  }

  removeFromQueue(index: number) {
    const removed = this.queue[index];
    if (!removed) return this.queueWrites;
    return this.removeMultipleFromQueue([removed.id]);
  }

  removeMultipleFromQueue(ids: string[]) {
    const idSet = new Set(ids);
    // If the playing song is removed, Next still visits its former successor.
    const oldList = this.playbackQueue;
    const previousIndex = oldList.findIndex(s => s.id === this.activeSong?.id);
    const remainingBefore = oldList.slice(0, Math.max(0, previousIndex)).filter(s => !idSet.has(s.id)).length;
    this.queue = this.queue.filter(s => !idSet.has(s.id));
    this.shuffledQueue = this.shuffledQueue.filter(s => !idSet.has(s.id));
    const keptHistory: MidiFile[] = [];
    const keptLocations: Array<{ source: 'queue' | 'autoplay'; autoplayUid: string | null }> = [];
    for (let i = 0; i < this.historyStack.length; i++) {
      const entry = this.historyStack[i];
      const loc = this.historyLocations[i];
      if (loc?.source === 'autoplay' || !idSet.has(entry.id)) {
        keptHistory.push(entry);
        if (loc) keptLocations.push(loc);
      }
    }
    this.historyStack = keptHistory;
    this.historyLocations = keptLocations;
    if (this.queueResumeIndex !== null) {
      const removedBeforeResume = oldList.slice(0, this.queueResumeIndex).filter(s => idSet.has(s.id)).length;
      this.queueResumeIndex = Math.max(0, this.queueResumeIndex - removedBeforeResume);
    }
    this.syncQueueIndex();
    if (previousIndex !== -1 && idSet.has(this.activeSong!.id)) {
      this.removedActiveSongId = this.activeSong!.id;
      this.nextAfterRemovalId = oldList.slice(previousIndex + 1).find(s => !idSet.has(s.id))?.id ?? null;
      this.activeQueueIndex = remainingBefore - 1;
    } else if (this.nextAfterRemovalId && idSet.has(this.nextAfterRemovalId)) {
      const nextIndex = oldList.findIndex(s => s.id === this.nextAfterRemovalId);
      this.nextAfterRemovalId = oldList.slice(nextIndex + 1).find(s => !idSet.has(s.id))?.id ?? null;
      this.syncQueueIndex();
    }
    return this.persistQueue();
  }

  removeAutoplayItems(uids: string[]) {
    const uidSet = new Set(uids);
    for (const item of this.autoplayQueue) {
      if (uidSet.has(item.uid) && !item.played) {
        this.dismissedAutoplayIds.add(item.song.id);
      }
    }
    this.autoplayQueue = this.autoplayQueue.filter(item => !uidSet.has(item.uid));
    if (this.activeTrackSource === 'autoplay' && this.activeAutoplayUid && uidSet.has(this.activeAutoplayUid)) {
      this.activeAutoplayUid = null;
    }
    this.ensureAutoplayLookahead();
  }

  async clearQueue() {
    void this.flushSongSettings().catch(error =>
      notificationCenter.error('Unable to save song settings', String(error)),
    );
    this.queue = [];
    this.shuffledQueue = [];
    this.autoplayQueue = [];
    this.historyStack = [];
    this.historyLocations = [];
    this.playedSongIds = [];
    this.dismissedAutoplayIds.clear();
    this.queuePlaylistId = null;
    this.nextAfterRemovalId = null;
    this.removedActiveSongId = null;
    this.activeQueueIndex = -1;
    this.activeTrackSource = null;
    this.activeAutoplayUid = null;
    this.queueResumeIndex = null;
    const stopped = this.stop();
    this.clearActiveSongState();
    const persisted = this.persistQueue();
    await Promise.all([stopped, persisted]);
  }

  reorderQueue(newQueue: MidiFile[]) {
    this.queue = [...newQueue];
    // The queue view edits the normal order. Retain the current shuffle sequence.
    this.syncShuffledQueue();
    this.syncQueueIndex();
    if (this.isAutoplayActive) this.refreshAutoplayLookahead();
    return this.persistQueue();
  }

  private restoreShuffledQueue() {
    this.shuffledQueue = this.isShuffled
      ? [...this.queue].sort((a, b) => (a.shuffleOrder ?? Infinity) - (b.shuffleOrder ?? Infinity) || 0)
      : [];
  }

  private syncShuffledQueue() {
    if (!this.isShuffled) return;
    const byId = new Map(this.queue.map(song => [song.id, song]));
    const retained = this.shuffledQueue.filter(song => byId.has(song.id)).map(song => byId.get(song.id)!);
    const retainedIds = new Set(retained.map(song => song.id));
    this.shuffledQueue = [...retained, ...this.queue.filter(song => !retainedIds.has(song.id))];
  }

  private updateShuffledQueue(firstId = this.activeSong?.id) {
    if (!this.isShuffled) {
      this.shuffledQueue = [];
      return;
    }
    const first = this.queue.find(song => song.id === firstId);
    const otherSongs = this.queue.filter(song => song.id !== firstId);
    for (let i = otherSongs.length - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1));
      [otherSongs[i], otherSongs[j]] = [otherSongs[j], otherSongs[i]];
    }
    this.shuffledQueue = first ? [first, ...otherSongs] : otherSongs;
  }

  toggleShuffle() {
    this.isShuffled = !this.isShuffled;
    this.updateShuffledQueue();
    this.syncQueueIndex();
    if (this.isAutoplayActive) this.refreshAutoplayLookahead();
    return this.persistQueue(true);
  }

  toggleAutoplay() {
    if (this.isAutoplayDisabledByLoop) return;
    this.isAutoplay = !this.isAutoplay;
    if (this.isAutoplay) {
      this.ensureAutoplayLookahead();
    } else {
      this.autoplayQueue = this.autoplayQueue.filter(item => item.played);
    }
  }

  setAutoplaySource(playlistId: string | null) {
    const normalized = playlistId === 'all-songs' ? 'songs' : playlistId;
    if (this.autoplaySourcePlaylistId === normalized) return;
    this.autoplaySourcePlaylistId = normalized;
    if (this.isAutoplayActive) this.refreshAutoplayLookahead();
  }

  private getAutoplayPool(sourceId: string | null = this.autoplaySourcePlaylistId): MidiFile[] {
    const isAllSongs = !sourceId || sourceId === 'songs' || sourceId === 'all-songs';
    let raw: MidiFile[];
    if (!isAllSongs && sourceId) {
      if (libraryStore.playlists.some(playlist => playlist.id === sourceId)) {
        raw = libraryStore.songsByPlaylist[sourceId] ?? [];
      } else {
        if (sourceId === this.autoplaySourcePlaylistId) {
          this.autoplaySourcePlaylistId = null;
        }
        raw = libraryStore.songs;
      }
    } else {
      raw = libraryStore.songs;
    }

    const available = raw.filter(song => !song.isMissing);
    const sortMode = uiStore.songsSortMode;
    const sorted = sortMode
      ? sortLibrarySongs(
          available,
          sortMode,
          uiStore.songsSortDirection,
          raw === libraryStore.songs
        )
      : available;

    const seen = new Set<string>();
    return sorted.filter(song => {
      if (seen.has(song.id)) return false;
      seen.add(song.id);
      return true;
    });
  }

  private pickNextAutoplaySong(): { song: MidiFile; sourcePlaylistId: string | null } | null {
    const doNotRepeat = settingsStore.settings.doNotRepeatPlayedSongs
      ?? DEFAULT_APP_SETTINGS.doNotRepeatPlayedSongs;

    const anchorId = this.autoplayQueue.at(-1)?.song.id
      ?? this.playbackQueue.at(-1)?.id
      ?? this.activeSong?.id
      ?? null;

    const upcomingQueueIds = this.activeTrackSource === 'autoplay'
      ? this.playbackQueue.slice(this.queueResumeIndex ?? this.playbackQueue.length).map(s => s.id)
      : this.playbackQueue.slice(Math.max(0, this.activeQueueIndex + 1)).map(s => s.id);

    const unplayedAutoplayIds = this.autoplayQueue.filter(i => !i.played).map(i => i.song.id);

    const pickFromPool = (pool: MidiFile[], allowAnchorRepeat: boolean): MidiFile | null => {
      if (pool.length === 0) return null;

      let eligible: MidiFile[];
      if (doNotRepeat) {
        const excluded = new Set<string>([
          ...this.playedSongIds,
          ...this.queue.map(s => s.id),
          ...this.autoplayQueue.map(i => i.song.id),
          ...this.dismissedAutoplayIds,
        ]);
        if (this.activeSong?.id) excluded.add(this.activeSong.id);
        eligible = pool.filter(s => !excluded.has(s.id));
        if (eligible.length === 0) return null;
      } else {
        const buildEligible = (includeDismissed: boolean) => {
          const excluded = new Set<string>([
            ...upcomingQueueIds,
            ...unplayedAutoplayIds,
            ...(includeDismissed ? this.dismissedAutoplayIds : []),
          ]);
          if ((pool.length > 1 || !allowAnchorRepeat) && anchorId) excluded.add(anchorId);
          return pool.filter(s => !excluded.has(s.id));
        };
        eligible = buildEligible(true);
        if (eligible.length === 0) eligible = buildEligible(false);
        if (eligible.length === 0) {
          if (!allowAnchorRepeat) return null;
          eligible = pool;
        }
      }

      if (this.isShuffled) {
        return eligible[Math.floor(Math.random() * eligible.length)] ?? null;
      }

      const eligibleIds = new Set(eligible.map(s => s.id));
      const anchorIdx = anchorId ? pool.findIndex(s => s.id === anchorId) : -1;
      for (let offset = 1; offset <= pool.length; offset++) {
        const candidate = pool[(anchorIdx + offset) % pool.length];
        if (candidate && eligibleIds.has(candidate.id)) return candidate;
      }
      return eligible[0] ?? null;
    };

    const primaryPool = this.getAutoplayPool(this.autoplaySourcePlaylistId);
    const effectiveSourceId = (
      this.autoplaySourcePlaylistId
      && this.autoplaySourcePlaylistId !== 'songs'
      && this.autoplaySourcePlaylistId !== 'all-songs'
    ) ? this.autoplaySourcePlaylistId : null;

    if (effectiveSourceId) {
      const fromPlaylist = pickFromPool(primaryPool, false);
      if (fromPlaylist) {
        return { song: fromPlaylist, sourcePlaylistId: effectiveSourceId };
      }
    }

    const libraryPool = effectiveSourceId ? this.getAutoplayPool(null) : primaryPool;
    const fromLibrary = pickFromPool(libraryPool, true);
    return fromLibrary ? { song: fromLibrary, sourcePlaylistId: null } : null;
  }

  private ensureAutoplayLookahead() {
    if (!this.isAutoplayActive || (!this.activeSong && this.queue.length === 0 && this.autoplayQueue.length === 0)) {
      return;
    }
    if (this.autoplayQueue.some(item => !item.played)) return;
    const next = this.pickNextAutoplaySong();
    if (next) {
      this.autoplayQueue = [
        ...this.autoplayQueue,
        {
          uid: `ap-${++this.autoplaySeq}`,
          song: next.song,
          played: false,
          sourcePlaylistId: next.sourcePlaylistId,
        },
      ];
    }
  }

  refreshAutoplayLookahead() {
    this.autoplayQueue = this.autoplayQueue.filter(item => item.played);
    if (this.isAutoplayActive) {
      this.ensureAutoplayLookahead();
    }
  }

  private removeUnplayedAutoplaySong(songId: string): boolean {
    const before = this.autoplayQueue.length;
    this.autoplayQueue = this.autoplayQueue.filter(item => item.played || item.song.id !== songId);
    return this.autoplayQueue.length !== before;
  }

  private trimOldAutoplayHistory() {
    const activeIdx = this.activeAutoplayIndex;
    const limitBeforeActive = activeIdx >= 0 ? activeIdx : this.autoplayQueue.length;
    if (limitBeforeActive <= 50) return;
    const dropCount = limitBeforeActive - 50;
    this.autoplayQueue = this.autoplayQueue.slice(dropCount);
  }

  private markSongPlayed(songId: string) {
    if (!this.playedSongIds.includes(songId)) {
      this.playedSongIds = [...this.playedSongIds, songId];
    }
  }

  get enginePlaybackSpeed() {
    const nativeBpm = this.activeSong?.nativeBpm || this.activeSong?.bpm || 120;
    return Math.max(0.1, Math.min(5, this.playbackSpeed * ((this.activeSong?.bpmOverride ?? nativeBpm) / nativeBpm)));
  }

  cancelPendingSongSettingsSave() {
    if (this._saveSettingsTimer) clearTimeout(this._saveSettingsTimer);
    this._saveSettingsTimer = null;
    this.pendingSongSave = null;
  }

  async flushPendingSongSettings() {
    await this.flushSongSettings();
  }

  private applyTrackSettings(song: MidiFile) {
    if (this.trackSolo) {
      for (const track of song.tracks) track.isMuted = track.muted = track.index !== this.trackSolo.index;
      return;
    }
    if (song.disabledTracks === undefined) return;
    const disabled = new Set((song.disabledTracks ?? '').split(',').filter(Boolean).map(Number));
    song.tracks.forEach(track => {
      track.isMuted = track.muted = disabled.has(track.index);
    });
  }

  private async syncTrackSettings(resetVolumes = false) {
    for (const track of this.activeSong?.tracks ?? []) {
      if (resetVolumes) await api.playback.setTrackVolume(track.index, 1);
      await api.playback.setTrackMuted(track.index, track.isMuted);
    }
  }

  async refreshSongSettingsContext() {
    const revision = ++this.contextRevision;
    this.isChangingSongContext = true;
    const refresh = async () => {
      try {
        await this.flushSongSettings();
        if (revision !== this.contextRevision) return;
        await libraryStore.reload();
        await this.loadQueueFromDb();
        if (revision !== this.contextRevision) return;
        const song = this.activeSong ? await api.songs.getSongById(this.activeSong.id) : null;
        if (revision !== this.contextRevision) return;
        const songsById = new Map(libraryStore.songs.map(song => [song.id, song]));
        const nextHistory: MidiFile[] = [];
        const nextLocations: Array<{ source: 'queue' | 'autoplay'; autoplayUid: string | null }> = [];
        for (let i = 0; i < this.historyStack.length; i++) {
          const histSong = this.historyStack[i];
          const refreshed = songsById.get(histSong.id);
          if (refreshed) {
            nextHistory.push(refreshed);
            if (this.historyLocations[i]) nextLocations.push(this.historyLocations[i]);
          }
        }
        this.historyStack = nextHistory;
        this.historyLocations = nextLocations;
        this.autoplayQueue = this.autoplayQueue.flatMap(item =>
          songsById.has(item.song.id) ? [{ ...item, song: songsById.get(item.song.id)! }] : []
        );
        if (song) await this.applyEditedSong(song, true);
        this.loadedSongContext = gameStore.songSettingsContext;
      } finally {
        if (revision === this.contextRevision) this.isChangingSongContext = false;
      }
    };
    const task = this.contextRefresh.then(refresh, refresh);
    this.contextRefresh = task.catch(() => {});
    await task;
  }

  // Keep the currently playing version through Pause/Resume. The next fresh
  // play must reload the changed bytes even when the path is identical.
  private applyPendingReplacement(refreshNotes = true) {
    const change = this.pendingReplacement;
    if (!change) return;
    this.pendingReplacement = null;
    const active = this.activeSong;
    if (!active || active.id !== change.song.id) return;
    if (this._currentLoadedPath === active.filePath) this._currentLoadedPath = null;
    if (!this.pendingSongSave && !this.isChangingSongContext && this.baseKeyOffset === change.previousKey) {
      active.baseKey = change.song.baseKey;
      active.baseKeyOffset = change.song.baseKeyOffset;
      this.baseKeyOffset = change.song.baseKeyOffset;
    }
    if (refreshNotes) void this.loadSongNotes(true);
  }

  // Artwork and catalog changes alone must not reset notes, settings, position, or queue order.
  refreshLibraryMetadata(songs: MidiFile[]) {
    const byId = new Map(songs.map(song => [song.id, song]));
    const update = (entry: MidiFile) => {
      const song = byId.get(entry.id);
      if (!song || song === entry) return;
      const { title, artist, album, coverArtUrl, coverArtPath, fileHash, provenance } = song;
      const replaced = fileHash && entry.fileHash && fileHash !== entry.fileHash;
      Object.assign(entry, { title, artist, album, coverArtUrl, coverArtPath, fileHash, provenance });
      if (!replaced) return;
      // The library has already applied any game and instrument overrides.
      if (entry === this.activeSong) {
        this.pendingReplacement = { song, previousKey: this.baseKeyOffset };
        if (this.status === 'Stopped') this.applyPendingReplacement();
      } else {
        entry.baseKey = song.baseKey;
        entry.baseKeyOffset = song.baseKeyOffset;
      }
    };
    if (this.activeSong) update(this.activeSong);
    this.queue.forEach(update);
    this.shuffledQueue.forEach(update);
    this.autoplayQueue.forEach(item => update(item.song));
    this.historyStack.forEach(update);
  }

  async applyEditedSong(song: MidiFile, resetTrackVolumes = false) {
    this.updateSongCopies(song);
    const update = (entry: MidiFile) => {
      if (entry.id === song.id) {
        const { tracks, notes, sortOrder, shuffleOrder, ...details } = song;
        Object.assign(entry, details);
      }
    };
    if (this.activeSong?.id === song.id) {
      update(this.activeSong);
      this.baseKeyOffset = song.baseKeyOffset;
      this.transposeMode = song.transposeMode;
      this.playbackSpeed = song.speed;
      this.holdNotes = song.holdNotes;
      this.tapThresholdMs = song.tapThresholdMs ?? DEFAULT_APP_SETTINGS.defaultTapThresholdMs;
      await this.syncNoteTiming();
      this.mergeNotes = song.mergeNotes ?? DEFAULT_APP_SETTINGS.defaultMergeNotes;
      this.mergeToleranceMs = song.mergeToleranceMs ?? DEFAULT_APP_SETTINGS.defaultMergeToleranceMs;
      this.chordDetectionMilliseconds = song.chordDetectionMilliseconds ?? DEFAULT_APP_SETTINGS.defaultChordDetectionMilliseconds;
      await this.syncNoteProcessing();
      this.enableKeyChangeMarkers = song.enableKeyChangeMarkers ?? DEFAULT_APP_SETTINGS.defaultEnableKeyChangeMarkers;
      if (resetTrackVolumes) {
        this.trackSolo = null;
        this.trackVolumes = {};
      }
      this.applyTrackSettings(this.activeSong);
      await api.playback.setKeyMarkers(this.activeSong.keyMarkers);
      await api.playback.setKeyMarkersEnabled(this.enableKeyChangeMarkers);
      await this.syncTrackSettings(resetTrackVolumes);
      await api.playback.setSpeed(this.enginePlaybackSpeed);
      await this.syncPitchSettings();
    }
  }

  private updateSongCopies(song: MidiFile) {
    // A delayed editor or an active queue copy can have older ordering data.
    const { tracks, notes, sortOrder, shuffleOrder, ...details } = song;
    const update = (entry: MidiFile) => { if (entry.id === song.id) Object.assign(entry, details); };
    libraryStore.songs.forEach(update);
    Object.values(libraryStore.songsByPlaylist).forEach(songs => songs.forEach(update));
    this.queue.forEach(update);
    this.shuffledQueue.forEach(update);
    this.autoplayQueue.forEach(item => update(item.song));
    this.historyStack.forEach(update);
  }

  cycleLoopMode() {
    if (this.loopMode === 'off') {
      this.loopMode = 'all';
      this.autoplayQueue = this.autoplayQueue.filter(item => item.played);
    } else if (this.loopMode === 'all') {
      this.loopMode = 'single';
      this.autoplayQueue = this.autoplayQueue.filter(item => item.played);
    } else {
      this.loopMode = 'off';
      if (this.isAutoplayActive) this.ensureAutoplayLookahead();
    }
  }

  async handleSongFinished() {
    if (this.loopMode === 'single') {
      await this.seek(0);
      await this.play();
      return;
    }

    await this.nextTrack(false);
  }

  async nextTrack(userInitiated = true) {
    if (!userInitiated && this.loopMode === 'single') {
      await this.seek(0);
      await this.play();
      return;
    }

    const currentList = this.playbackQueue;
    if (currentList.length === 0 && this.autoplayQueue.length === 0) {
      if (!userInitiated) await this.stop();
      return;
    }

    const advanceTo = async (
      nextSong: MidiFile,
      options: { source: 'queue' | 'autoplay'; autoplayUid?: string | null },
    ) => {
      const previous = this.activeSong;
      const prevSource = this.activeTrackSource ?? 'queue';
      const prevUid = this.activeAutoplayUid;
      const started = await this.play(nextSong, options);
      if (started && previous && (previous.id !== nextSong.id
        || (prevSource === 'autoplay' && prevUid !== (options.autoplayUid ?? null)))) {
        this.historyStack.push(previous);
        this.historyLocations.push({ source: prevSource, autoplayUid: prevUid });
        if (this.historyStack.length > 50) {
          this.historyStack.shift();
          this.historyLocations.shift();
        }
      }
    };

    if (this.activeTrackSource === 'autoplay') {
      if (this.queueResumeIndex !== null && this.queueResumeIndex < currentList.length) {
        const queuedNext = currentList[this.queueResumeIndex];
        if (queuedNext) {
          await advanceTo(queuedNext, { source: 'queue' });
          return;
        }
      }

      const apIdx = this.activeAutoplayIndex;
      if (this.loopMode === 'all') {
        if (currentList.length > 0) {
          await advanceTo(currentList[0], { source: 'queue' });
          return;
        }
        if (this.autoplayQueue.length > 0) {
          const firstAp = this.autoplayQueue[0];
          await advanceTo(firstAp.song, { source: 'autoplay', autoplayUid: firstAp.uid });
          return;
        }
      }

      if (apIdx !== -1 && apIdx + 1 < this.autoplayQueue.length) {
        const nextAp = this.autoplayQueue[apIdx + 1];
        await advanceTo(nextAp.song, { source: 'autoplay', autoplayUid: nextAp.uid });
        return;
      }

      if (this.isAutoplayActive) this.ensureAutoplayLookahead();
      const nextAp = this.autoplayQueue.find(item => !item.played);
      if (nextAp) {
        await advanceTo(nextAp.song, { source: 'autoplay', autoplayUid: nextAp.uid });
        return;
      }

      await this.stop();
      return;
    }

    const nextIndex = this.activeQueueIndex + 1;
    if (nextIndex < currentList.length) {
      const nextSong = currentList[nextIndex];
      if (nextSong) {
        await advanceTo(nextSong, { source: 'queue' });
      }
      return;
    }

    if (this.loopMode === 'all' && currentList.length > 0) {
      await advanceTo(currentList[0], { source: 'queue' });
      return;
    }

    if (this.isAutoplayActive) this.ensureAutoplayLookahead();
    const nextAp = this.autoplayQueue.find(item => !item.played);
    if (nextAp) {
      this.queueResumeIndex = currentList.length;
      await advanceTo(nextAp.song, { source: 'autoplay', autoplayUid: nextAp.uid });
      return;
    }

    await this.stop();
  }

  async prevTrack() {
    if (this.currentTimeSeconds > 3.0) {
      await this.seek(0);
      return;
    }

    if (this.historyStack.length > 0) {
      const prevSong = this.historyStack[this.historyStack.length - 1];
      const prevLoc = this.historyLocations[this.historyLocations.length - 1];
      const playOpts = prevLoc?.source === 'autoplay' && prevLoc.autoplayUid
        && this.autoplayQueue.some(item => item.uid === prevLoc.autoplayUid)
        ? { source: 'autoplay' as const, autoplayUid: prevLoc.autoplayUid }
        : { source: 'queue' as const };
      if (await this.play(prevSong, playOpts)) {
        this.historyStack.pop();
        this.historyLocations.pop();
      }
      return;
    }

    const currentList = this.playbackQueue;
    if (this.activeTrackSource === 'autoplay') {
      const apIdx = this.activeAutoplayIndex;
      if (apIdx > 0) {
        const prevAp = this.autoplayQueue[apIdx - 1];
        await this.play(prevAp.song, { source: 'autoplay', autoplayUid: prevAp.uid });
        return;
      }
      if (currentList.length > 0) {
        await this.play(currentList[currentList.length - 1], { source: 'queue' });
        return;
      }
      if (this.autoplayQueue.length > 0) {
        const firstAp = this.autoplayQueue[0];
        await this.play(firstAp.song, { source: 'autoplay', autoplayUid: firstAp.uid });
      }
      return;
    }

    if (currentList.length === 0) return;

    let prevIndex = this.activeQueueIndex - 1;
    if (prevIndex < 0) {
      prevIndex = this.loopMode === 'all' ? currentList.length - 1 : 0;
    }

    const prevSong = currentList[prevIndex];
    if (prevSong) {
      await this.play(prevSong, { source: 'queue' });
    }
  }

  // Key Marker Methods
  selectMarker(marker: KeyChangeMarker | null) {
    if (!marker) {
      this.selectedMarkerId = null;
      return;
    }
    this.selectedMarkerId = marker.id;
    this.selectedKeyOffset = marker.keyOffset;
  }

  toggleMarker(marker: KeyChangeMarker): boolean {
    if (this.selectedMarkerId === marker.id) {
      this.selectedMarkerId = null;
      return false;
    }
    this.selectMarker(marker);
    return true;
  }

  addKeyMarker(timeSeconds?: number, keyOffset?: number) {
    if (!this.activeSong) return;

    let targetTimeMs = (timeSeconds ?? this.currentTimeSeconds) * 1000;
    const offset = keyOffset ?? this.selectedKeyOffset;

    // Snap to nearest note start within 150ms if available
    if (this.activeSong.notes && this.activeSong.notes.length > 0) {
      const nearestNote = this.activeSong.notes
        .filter(n => Math.abs(n.startMs - targetTimeMs) <= 150)
        .sort((a, b) => {
          const distA = Math.abs(a.startMs - targetTimeMs);
          const distB = Math.abs(b.startMs - targetTimeMs);
          return distA - distB;
        })[0];
      if (nearestNote) {
        targetTimeMs = nearestNote.startMs;
      }
    }

    // Native markers use integer milliseconds. Never round a snapped marker
    // forward past the note it is meant to affect.
    const timeMs = Math.max(0, Math.floor(targetTimeMs));
    const targetTime = timeMs / 1000;

    // Remove any existing marker within 300ms
    const markers = (this.activeSong.keyMarkers || []).filter(
      m => Math.abs((m.time ?? (m.timeMs / 1000)) - targetTime) >= 0.3
    );

    const noteName = getKeyNoteName(offset);
    const offsetDisplay = formatSignedOffset(offset);

    const newMarker: KeyChangeMarker = {
      id: `km-${Date.now()}-${Math.random().toString(36).substring(2, 6)}`,
      timeMs,
      time: targetTime,
      key: noteName,
      keyOffset: offset,
      noteDisplay: noteName,
      offsetDisplay
    };

    markers.push(newMarker);
    markers.sort((a, b) => a.timeMs - b.timeMs);

    this.activeSong.keyMarkers = markers;
    this.activeSong.keyChanges = markers.map(m => ({
      id: m.id,
      time: m.time ?? (m.timeMs / 1000),
      key: m.noteDisplay || m.key || 'C'
    }));

    this.selectedMarkerId = newMarker.id;
    this.selectedKeyOffset = offset;

    api.playback.setKeyMarkers(this.activeSong.keyMarkers);
    notificationCenter.success('Key Offset Set', `Set ${noteName} (${offsetDisplay}) at ${targetTime.toFixed(1)}s`);
    this.scheduleAutoSaveSongSettings();
  }

  updateKeyMarker(markerId: string, keyOffset: number) {
    if (!this.activeSong || !this.activeSong.keyMarkers) return;
    const marker = this.activeSong.keyMarkers.find(m => m.id === markerId);
    if (!marker) return;

    const noteName = getKeyNoteName(keyOffset);
    const offsetDisplay = formatSignedOffset(keyOffset);

    marker.keyOffset = keyOffset;
    marker.key = noteName;
    marker.noteDisplay = noteName;
    marker.offsetDisplay = offsetDisplay;
    marker.label = noteName;

    // Sync with keyChanges
    if (this.activeSong.keyChanges) {
      const kc = this.activeSong.keyChanges.find(k => k.id === markerId);
      if (kc) kc.key = noteName;
    }

    api.playback.setKeyMarkers(this.activeSong.keyMarkers);
    notificationCenter.success('Key Offset Updated', `Updated marker at ${(marker.time ?? (marker.timeMs / 1000)).toFixed(1)}s to ${noteName} (${offsetDisplay})`);
    this.scheduleAutoSaveSongSettings();
  }

  deleteKeyMarker(markerId: string) {
    if (!this.activeSong || !this.activeSong.keyMarkers) return;
    const marker = this.activeSong.keyMarkers.find(m => m.id === markerId);
    const timeStr = marker ? `${(marker.time ?? (marker.timeMs / 1000)).toFixed(1)}s` : '';

    this.activeSong.keyMarkers = this.activeSong.keyMarkers.filter(m => m.id !== markerId);
    if (this.activeSong.keyChanges) {
      this.activeSong.keyChanges = this.activeSong.keyChanges.filter(k => k.id !== markerId);
    }

    if (this.selectedMarkerId === markerId) {
      this.selectedMarkerId = null;
    }

    api.playback.setKeyMarkers(this.activeSong.keyMarkers);
    notificationCenter.info('Marker Removed', timeStr ? `Removed key offset marker at ${timeStr}` : 'Removed key offset marker');
    this.scheduleAutoSaveSongSettings();
  }

  deleteSelectedMarker() {
    if (this.selectedMarkerId) {
      this.deleteKeyMarker(this.selectedMarkerId);
    }
  }

  navigateMarker(direction: 'prev' | 'next') {
    if (!this.activeSong?.keyMarkers || this.activeSong.keyMarkers.length === 0) return;
    const markers = [...this.activeSong.keyMarkers].sort((a, b) => a.timeMs - b.timeMs);
    const current = this.currentTimeSeconds;

    let target: KeyChangeMarker | undefined;
    if (direction === 'prev') {
      const prevs = markers.filter(m => (m.time ?? (m.timeMs / 1000)) < current - 0.1);
      target = prevs.length > 0 ? prevs[prevs.length - 1] : markers[markers.length - 1];
    } else {
      const nexts = markers.filter(m => (m.time ?? (m.timeMs / 1000)) > current + 0.1);
      target = nexts.length > 0 ? nexts[0] : markers[0];
    }

    if (target) {
      const time = target.time ?? (target.timeMs / 1000);
      this.seek(time);
      this.selectedMarkerId = target.id;
      this.selectedKeyOffset = target.keyOffset;
    }
  }

  async autoDetectKeyChanges() {
    if (!this.activeSong) return;
    try {
      const detected = await api.playback.detectKeySignatures(this.activeSong.filePath);
      if (detected && detected.length > 0) {
        const markers: KeyChangeMarker[] = detected.map((m: any, idx: number) => {
          const offset = m.keyOffset ?? 0;
          const noteName = getMarkerNoteDisplay(offset, m.label);
          const timeSec = (m.timeMs ?? 0) / 1000;
          return {
            id: `km-${Date.now()}-${idx}`,
            timeMs: m.timeMs ?? 0,
            time: timeSec,
            key: noteName,
            keyOffset: offset,
            transpose: m.transpose,
            label: m.label,
            noteDisplay: noteName,
            offsetDisplay: formatSignedOffset(offset),
          };
        });

        this.activeSong.keyMarkers = markers;
        this.activeSong.keyChanges = markers.map(m => ({
          id: m.id,
          time: m.time ?? (m.timeMs / 1000),
          key: m.noteDisplay || m.key || 'C'
        }));

        await api.playback.setKeyMarkers(this.activeSong.keyMarkers);
        this.scheduleAutoSaveSongSettings();
        notificationCenter.success('Scan Keys Complete', `Detected ${markers.length} key change${markers.length === 1 ? '' : 's'}.`);
      } else {
        notificationCenter.info('Scan Keys', 'No key signature changes found in song.');
      }
    } catch (e) {
      console.error('[PlaybackState] autoDetectKeyChanges error:', e);
      notificationCenter.error('Scan Failed', 'Failed to scan key changes');
    }
  }

}

export const playbackStore = new PlaybackStore();

if (typeof window !== 'undefined') {
  (window as any).playbackStore = playbackStore;
}

if (import.meta.hot) {
  import.meta.hot.dispose(() => {
    playbackStore.disposeListeners();
    playbackStore.stopSoundFontMonitoring();
  });
}
