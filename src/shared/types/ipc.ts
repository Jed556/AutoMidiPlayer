import type { MidiFile } from './midi.js';
import type { PlaybackStatus } from './playback.js';
import type { MediaControlAction, MediaControlsSnapshot } from './mediaControls.js';
import type { GameInfo, GameStatus, GameConfigState, GuitarTimbre, GuitarTimbreMode, KeyboardLayoutConfig, DefaultConfigUpdates, DefaultConfigChoice } from './games.js';
import type { AppSettings, SettingsPatch, HotkeyBinding, DesktopHotkeyBinding, PedalBindings } from './settings.js';
import type { DiscoveryFilterField, DiscoveryPage, DiscoverySource, DiscoveryTrack, MidiSourceInstallation, OnlineMidiItem, SourceAccount, SourceConnectionCheck, SourceHealthResponse } from './onlineMidi.js';

/** Native Tauri backend API exposed to the renderer. */
export interface WindowControlApi {
  minimize: () => Promise<void>;
  maximize: () => Promise<boolean>;
  close: () => Promise<void>;
  completeClose: (cancel?: boolean) => Promise<void>;
  isMaximized: () => Promise<boolean>;
  setTitle: (title: string) => Promise<void>;
  setBackgroundColor: (color: string) => Promise<void>;
  onMaximizedChanged: (callback: (maximized: boolean) => void) => () => void;
  onNavigateBack?: (callback: () => void) => () => void;
  onNavigateForward?: (callback: () => void) => () => void;
}

export interface PedalState {
  sustain: boolean;
  sostenuto: boolean;
  unaCorda: boolean;
}

export interface ArrangementState {
  mode: 'chords' | 'frets' | null;
  slot: number | null;
  strings: number;
  page: number | null;
  strum?: 'down' | 'up' | null;
  timbre?: GuitarTimbre | null;
  omittedMelody: number;
  omittedAccompaniment: number;
}

export interface ChordWheelState {
  page: number | null;
  selected?: number | null;
  busy: boolean;
  error: string | null;
  timbre?: GuitarTimbre | null;
  timbreMode?: GuitarTimbreMode;
}

export interface KeyPageState {
  page: number | null;
  busy: boolean;
  error: string | null;
}

export interface PlaybackApi {
  onMediaControl: (callback: (action: MediaControlAction) => void) => () => void;
  syncMediaControls: (snapshot: MediaControlsSnapshot) => Promise<void>;
  play: (songId?: string) => Promise<boolean>;
  pause: () => Promise<boolean>;
  stop: () => Promise<boolean>;
  seek: (positionMs: number, seekId: number) => Promise<boolean>;
  setSpeed: (speed: number) => Promise<boolean>;
  setVolume: (volume: number) => Promise<boolean>;
  setKeyOffset: (offset: number) => Promise<boolean>;
  setTransposeMode: (mode: string) => Promise<boolean>;
  setTrackMuted: (trackIndex: number, muted: boolean) => Promise<boolean>;
  setTrackVolume: (trackIndex: number, volume: number) => Promise<boolean>;
  setListenMode: (enabled: boolean) => Promise<boolean>;
  setNoteTiming: (holdNotes: boolean, tapThresholdMs: number) => Promise<boolean>;
  setNoteProcessing: (mergeNotes: boolean, mergeToleranceMs: number, chordDetectionMilliseconds: number) => Promise<boolean>;
  getChordWheelState: () => Promise<ChordWheelState>;
  getGuitarMode: () => Promise<'chords' | 'frets' | null>;
  syncGuitarMode: (mode: 'chords' | 'frets') => Promise<void>;
  onArrangement: (callback: (state: ArrangementState) => void) => () => void;
  setGuitarMode: (mode: 'chords' | 'frets') => Promise<boolean>;
  syncGuitarTimbre: (timbre: GuitarTimbre) => Promise<void>;
  setGuitarTimbreMode: (mode: GuitarTimbreMode) => Promise<boolean>;
  setChordWheelPage: (page: number, send: boolean) => Promise<boolean>;
  onChordWheelState: (callback: (state: ChordWheelState) => void) => () => void;
  getKeyPageState: () => Promise<KeyPageState>;
  setKeyPage: (page: number, send: boolean) => Promise<boolean>;
  onKeyPageState: (callback: (state: KeyPageState) => void) => () => void;
  setKeyMarkers: (markers: any[]) => Promise<boolean>;
  setKeyMarkersEnabled: (enabled: boolean) => Promise<boolean>;
  detectKeySignatures: (filePath: string) => Promise<any[]>;
  onStateChanged: (callback: (status: PlaybackStatus) => void) => () => void;
  onTimeUpdate: (callback: (position: { timeMs: number; seekId: number }) => void) => () => void;
  onPedalState: (callback: (state: PedalState) => void) => () => void;
  onNoteEvent: (callback: (activeNotes: number[]) => void) => () => void;
  onTrackNoteEvent: (callback: (trackNotes: { pitch: number; trackIndex: number }[]) => void) => () => void;
  loadMidiFile: (path: string) => Promise<MidiFile>;
  setUiFps: (fps: number) => Promise<boolean>;
  setSynthMode: (mode: 'adapted' | 'raw') => Promise<boolean>;
  configureSoundFontStack: (names: string[]) => Promise<boolean>;
  listSoundFonts: () => Promise<string[]>;
  listPresetSoundFonts: () => Promise<string[]>;
  onSoundFontsChanged: (callback: () => void) => () => void;
  addSoundFont: (path: string) => Promise<string>;
  loadSoundFont: (name: string) => Promise<boolean>;
  deleteSoundFont: (name: string) => Promise<boolean>;
  loadPresetSoundFont: (name: string) => Promise<boolean>;
  loadCustomSoundFont: (path: string) => Promise<boolean>;
  resetSoundFont: () => Promise<boolean>;
  panicStop: () => Promise<boolean>;
}

