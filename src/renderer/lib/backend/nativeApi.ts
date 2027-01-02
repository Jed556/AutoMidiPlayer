import { DEFAULT_APP_SETTINGS } from '../../../shared/defaults/settings.js';
import type { AppWindowApi, PedalState, ChordWheelState, KeyPageState, ArrangementState, SongSettingsContext, LibraryFileIssue, StorageUsage, LegacyDataStatus, LegacyMigrationResult } from '$shared/types/ipc.js';
import type { GameStatus, GameConfigState, ConfigIssue, KeyboardLayoutConfig, DefaultConfigUpdates } from '$shared/types/games.js';
import type { MidiFile } from '$shared/types/midi.js';
import type { ScreenColorResult, SystemSnapshot } from '$shared/types/system.js';
import type { MidiInputState } from '$shared/types/midiInput.js';
import { discoveryPage, discoveryItem } from '$shared/types/onlineMidi.js';
import type { DiscoverySource } from '$shared/types/onlineMidi.js';
import type { PlaybackStatus } from '$shared/types/playback.js';
import type { AppSettings, SettingsPatch, PedalBindings } from '$shared/types/settings.js';
import type { UpdateProgress, PreparedUpdate } from '$shared/types/update.js';
import { logger } from '../infrastructure/logger.js';
import { telemetry } from '../infrastructure/telemetry.js';
import { getMarkerNoteDisplay } from '../utils/musicConstants.js';
import {
  loadedBundleToGameInfo,
  loadedMidiToMidiFile,
  songRecordToMidiFile,
  type RawLoadedBundle,
  type RawLoadedMidiFile,
  type RawSongRecord,
} from './mappers.js';
import { clearTauriAppData, invokeTauri, isTauriEnvironment, listenTauri, runTauriCommand } from './runtime.js';

function serializeSongSettings(song: MidiFile) {
  const transpose = song.transposeMode === 'Ignore'
    ? 0
    : song.transposeMode === 'Up'
      ? 2
      : song.transposeMode === 'Down'
        ? 3
        : 1;
  const keyChanges = song.keyMarkers?.length
    ? JSON.stringify(song.keyMarkers.map((marker) => ({
      TimeMs: marker.timeMs ?? Math.round((marker.time ?? 0) * 1000),
      KeyOffset: marker.keyOffset,
      Transpose: marker.transpose ?? null,
      Label: getMarkerNoteDisplay(marker.keyOffset, marker.label || marker.noteDisplay || marker.key),
    })))
    : null;

  return {
    key: song.keyOffset,
    baseKey: song.baseKey === null ? null : song.baseKeyOffset,
    transpose,
    disabledTracks: song.tracks.filter((track) => track.isMuted).map((track) => track.index).join(',') || null,
    keyChanges,
    speed: song.speed,
    mergeNotes: song.mergeNotes ?? DEFAULT_APP_SETTINGS.defaultMergeNotes,
    mergeMilliseconds: song.mergeToleranceMs ?? DEFAULT_APP_SETTINGS.defaultMergeToleranceMs,
    holdNotes: song.holdNotes,
    tapThresholdMs: song.tapThresholdMs ?? DEFAULT_APP_SETTINGS.defaultTapThresholdMs,
    chordDetectionMilliseconds: song.chordDetectionMilliseconds ?? DEFAULT_APP_SETTINGS.defaultChordDetectionMilliseconds,
    enableKeyChangeMarkers: song.enableKeyChangeMarkers ?? DEFAULT_APP_SETTINGS.defaultEnableKeyChangeMarkers,
  };
}

