import type { MidiSourceInstallation } from './onlineMidi.js';

export type ThemeMode = 'Light' | 'Dark' | 'System';

export type KeypressMethod = 'SendInput' | 'PostMessage' | 'WindowsHook';

export type OverlapBehavior = 'hold' | 'retrigger';

export type MouseStopClickOption = 'Disabled' | 'LeftClick' | 'RightClick' | 'AnyClick';

export type SearchExpansionDirection = 'left' | 'right';

export interface StudioPreferences {
  zoomX: number;
  zoomY: number;
  isLockedToPlayhead: boolean;
  displayMode: 'Auto' | 'Transpose' | 'NoteModifiers' | 'SongDefault';
  sidebarTab: 'tracks' | 'settings' | 'markers';
}

export interface PlaybackPreferences {
  activeSongId: string | null;
  positionSeconds: number;
  queuePlaylistId: string | null;
  isShuffled: boolean;
  isAutoplay: boolean;
  autoplaySourcePlaylistId: string | null;
  loopMode: 'off' | 'all' | 'single';
  isListenMode: boolean;
  synthMode: 'adapted' | 'raw';
  soundFontGapFilling: boolean;
  soundFontOrder: string[];
  soundFontId: string;
  volume: number;
}

export interface AccentSettings {
  accentColor: string;
  customAccentColor: string | null;
  // A custom swatch can have exactly the same hex value as a preset.
  useCustomAccentColor: boolean;
}

/** Previously granted access in state.json. Always check macOS for live authorization. */
export interface MacosPermissionState {
  accessibility?: boolean;
  screenRecording?: boolean;
}

export interface UiPreferences extends Partial<AccentSettings> {
  macosPermissions?: MacosPermissionState;
  lastViewedPage?: string;
  selectedPlaylistId?: string;
  songsSortMode?: 'custom' | 'title' | 'artist' | 'dateAdded' | 'duration';
  songsSortDirection?: 'asc' | 'desc';
  scrollPositions?: Record<string, { x: number; y: number }>;
  transcriptionSpeeds?: [string, number][];
  studioSidebarCollapsed?: boolean;
  studio?: Partial<StudioPreferences>;
  playback?: Partial<PlaybackPreferences>;
  locale?: 'en-US' | 'zh-CN';
  animationTiming?: number;
  pedalsEnabled?: boolean;
  libraryWidth?: number;
  libraryExpandedWidth?: number;
  songColumnWidths?: Partial<{
    album: number;
    key: number;
    bpm: number;
    transpose: number;
    date: number;
  }>;
  instrumentStage?: 'game' | 'piano';
  instrumentGameSelected?: boolean;
  instrumentPianoSelected?: boolean;
}

export interface KeyBinding {
  key: string;
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  meta?: boolean;
}

export interface HotkeyBinding extends KeyBinding {
  action: 'PlayPause' | 'Next' | 'Previous' | 'SpeedUp' | 'SpeedDown' | 'Panic';
  label: string;
}

export interface ViewHotkeyBinding extends KeyBinding {
  action: 'RollZoomInX' | 'RollZoomOutX' | 'RollResetZoomX' | 'RollZoomInY' | 'RollZoomOutY' | 'RollFitHeight'
    | 'RollSeekBack' | 'RollSeekForward' | 'RollSeekBackFast' | 'RollSeekForwardFast'
    | 'RollScrollUp' | 'RollScrollDown' | 'RollStart' | 'RollEnd'
    | 'RollPreviousMarker' | 'RollNextMarker' | 'RollDeleteMarker'
    | 'SheetZoomIn' | 'SheetZoomOut' | 'SheetFitWidth';
  label: string;
}

export type HotkeyGroup = 'hotkeys' | 'inAppHotkeys' | 'pianoRollHotkeys' | 'sheetHotkeys';

export interface DesktopHotkeyBinding {
  action: string;
  trigger: string;
}

export interface PedalBindings {
  sustainKey: string | null;
  sostenutoKey: string | null;
  unaCordaKey: string | null;
}

export type SettingsPatch = Omit<Partial<AppSettings>, 'midiTranscription'> & {
  midiTranscription?: Partial<AppSettings['midiTranscription']>;
};

export interface AppSettings {
  /** Owned by the native MIDI service; change through MidiInputApi.selectPort. */
  midiInputPortId: string | null;
  /** Set only after first-run setup has saved preferences and imported the library. */
  onboardingCompleted: boolean;
  selectedInstrumentIds?: Record<string, string>;
  selectedLayoutIds?: Record<string, string>;
  /** Selected game profile, persisted alongside the rest of the application settings. */
  activeGameId?: string;
  ui?: UiPreferences;
  theme: ThemeMode;
  reducePianoRollEffects: boolean;
  smoothScrolling: boolean;
  minimizeToTray: boolean;
  closeToTray: boolean;
  autoEnableListenMode: boolean;
  doNotRepeatPlayedSongs: boolean;
  volumeNormalization: boolean;
  keypressMethod?: KeypressMethod;
  enableKeyUp: boolean;
  keyPressDelayMs: number;
  gamePreviewFollowNoteTiming: boolean;
  overlapBehavior: OverlapBehavior;
  repressGapMs: number;
  autoCorrectThreshold: number;
  autoCorrectDefault: { belowKeyCount: number; preferredKeyCount: number | null };
  hotkeysEnabled: boolean;
  mouseStopClick: MouseStopClickOption;
  hotkeys: HotkeyBinding[];
  inAppHotkeysEnabled: boolean;
  inAppHotkeys: HotkeyBinding[];
  pianoRollHotkeys: ViewHotkeyBinding[];
  sheetHotkeys: ViewHotkeyBinding[];
  midiFolder: string;
  downloadToMidiFolder: boolean;
  midiSources: MidiSourceInstallation[];
  midiTranscription: import('./converter').TranscriptionSettings;
  autoScanMidiFolder: boolean;
  gameLocations: Record<string, string>;
  defaultBaseKeyOffset: number;
  defaultKeyOffset: number;
  autoDetectBaseKey: boolean;
  fetchSongDetailsFromSources: boolean;
  resolveSongDetailsFromFilename: boolean;
  defaultTranspose: 'Ignore' | 'Up' | 'Down' | 'Smart';
  defaultSpeed: number;
  defaultHoldNotes: boolean;
  defaultTapThresholdMs: number;
  defaultMergeNotes: boolean;
  defaultMergeToleranceMs: number;
  defaultChordDetectionMilliseconds: number;
  defaultEnableKeyChangeMarkers: boolean;
  autoCheckUpdates: boolean;
  updateCheckFrequency: '10min' | 'hourly' | 'daily' | 'weekly' | 'launch';
  autoDownloadUpdates: boolean;
  includeBetaUpdates: boolean;
  telemetryOptIn: boolean;
  alerts: {
    localTranscription: boolean;
    macosAccessibility: boolean;
    macosAccessibilityLost: boolean;
    macosScreenRecording: boolean;
  };
  debugModeEnabled: boolean;
  crashLogVerbosity: number;
  logPlayedNotes: boolean;
  pageCaching: boolean;
  cacheAutoClean: 'daily' | 'weekly' | 'monthly' | 'never';
  cacheMaxSizeMb: number;
}