export interface OnboardingSongDefaultsApplication {
  songSettings: boolean;
  noteSettings: boolean;
}

export interface SongDetailsUpdate {
  title?: string;
  artist?: string;
  album?: string;
  imagePath?: string;
  removeCover?: boolean;
  baseKey: number | null;
  key: number;
  transpose: number;
  bpm: number | null;
  speed: number;
  mergeNotes: boolean;
  mergeMilliseconds: number;
  holdNotes: boolean;
  tapThresholdMs: number;
  enableKeyChangeMarkers: boolean;
}

export interface SongSettingsContext {
  gameId: string;
  instrumentId: string;
}

export type SongSettingsScope =
  | ({ kind: 'instrument' } & SongSettingsContext)
  | { kind: 'game'; gameId: string }
  | { kind: 'global' };

export interface SongFileAnalysis {
  nativeBpm: number;
  detectedBaseKey: number | null;
  fileDate: string;
}

export interface SongsApi {
  setSettingsContext: (context: SongSettingsContext | null) => void;
  getSnapshot: () => Promise<{ songs: MidiFile[]; fileIssues: LibraryFileIssue[] }>;
  getSongs: () => Promise<MidiFile[]>;
  reorderLibrary: (songIds: string[]) => Promise<boolean>;
  getSongById: (id: string) => Promise<MidiFile | null>;
  readMidiFile: (path: string) => Promise<MidiFile>;
  saveSong: (song: MidiFile, scope: SongSettingsContext & { kind: 'instrument' }) => Promise<boolean>;
  saveSongSettings: (id: string, settings: { key: number; baseKey?: number | null; transpose: number; bpm?: number | null; mergeNotes?: boolean; mergeMilliseconds?: number; disabledTracks?: string | null; keyChanges?: string | null; speed?: number; holdNotes?: boolean; tapThresholdMs?: number; chordDetectionMilliseconds?: number; enableKeyChangeMarkers?: boolean }, scope: SongSettingsContext & { kind: 'instrument' }) => Promise<boolean>;
  saveSongMetadata: (id: string, metadata: { title?: string; artist?: string; album?: string; albumId?: string; bpm?: number; imagePath?: string }) => Promise<boolean>;
  saveSongDetails: (id: string, details: SongDetailsUpdate, scope: SongSettingsScope) => Promise<boolean>;
  chooseSongCover: (title: string) => Promise<{ path: string; url: string } | null>;
  analyzeSongFile: (path: string) => Promise<SongFileAnalysis>;
  revealSongFile: (path: string) => Promise<boolean>;
  deleteSong: (id: string) => Promise<boolean>;
  excludeSongs: (ids: string[]) => Promise<boolean>;
  getFileIssues: () => Promise<LibraryFileIssue[]>;
  resolveFileIssue: (path: string, action: FileIssueAction) => Promise<boolean>;
  importFiles: (filePaths?: string[]) => Promise<MidiFile[]>;
  scanFolder: (folderPath?: string, options?: { includeSongs?: boolean }) => Promise<MidiFile[]>;
  watchFolder: (folderPath: string | null) => Promise<boolean>;
}

export type FileIssueKind = 'missing' | 'invalid' | 'duplicate' | 'excluded';
export type FileIssueAction = 'restore' | 'forget' | 'useCopy' | 'deleteFile';
export interface LibraryFileIssue {
  path: string;
  title: string;
  kind: FileIssueKind;
  songId: string | null;
  relatedPath: string | null;
  details: string | null;
}