/** The renderer's sole, native Tauri backend boundary. */
export function createAppApi(): AppWindowApi {
  let songSettingsContext: SongSettingsContext | null = null;
  let convertFileSrcFn: ((filePath: string) => string) | null = null;
  const updateCommand = async (command: string, onProgress: (progress: UpdateProgress) => void) => {
    const { Channel } = await import('@tauri-apps/api/core');
    const channel = new Channel<UpdateProgress>();
    channel.onmessage = onProgress;
    await invokeTauri<void>('Updates', command, { onProgress: channel });
  };
  const getSettings = () => invokeTauri<Partial<AppSettings>>('Settings', 'get_app_settings', undefined);
  let settingsWrites: Promise<unknown> = Promise.resolve();
  const enqueueSettingsWrite = (write: () => Promise<boolean>) => {
    const result = settingsWrites.then(write);
    settingsWrites = result.catch(() => {});
    return result;
  };
  const updateSettings = (settings: SettingsPatch) => {
    const snapshot = JSON.parse(JSON.stringify(settings)) as SettingsPatch;
    return enqueueSettingsWrite(() =>
      invokeTauri<boolean>('Settings', 'update_app_settings', { settings: snapshot }));
  };
  const getConvertFileSrc = async (): Promise<((filePath: string) => string) | undefined> => {
    if (!isTauriEnvironment) return undefined;
    if (!convertFileSrcFn) {
      ({ convertFileSrc: convertFileSrcFn } = await import('@tauri-apps/api/core'));
    }
    return convertFileSrcFn ?? undefined;
  };
  const mapSongs = async (records: RawSongRecord[]) => {
    const convertFileSrc = records.some((record) => record.imagePath)
      ? await getConvertFileSrc()
      : undefined;
    return records.map((record) => songRecordToMidiFile(record, convertFileSrc));
  };
  const mapSong = async (record: RawSongRecord) => {
    const convertFileSrc = record.imagePath ? await getConvertFileSrc() : undefined;
    return songRecordToMidiFile(record, convertFileSrc);
  };
  const getSongs = () => invokeTauri<RawSongRecord[]>('Songs', 'get_library_songs', { context: songSettingsContext })
    .then(mapSongs);
  const getConfigs = async (reload: boolean | 'reset' = false): Promise<GameConfigState> => {
    const { convertFileSrc } = await import('@tauri-apps/api/core');
    const [snapshot, settings] = await Promise.all([
      invokeTauri<{ games: RawLoadedBundle[]; layouts: Record<string, KeyboardLayoutConfig>; issues: ConfigIssue[] }>(
        'Games', reload === 'reset' ? 'reset_game_configs' : reload ? 'reload_game_configs' : 'get_game_configs', undefined),
      getSettings(),
    ]);
    return {
      issues: snapshot.issues,
      games: snapshot.games.map((bundle, index) => ({
        ...loadedBundleToGameInfo(bundle, snapshot.layouts, convertFileSrc),
        isSelected: settings.activeGameId
          ? bundle.config.id === settings.activeGameId
          : index === 0,
      })),
    };
  };
  const getGames = async () => (await getConfigs()).games;

  return {
    converter: {
      openAudio: async (title, extensions, multiple = true) => {
        const { open } = await import('@tauri-apps/plugin-dialog');
        const selected = await open({ title, multiple, filters: [{ name: title, extensions: [...extensions] }] });
        return Array.isArray(selected) ? selected : selected ? [selected] : [];
      },
      pickModel: async (title, folder) => {
        const { open } = await import('@tauri-apps/plugin-dialog');
        return open({ title, directory: folder, multiple: false,
          ...(!folder && { filters: [{ name: title, extensions: ['gguf', 'json'] }] }) });
      },
      addon: action => invokeTauri('Converter', 'converter_addon', { action }),
      localModels: () => invokeTauri('Converter', 'converter_local_models', undefined),
      openModelsFolder: () => invokeTauri('Converter', 'open_models_folder', undefined),
      snapshot: () => invokeTauri('Converter', 'converter_snapshot', undefined),
      verifyLocal: () => invokeTauri('Converter', 'converter_verify_local', undefined),
      refresh: (manual) => invokeTauri('Converter', 'converter_refresh', { manual }),
      importAudio: (paths) => invokeTauri('Converter', 'converter_import', { paths }),
      waveform: (draftId) => invokeTauri('Converter', 'converter_waveform', { draftId }),
      midiPeaks: (draftId, versionId, tile, levels, unseenGain, extraVersionIds) =>
        invokeTauri('Converter', 'converter_midi_peaks', { draftId, versionId, tile, levels,
          ...(unseenGain !== undefined && { unseenGain }),
          ...(extraVersionIds?.length && { extraVersionIds }) }),
      releaseScore: (versionId) => invokeTauri('Converter', 'converter_release_score', { versionId }),
      result: (draftId, versionId) => invokeTauri('Converter', 'converter_result', { draftId, versionId }),
      notes: (draftId, versionId, after) => invokeTauri('Converter', 'converter_notes', { draftId, versionId, after }),
      review: (draftId, versionId, controls) => invokeTauri('Converter', 'converter_review', { draftId, versionId, controls }),
      combine: (draftId, partIds) => invokeTauri('Converter', 'converter_combine', { draftId, partIds }),
      renameVersion: (draftId, versionId, name) => invokeTauri('Converter', 'converter_rename_version', { draftId, versionId, name }),
      removeVersion: (draftId, versionId) => invokeTauri('Converter', 'converter_remove_version', { draftId, versionId }),
      save: async (request) => {
        await settingsWrites;
        return invokeTauri('Converter', 'converter_save', { request });
      },
      discard: (draftId) => invokeTauri('Converter', 'converter_discard', { draftId }),
      hardware: (modelId, sha256) => invokeTauri('Converter', 'converter_hardware',
        modelId ? { modelId, sha256 } : undefined),
      visibility: visible => invokeTauri<void>('Converter', 'converter_visibility', { visible }),
      prepare: async (selection, opening) => {
        await settingsWrites;
        return invokeTauri<void>('Converter', 'converter_prepare', opening ? { selection, opening } : { selection });
      },
      uploadOffer: request => invokeTauri('Converter', 'converter_upload_offer', { request }),
      remote: action => invokeTauri('Converter', 'converter_remote', { action }),
      execute: async (request) => {
        await settingsWrites;
        return invokeTauri<void>('Converter', 'converter_execute', { request });
      },
      progress: () => invokeTauri('Converter', 'converter_progress', undefined),
      control: async (attempt, action) => {
        if (action.kind === 'continue') await settingsWrites;
        return invokeTauri<void>('Converter', 'converter_control', { attempt, action });
      },
      hold: (held, present) => invokeTauri('Converter', 'converter_hold', { held, present }),
      locate: (draftId, path) => invokeTauri('Converter', 'converter_locate', { draftId, path }),
      cancel: (attempt) => invokeTauri('Converter', 'converter_cancel', { attempt }),
      preview: (draftId, request) => invokeTauri('Converter', 'converter_preview', { draftId, request }),
    },
    system: {
      getSnapshot: () => invokeTauri<SystemSnapshot>('System', 'get_system_snapshot', undefined),
      pickScreenColor: (format, durationMs, toast, snapshot) =>
        invokeTauri<ScreenColorResult>('System', 'pick_screen_color', { format, durationMs, toast, snapshot }),
      cancelScreenColorPick: () => invokeTauri<void>('System', 'eyedropper_finish', { rgb: null, failed: false }),
      macosAccessibilityGranted: () => invokeTauri<boolean>('System', 'macos_accessibility_granted', undefined),
      openMacosAccessibilitySettings: () => invokeTauri<void>('System', 'open_macos_accessibility_settings', undefined),
      macosScreenRecordingGranted: () => invokeTauri<boolean>('System', 'macos_screen_recording_granted', undefined),
      requestMacosScreenRecording: () => invokeTauri<boolean>('System', 'request_macos_screen_recording', undefined),
      openMacosScreenRecordingSettings: () => invokeTauri<void>('System', 'open_macos_screen_recording_settings', undefined),
    },
    midiInput: {
      getState: () => invokeTauri<MidiInputState>('MidiInput', 'get_midi_input_state', undefined),
      refreshPorts: () => invokeTauri<MidiInputState>('MidiInput', 'refresh_midi_inputs', undefined),
      selectPort: (portId) => invokeTauri<MidiInputState>('MidiInput', 'select_midi_input', { portId }),
      start: () => invokeTauri<MidiInputState>('MidiInput', 'start_midi_input', undefined),
      stop: () => invokeTauri<MidiInputState>('MidiInput', 'stop_midi_input', undefined),
      onStateChanged: (callback) => listenTauri('midi-input:state', callback),
    },
    updates: {
      prepare: (tagName) => invokeTauri<PreparedUpdate>('Updates', 'prepare_update', { tagName }),
      download: (onProgress) => updateCommand('download_update', onProgress),
      install: async (onProgress) => {
        // Finish queued preferences writes before the installer exits the process.
        await settingsWrites;
        await updateCommand('install_update', onProgress);
      },
      complete: () => invokeTauri<void>('Updates', 'complete_update', undefined),
    },
    window: {
      minimize: () => invokeTauri<void>('Window', 'minimize_window', undefined),
      maximize: () => invokeTauri<boolean>('Window', 'maximize_window', undefined),
      close: () => invokeTauri<void>('Window', 'close_window', undefined),
      completeClose: (cancel = false) => invokeTauri<void>('Window', 'complete_window_close', { cancel }),
      isMaximized: () => invokeTauri<boolean>('Window', 'is_maximized', undefined),
      setTitle: (title: string) => invokeTauri<void>('Window', 'set_window_title', { title }),
      setBackgroundColor: (color) => invokeTauri<void>('Window', 'set_window_background', { color }),
      onMaximizedChanged: (callback) => listenTauri('window:maximized', callback),
    },

    playback: {
      onMediaControl: (callback) => listenTauri('playback:media_action', callback),
      syncMediaControls: (snapshot) => invokeTauri<void>('Playback', 'sync_media_controls', { snapshot }),
      play: () => invokeTauri<boolean>('Playback', 'play_song', undefined),
      pause: () => invokeTauri<boolean>('Playback', 'pause_song', undefined),
      stop: () => invokeTauri<boolean>('Playback', 'stop_song', undefined),
      seek: (positionMs, seekId) => invokeTauri<boolean>('Playback', 'seek_song', { ms: Math.round(positionMs), seekId }),
      setSpeed: (speed) => invokeTauri<boolean>('Playback', 'set_playback_speed', { speed }),
      setVolume: (volume) => invokeTauri<boolean>('Playback', 'set_master_volume', { volume: volume / 100 }),
      setKeyOffset: (offset) => invokeTauri<boolean>('Playback', 'set_key_offset', { offset }),
      setTransposeMode: (mode) => invokeTauri<boolean>('Playback', 'set_transpose_mode', { mode }),
      setTrackMuted: (trackIndex, muted) => invokeTauri<boolean>('Playback', 'set_track_muted', { trackIndex, muted }),
      setTrackVolume: (trackIndex, volume) => invokeTauri<boolean>('Playback', 'set_track_volume', { trackIndex, volume }),
      setListenMode: (enabled) => invokeTauri<boolean>('Playback', 'set_listen_mode', { enabled }),
      setNoteTiming: (holdNotes, tapThresholdMs) => invokeTauri<boolean>('Playback', 'set_note_timing', { holdNotes, tapThresholdMs }),
      setNoteProcessing: (mergeNotes, mergeToleranceMs, chordDetectionMilliseconds) =>
        invokeTauri<boolean>('Playback', 'set_note_processing', { mergeNotes, mergeToleranceMs, chordDetectionMilliseconds }),
      getChordWheelState: () => invokeTauri<ChordWheelState>('Playback', 'get_chord_wheel_state', undefined),
      getGuitarMode: () => invokeTauri<'chords' | 'frets' | null>('Playback', 'get_guitar_mode', undefined),
      syncGuitarMode: (mode) => invokeTauri<void>('Playback', 'sync_guitar_mode', { mode }),
      onArrangement: (callback) => listenTauri<ArrangementState>('playback:arrangement', callback),
      setGuitarMode: (mode) => invokeTauri<boolean>('Playback', 'set_guitar_mode', { mode }),
      syncGuitarTimbre: (timbre) => invokeTauri<void>('Playback', 'sync_guitar_timbre', { timbre }),
      setGuitarTimbreMode: (mode) => invokeTauri<boolean>('Playback', 'set_guitar_timbre_mode', { mode }),
      setChordWheelPage: (page, send) => invokeTauri<boolean>('Playback', 'set_chord_wheel_page', { page, send }),
      onChordWheelState: (callback) => listenTauri<ChordWheelState>('playback:chord_wheel', callback),
      getKeyPageState: () => invokeTauri<KeyPageState>('Playback', 'get_key_page_state', undefined),
      setKeyPage: (page, send) => invokeTauri<boolean>('Playback', 'set_key_page', { page, send }),
      onKeyPageState: (callback) => listenTauri<KeyPageState>('playback:key_page', callback),
      setKeyMarkers: (markers) => invokeTauri<boolean>('Playback', 'set_key_markers', {
        markers: markers.map((marker) => ({
          timeMs: marker.timeMs ?? Math.round((marker.time ?? 0) * 1000),
          keyOffset: marker.keyOffset ?? 0,
          transpose: marker.transpose ?? null,
          label: marker.label || marker.noteDisplay || marker.key || '',
        })),
      }),
      setKeyMarkersEnabled: (enabled) =>
        invokeTauri<boolean>('Playback', 'set_key_markers_enabled', { enabled }),
      detectKeySignatures: (filePath) =>
        invokeTauri<unknown[]>('Playback', 'detect_key_signatures', { filePath }),
      onStateChanged: (callback) => listenTauri<PlaybackStatus>(
        'playback:state_changed',
        callback,
      ),
      onTimeUpdate: (callback) => listenTauri<{ timeMs: number; seekId: number }>('playback:time', callback),
      onPedalState: (callback) => listenTauri<PedalState>('playback:pedals', callback),
      onNoteEvent: (callback) => listenTauri<number[]>('playback:notes', callback),
      onTrackNoteEvent: (callback) => listenTauri<{ pitch: number; track_index?: number; trackIndex?: number }[]>(
        'playback:track_notes',
        (notes) => callback(notes.map((note) => ({
          pitch: note.pitch,
          trackIndex: note.track_index ?? note.trackIndex ?? 0,
        }))),
      ),
      loadMidiFile: async (path) => {
        const context = songSettingsContext;
        const parsed = loadedMidiToMidiFile(await invokeTauri<RawLoadedMidiFile>('Playback', 'load_midi_file', { path }));
        const record = await invokeTauri<RawSongRecord | null>('Songs', 'get_song_settings', { id: parsed.id, context });
        if (!record) return parsed;
        const saved = await mapSong(record);
        const disabled = new Set((saved.disabledTracks ?? '').split(',').filter(Boolean).map(Number));
        return {
          ...saved, durationMs: parsed.durationMs, durationSeconds: parsed.durationSeconds,
          nativeBpm: parsed.nativeBpm, bpm: saved.bpmOverride ?? parsed.bpm,
          notes: parsed.notes,
          tracks: parsed.tracks.map(track => ({ ...track, isMuted: disabled.has(track.index), muted: disabled.has(track.index) })),
        };
      },
      setUiFps: (fps) => invokeTauri<boolean>('Playback', 'set_ui_fps', { fps }),
      setSynthMode: (mode) => invokeTauri<boolean>('Playback', 'set_synth_mode', { mode }),
      configureSoundFontStack: (names) => invokeTauri<boolean>('Playback', 'configure_soundfont_stack', { names }),
      listSoundFonts: () => invokeTauri<string[]>('Playback', 'list_soundfonts', undefined),
      listPresetSoundFonts: () => invokeTauri<string[]>('Playback', 'list_preset_soundfonts', undefined),
      onSoundFontsChanged: (callback) => listenTauri('soundfonts:changed', callback),
      addSoundFont: (path) => invokeTauri<string>('Playback', 'add_soundfont', { path }),
      loadSoundFont: (name) => invokeTauri<boolean>('Playback', 'load_soundfont', { name }),
      deleteSoundFont: (name) => invokeTauri<boolean>('Playback', 'delete_soundfont', { name }),
      loadPresetSoundFont: (name) => invokeTauri<boolean>('Playback', 'load_preset_soundfont', { name }),
      loadCustomSoundFont: (path) => invokeTauri<boolean>('Playback', 'load_custom_soundfont', { path }),
      resetSoundFont: () => invokeTauri<boolean>('Playback', 'reset_soundfont', undefined),
      panicStop: () => invokeTauri<boolean>('Playback', 'panic_stop', undefined),
    },

    songs: {
      setSettingsContext: (context) => { songSettingsContext = context ? { ...context } : null; },
      getSnapshot: async () => {
        const { songs, fileIssues } = await invokeTauri<{ songs: RawSongRecord[]; fileIssues: LibraryFileIssue[] }>(
          'Songs', 'get_library_snapshot', { context: songSettingsContext });
        return { songs: await mapSongs(songs), fileIssues };
      },
      getSongs,
      reorderLibrary: songIds => invokeTauri<boolean>('Songs', 'reorder_library', { songIds }),
      readMidiFile: async (path) => loadedMidiToMidiFile(
        await invokeTauri<RawLoadedMidiFile>('Songs', 'read_midi_file', { path })),
      getSongById: async (id) => {
        const record = await invokeTauri<RawSongRecord | null>('Songs', 'get_song_settings', { id, context: songSettingsContext });
        return record ? mapSong(record) : null;
      },
      saveSong: (song, scope) => invokeTauri<boolean>('Songs', 'save_song_settings', {
        id: song.id,
        settings: serializeSongSettings(song),
        scope,
      }),
      saveSongSettings: (id, settings, scope) =>
        invokeTauri<boolean>('Songs', 'save_song_settings', { id, settings, scope }),
      saveSongMetadata: (id, metadata) =>
        invokeTauri<boolean>('Songs', 'save_song_metadata', { id, metadata }),
      saveSongDetails: (id, details, scope) =>
        invokeTauri<boolean>('Songs', 'save_song_details', { id, details, scope }),
      chooseSongCover: async (title) => {
        const convertFileSrc = await getConvertFileSrc();
        if (!convertFileSrc) return null;
        const { open } = await import('@tauri-apps/plugin-dialog');
        const path = await open({
          title, multiple: false,
          filters: [{ name: title, extensions: ['png', 'jpg', 'jpeg', 'webp', 'gif'] }],
        });
        return path ? { path, url: convertFileSrc(path) } : null;
      },
      analyzeSongFile: (path) => invokeTauri('Songs', 'analyze_song_file', { path }),
      revealSongFile: (path) => invokeTauri('Songs', 'reveal_song_file', { path }),
      deleteSong: (id) => invokeTauri<boolean>('Songs', 'delete_song', { id }),
      excludeSongs: (ids) => invokeTauri<boolean>('Songs', 'exclude_library_songs', { ids }),
      getFileIssues: () => invokeTauri('Songs', 'get_library_file_issues', undefined),
      resolveFileIssue: (path, action) => invokeTauri('Songs', 'resolve_library_file_issue', { path, action }),
      importFiles: async (paths) => {
        let selectedPaths = paths;
        if (!selectedPaths?.length) {
          if (!isTauriEnvironment) return [];
          const { open } = await import('@tauri-apps/plugin-dialog');
          const selection = await open({
            multiple: true,
            filters: [
              { name: 'Supported Songs', extensions: ['mid', 'midi', 'gp', 'gpx', 'gp5', 'gp4', 'gp3'] },
              { name: 'MIDI Files', extensions: ['mid', 'midi'] },
              { name: 'Guitar Pro Files', extensions: ['gp', 'gpx', 'gp5', 'gp4', 'gp3'] },
            ],
          });
          if (!selection) return [];
          selectedPaths = Array.isArray(selection) ? selection : [selection];
        }
        const records = await invokeTauri<RawSongRecord[]>('Songs', 'import_midi_files', { paths: selectedPaths });
        return mapSongs(records);
      },
      scanFolder: async (folderPath, { includeSongs = true } = {}) => {
        if (!folderPath?.trim()) {
          throw new Error('Choose a MIDI library folder in Settings before scanning.');
        }
        await invokeTauri('Songs', 'scan_library_folder', { folderPath });
        // Startup and library refresh load the resolved songs themselves.
        return includeSongs ? getSongs() : [];
      },
      watchFolder: (folderPath) => invokeTauri<boolean>('Songs', 'watch_library_folder', { folderPath }),
    },

    playlists: {
      reorderPlaylist: (playlistId, songIds) => invokeTauri<boolean>('Playlists', 'reorder_playlist', { playlistId, songIds }),
      getPlaylists: () => invokeTauri('Playlists', 'get_playlists', undefined),
      createPlaylist: (title, icon, bannerColor, subtitle, gradient) =>
        invokeTauri('Playlists', 'create_playlist', { title, subtitle, icon, gradient, bannerColor }),
      updatePlaylist: (id, details) =>
        invokeTauri('Playlists', 'update_playlist', { id, ...details }),
      deletePlaylist: (id) => invokeTauri<boolean>('Playlists', 'delete_playlist', { id }),
      addToPlaylist: (playlistId, songId) =>
        invokeTauri<boolean>('Playlists', 'add_to_playlist', { playlistId, songId }),
      removeFromPlaylist: (playlistId, songId) =>
        invokeTauri<boolean>('Playlists', 'remove_from_playlist', { playlistId, songId }),
      getPlaylistSongs: (playlistId) => invokeTauri<RawSongRecord[]>(
        'Playlists',
        'get_playlist_songs',
        { playlistId, context: songSettingsContext },
      ).then(mapSongs),
    },

    queue: {
      getQueue: () => invokeTauri<RawSongRecord[]>('Queue', 'get_queue_songs', { context: songSettingsContext })
        .then(mapSongs),
      addToQueue: (songIds) => invokeTauri<boolean>('Queue', 'add_to_queue', { songIds }),
      removeFromQueue: (songIds) => invokeTauri<boolean>('Queue', 'remove_from_queue', { songIds }),
      clearQueue: () => invokeTauri<boolean>('Queue', 'clear_queue', undefined),
      reorderQueue: (songIds) => invokeTauri<boolean>('Queue', 'reorder_queue', { songIds }),
      setQueue: (songIds, shuffledSongIds, shuffleOnly = false) =>
        invokeTauri<boolean>('Queue', 'set_queue', { songIds, shuffledSongIds, shuffleOnly }),
    },

    games: {
      getConfigs,
      getDefaultConfigUpdates: () => invokeTauri<DefaultConfigUpdates>('Games', 'get_default_config_updates', undefined),
      resolveDefaultConfigUpdates: (choices, duplicateChoices) => invokeTauri<DefaultConfigUpdates>('Games', 'resolve_default_config_updates', { choices, duplicateChoices }),
      onConfigsChanged: async (callback) => {
        if (!isTauriEnvironment) return () => {};
        const { listen } = await import('@tauri-apps/api/event');
        return listen('configs:changed', callback);
      },
      getGames,
      getActiveGame: async () => {
        const games = await getGames();
        const activeGame = games.find((game) => game.isSelected) || games[0];
        if (!activeGame) throw new Error('No game profiles are configured.');
        return activeGame;
      },
      setActiveGame: (gameId) => updateSettings({ activeGameId: gameId }),
      setGameLocation: (gameId, path) => updateSettings({ gameLocations: { [gameId]: path } }),
      getGameStatuses: () => invokeTauri<GameStatus[]>('Games', 'get_game_statuses', undefined),
      focusGame: (pid) => invokeTauri<boolean>('Games', 'focus_game', { pid }),
      tapNotePreview: (pitch, isListenMode) =>
        invokeTauri<boolean>('Games', 'tap_note_preview', { pitch, isListenMode }),
      setGameInstrumentMapping: (layout, keyPairs, configPaths, mixed) =>
        invokeTauri<boolean>('Games', 'set_game_instrument_mapping', { layout, keyPairs, configPaths, mixed }),
      getKeyboardLayouts: () =>
        invokeTauri<Record<string, KeyboardLayoutConfig>>('Games', 'get_keyboard_layouts', undefined),
      getLayoutPedalDefaults: (layoutId) =>
        invokeTauri<PedalBindings>('Games', 'get_layout_pedal_defaults', { layoutId }),
      saveLayoutPedalBindings: (layoutId, bindings) =>
        invokeTauri<boolean>('Games', 'save_layout_pedal_bindings', { layoutId, bindings }),
      reloadConfigs: () => getConfigs(true),
      resetConfigs: () => getConfigs('reset'),
      openGamesFolder: () => runTauriCommand('Games', 'open_games_folder'),
      openLayoutsFolder: () => runTauriCommand('Games', 'open_layouts_folder'),
      onGameStatusChanged: async (callback) => {
        if (!isTauriEnvironment) return () => {};
        const { listen } = await import('@tauri-apps/api/event');
        return listen<GameStatus[]>('games:status_updated', event => callback(event.payload));
      },
    },

    settings: {
      getStorageUsage: async () => {
        await settingsWrites;
        return invokeTauri<StorageUsage>('Storage', 'get_storage_usage', undefined);
      },
      clearWebViewCache: () => invokeTauri<void>('Storage', 'clear_webview_cache', undefined),
      clearDiscoverCache: async () => {
        const bytes = await invokeTauri<number>('Storage', 'clear_discover_cache', undefined);
        if (typeof window !== 'undefined') window.dispatchEvent(new Event('amp:discover-cache-cleared'));
        return bytes;
      },
      getDataDirectory: () => invokeTauri<string>('Settings', 'get_data_directory', undefined),
      getLegacyDataStatus: () => invokeTauri<LegacyDataStatus>('Settings', 'check_legacy_data', undefined),
      migrateLegacyData: (importData, removeLegacy) => invokeTauri<LegacyMigrationResult>('Settings', 'migrate_legacy_data', { importData, removeLegacy }),
      getSettings,
      updateSettings,
      resetSettings: () => enqueueSettingsWrite(() => invokeTauri<boolean>('Settings', 'reset_app_settings', undefined)),
      clearAppData: async () => { await settingsWrites; await clearTauriAppData(); },
      browseFolder: async (title) => {
        if (!isTauriEnvironment) return null;
        const { open } = await import('@tauri-apps/plugin-dialog');
        const selection = await open({ directory: true, multiple: false, title });
        return selection ? (Array.isArray(selection) ? selection[0] ?? null : selection) : null;
      },
      browseGameExecutable: async () => {
        if (!isTauriEnvironment) return null;
        const { open } = await import('@tauri-apps/plugin-dialog');
        const snapshot = await invokeTauri<SystemSnapshot>('System', 'get_system_snapshot', undefined);
        const selection = await open({
          multiple: false,
          filters: snapshot.environment.desktopSession === 'windows'
            ? [{ name: 'Game Executable', extensions: ['exe'] }] : undefined,
        });
        return Array.isArray(selection) ? selection[0] ?? null : selection;
      },
      browseSoundFont: async () => {
        if (!isTauriEnvironment) return null;
        const { open } = await import('@tauri-apps/plugin-dialog');
        const selection = await open({
          multiple: false,
          filters: [{ name: 'SoundFont 2 Files', extensions: ['sf2'] }],
        });
        return selection ? (Array.isArray(selection) ? selection[0] ?? null : selection) : null;
      },
      openFolderInExplorer: (path) =>
        invokeTauri('Explorer', 'open_folder_in_explorer', { path }).then(() => true),
      openUrl: (url) => invokeTauri('OpenUrl', 'open_url', { url }).then(() => true),
      getAppVersion: () => invokeTauri<string>('Version', 'get_app_version', undefined),
      updateGlobalHotkeys: (enabled, bindings) =>
        invokeTauri<boolean>('Hotkeys', 'update_global_hotkeys', { enabled, bindings }),
      onHotkeyBindingsChanged: (callback) => listenTauri('hotkeys:bindings_changed', callback),
      getHotkeyBindings: () => invokeTauri('Hotkeys', 'get_hotkey_bindings', undefined),
      onHotkeyError: (callback) => listenTauri('hotkeys:error', callback),
      updateSongDefaults: (defaults, applyToExisting) =>
        invokeTauri<boolean>('Settings', 'update_song_defaults', { defaults, applyToExisting }),
    },

    deepLinks: {
      takePending: () => invokeTauri('DeepLinks', 'take_pending_deep_links', undefined),
      onPending: callback => listenTauri('deep-link:pending', callback, callback),
    },

    onlineMidi: {
      account: sourceId => invokeTauri('Discovery', 'discovery_account', { sourceId }),
      signIn: sourceId => invokeTauri('Discovery', 'discovery_browser_sign_in', { sourceId }),
      saveCookie: (sourceId, cookie) => invokeTauri('Discovery', 'discovery_save_cookie', { sourceId, cookie }),
      cancelSignIn: sourceId => invokeTauri('Discovery', 'discovery_cancel_sign_in', { sourceId }),
      forgetAccount: sourceId => invokeTauri('Discovery', 'discovery_forget_account', { sourceId }),
      downloads: () => invokeTauri('Discovery', 'discovery_downloads', undefined),
      directory: () => invokeTauri('Discovery', 'discovery_directory', undefined),
      resolveSource: manifestUrl => invokeTauri('Discovery', 'discovery_resolve_source', { manifestUrl }),
      checkConnection: (manifestUrl, sourceId, localOnly = false) =>
        invokeTauri('Discovery', 'discovery_check_connection', { manifestUrl, sourceId, localOnly }),
      health: async (sourceId, interactive = false) => {
        await settingsWrites;
        return invokeTauri('Discovery', 'discovery_health', { sourceId, interactive });
      },
      sources: async () => {
        await settingsWrites;
        return invokeTauri('Discovery', 'discovery_sources', undefined);
      },
      page: async (sourceId, query, cursor, filterField) => {
        const payload = filterField
          ? { sourceId, query, cursor, filterField }
          : { sourceId, query, cursor };
        const { data, stale, endpoints } = await invokeTauri<{ data: unknown; stale: boolean; endpoints?: DiscoverySource['endpoints'] }>('Discovery', 'discovery_catalog', payload);
        return { ...discoveryPage(data), stale, endpoints };
      },
      details: async (sourceId, id) => discoveryItem((await invokeTauri<{ data: unknown }>('Discovery', 'discovery_catalog', { sourceId, query: '', itemId: id })).data),
      tracks: (sourceId, id, canPreview) => invokeTauri('Discovery', 'discovery_tracks', { sourceId, id, canPreview }),
      image: async (sourceId, url) => {
        const path = await invokeTauri<string>('Discovery', 'discovery_image', { sourceId, url });
        if (!convertFileSrcFn) {
          ({ convertFileSrc: convertFileSrcFn } = await import('@tauri-apps/api/core'));
        }
        return convertFileSrcFn(path);
      },
      openPreview: (sourceId, id) => invokeTauri('Discovery', 'discovery_preview', { sourceId, id }),
      readPreview: session => invokeTauri('Discovery', 'discovery_preview_read', { session }),
      seekPreview: (session, position) => invokeTauri('Discovery', 'discovery_preview_seek', { session, position }),
      closePreview: session => invokeTauri('Discovery', 'discovery_preview_close', { session }),
      download: async (sourceId, item, choice) => {
        await settingsWrites;
        return invokeTauri('Discovery', 'discovery_media', {
          sourceId,
          id: item.id,
          title: item.title,
          artwork: item.artwork ?? null,
          choice,
        });
      },
    },

    logging: {
      logMessage: async (level, message, _channel, caller, file, line) => {
        switch (level.toLowerCase()) {
          case 'error': await logger.error(message, undefined, caller, file, line); break;
          case 'warn':
          case 'warning': await logger.warn(message, caller, file, line); break;
          default: await logger.info(message, caller, file, line);
        }
      },
      logStep: (step, details) => logger.step(step, details),
      logPageVisit: (pageName, source) => logger.pageVisit(pageName, source),
      clearLogs: () => logger.clearLogs(),
      openLogsFolder: () => logger.openLogsFolder(),
      readLogTail: (channel, maxLines) => logger.readTail(channel, maxLines),
      setVerbosity: (verbosity) => logger.setVerbosity(verbosity),
      setDebugMode: (enabled) => logger.setDebugMode(enabled),
    },

    telemetry: {
      setEnabled: (enabled) => telemetry.setEnabled(enabled),
      sendTest: () => telemetry.sendTest(),
      captureException: async (errorType, message, stackTrace) => {
        await telemetry.captureException(new Error(`${errorType}: ${message}\n${stackTrace || ''}`));
        return true;
      },
      captureMessage: async (message, level) => {
        const safeLevel = level === 'warning' || level === 'error' || level === 'fatal' ? level : 'info';
        await telemetry.captureMessage(message, safeLevel);
        return true;
      },
    },
  };
}