export interface LibraryScanSummary {
  added: number;
  removed: number;
  addedFiles: string[];
  removedFiles: string[];
  newConflicts?: number;
}

export interface PlaylistDetailsInput {
  title: string;
  subtitle?: string;
  icon?: string;
  gradient?: string;
  bannerColor?: string;
}

export interface PlaylistsApi {
  reorderPlaylist: (playlistId: string, songIds: string[]) => Promise<boolean>;
  getPlaylists: () => Promise<any[]>;
  createPlaylist: (title: string, icon?: string, bannerColor?: string, subtitle?: string, gradient?: string) => Promise<any>;
  updatePlaylist: (id: string, details: PlaylistDetailsInput) => Promise<any>;
  deletePlaylist: (id: string) => Promise<boolean>;
  addToPlaylist: (playlistId: string, songId: string) => Promise<boolean>;
  removeFromPlaylist: (playlistId: string, songId: string) => Promise<boolean>;
  getPlaylistSongs: (playlistId: string) => Promise<MidiFile[]>;
}

export interface QueueApi {
  getQueue: () => Promise<MidiFile[]>;
  addToQueue: (songIds: string[]) => Promise<boolean>;
  removeFromQueue: (songIds: string[]) => Promise<boolean>;
  clearQueue: () => Promise<boolean>;
  reorderQueue: (newOrderIds: string[]) => Promise<boolean>;
  setQueue: (songIds: string[], shuffledSongIds: string[], shuffleOnly?: boolean) => Promise<boolean>;
}

export interface GamesApi {
  getConfigs: () => Promise<GameConfigState>;
  getDefaultConfigUpdates: () => Promise<DefaultConfigUpdates>;
  resolveDefaultConfigUpdates: (choices: DefaultConfigChoice[], duplicateChoices: DefaultConfigChoice[]) => Promise<DefaultConfigUpdates>;
  onConfigsChanged: (callback: () => void) => Promise<() => void>;
  getGames: () => Promise<GameInfo[]>;
  getActiveGame: () => Promise<GameInfo>;
  setActiveGame: (gameId: string) => Promise<boolean>;
  setGameLocation: (gameId: string, path: string) => Promise<boolean>;
  getGameStatuses: () => Promise<GameStatus[]>;
  focusGame: (pid: number) => Promise<boolean>;
  tapNotePreview: (pitch: number, isListenMode: boolean) => Promise<boolean>;
  setGameInstrumentMapping: (layout: string, keyPairs: [number, string][], configPaths?: string[], mixed?: boolean) => Promise<boolean>;
  onGameStatusChanged: (callback: (statuses: GameStatus[]) => void) => Promise<() => void>;
  getKeyboardLayouts: () => Promise<Record<string, KeyboardLayoutConfig>>;
  getLayoutPedalDefaults: (layoutId: string) => Promise<PedalBindings>;
  saveLayoutPedalBindings: (layoutId: string, bindings: Partial<PedalBindings> | null) => Promise<boolean>;
  reloadConfigs: () => Promise<GameConfigState>;
  resetConfigs: () => Promise<GameConfigState>;
  openGamesFolder: () => Promise<boolean>;
  openLayoutsFolder: () => Promise<boolean>;
}

export interface StorageUsage {
  /** App data excluding the separately counted categories. */
  appDataBytes: number;
  webViewCacheBytes: number;
  onlineMidiBytes: number;
  modelsBytes: number;
  discoverCacheBytes: number;
  totalBytes: number;
}

export interface LegacyDataStatus {
  detected: boolean;
  dbPath?: string;
  songCount: number;
  playlistCount: number;
  hasUserConfig: boolean;
  midiFolder?: string;
}

export interface LegacyMigrationResult {
  success: boolean;
  songCount: number;
  playlistCount: number;
  error?: string;
}

export interface SettingsApi {
  getStorageUsage: () => Promise<StorageUsage>;
  clearWebViewCache: () => Promise<void>;
  clearDiscoverCache: () => Promise<number>;
  getDataDirectory: () => Promise<string>;
  getLegacyDataStatus: () => Promise<LegacyDataStatus>;
  migrateLegacyData: (importData: boolean, removeLegacy: boolean) => Promise<LegacyMigrationResult>;
  getSettings: () => Promise<Partial<AppSettings>>;
  updateSettings: (partial: SettingsPatch) => Promise<boolean>;
  resetSettings: () => Promise<boolean>;
  clearAppData: () => Promise<void>;
  browseFolder: (title?: string) => Promise<string | null>;
  openFolderInExplorer: (path?: string) => Promise<boolean>;
  openUrl: (url: string) => Promise<boolean>;
  getAppVersion: () => Promise<string>;
  updateGlobalHotkeys: (enabled: boolean, bindings: HotkeyBinding[]) => Promise<boolean>;
  getHotkeyBindings?: () => Promise<DesktopHotkeyBinding[]>;
  onHotkeyBindingsChanged?: (callback: (bindings: DesktopHotkeyBinding[]) => void) => () => void;
  onHotkeyError?: (callback: (error: string) => void) => () => void;
  updateSongDefaults: (defaults: any, applyToExisting?: OnboardingSongDefaultsApplication) => Promise<boolean>;
  browseGameExecutable: () => Promise<string | null>;
  browseSoundFont: () => Promise<string | null>;
}

export type ModelLink = { kind: 'addModel'; url: string; model: string | null };
export type DeepLink =
  | { kind: 'addSource'; url: string }
  | ModelLink
  | { kind: 'selectModel'; model: string };

export interface DeepLinkApi {
  takePending(): Promise<DeepLink[]>;
  /** Fires once on registration for launch arguments, then for new links. */
  onPending(callback: () => void): () => void;
}

export interface OnlineMidiApi {
  account(sourceId: string): Promise<SourceAccount>;
  signIn(sourceId: string): Promise<SourceAccount>;
  saveCookie(sourceId: string, cookie: string): Promise<SourceAccount>;
  cancelSignIn(sourceId: string): Promise<void>;
  forgetAccount(sourceId: string): Promise<void>;
  directory(): Promise<DiscoverySource[]>;
  resolveSource(manifestUrl: string): Promise<MidiSourceInstallation>;
  checkConnection(manifestUrl: string, sourceId: string, localOnly?: boolean): Promise<SourceConnectionCheck>;
  health(sourceId: string, interactive?: boolean): Promise<SourceHealthResponse>;
  downloads(): Promise<[sourceId: string, itemId: string, path: string][]>;
  sources(): Promise<DiscoverySource[]>;
  page(sourceId: string, query: string, cursor: string | null, filterField?: DiscoveryFilterField): Promise<DiscoveryPage>;
  details(sourceId: string, id: string): Promise<OnlineMidiItem>;
  tracks(sourceId: string, id: string, canPreview: boolean): Promise<DiscoveryTrack[] | null>;
  image(sourceId: string, url: string): Promise<string>;
  openPreview(sourceId: string, id: string): Promise<{ session: number; sampleRate: number; duration: number; fileHash: string; trackCount: number }>;
  readPreview(session: number): Promise<ArrayBuffer>;
  seekPreview(session: number, position: number): Promise<void>;
  closePreview(session: number): Promise<void>;
  download(sourceId: string, item: OnlineMidiItem, choice?: {path: string; action: 'overwrite' | 'keepBoth'}):
    Promise<{status: 'saved'; path: string; artworkPath?: string; fileHash: string} | {status: 'conflict'; path: string; replaceable: boolean}>;
}

export interface LoggingApi {
  logMessage: (level: string, message: string, channel?: string, caller?: string, file?: string, line?: number) => Promise<void>;
  logStep: (step: string, details?: string) => Promise<void>;
  logPageVisit: (pageName: string, source?: string) => Promise<void>;
  clearLogs: () => Promise<boolean>;
  openLogsFolder: () => Promise<boolean>;
  readLogTail: (channel?: string, maxLines?: number) => Promise<string>;
  setVerbosity: (verbosity: number) => Promise<boolean>;
  setDebugMode: (enabled: boolean) => Promise<boolean>;
}

export interface TelemetryApi {
  setEnabled: (enabled: boolean) => Promise<boolean>;
  sendTest: () => Promise<{ success: boolean; message: string }>;
  captureException: (errorType: string, message: string, stackTrace?: string) => Promise<boolean>;
  captureMessage: (message: string, level?: string) => Promise<boolean>;
}

// Full typed API exposed to renderer window.api
export interface AppWindowApi {
  converter: import('./converter').ConverterApi;
  system: import('./system').SystemApi;
  midiInput: import('./midiInput').MidiInputApi;
  updates: import('./update').UpdatesApi;
  window: WindowControlApi;
  playback: PlaybackApi;
  songs: SongsApi;
  queue: QueueApi;
  games: GamesApi;
  settings: SettingsApi;
  deepLinks: DeepLinkApi;
  onlineMidi: OnlineMidiApi;
  playlists: PlaylistsApi;
  logging: LoggingApi;
  telemetry: TelemetryApi;
}

declare global {
  interface Window {
    api?: AppWindowApi;
  }
}
