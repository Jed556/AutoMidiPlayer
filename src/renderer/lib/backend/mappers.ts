import { DEFAULT_APP_SETTINGS } from '../../../shared/defaults/settings.js';
import type { GameInfo, InstrumentConfig, InstrumentLayoutStyle, KeyboardLayoutConfig, KeyMatrix } from '$shared/types/games.js';
import { instrumentNotes, normalizeKeyboardLayout, type RawKeyboardLayout } from '../../../shared/utils/instrumentLayout.js';
import type { KeyChangeMarker, MidiFile } from '$shared/types/midi.js';
import { formatSignedOffset, getMarkerNoteDisplay } from '../utils/musicConstants.js';

export interface RawSongRecord {
  id: string;
  sortOrder?: number | null;
  shuffleOrder?: number | null;
  baseKey?: number | null;
  key: number;
  path: string;
  fileHash?: string;
  title?: string;
  artist?: string;
  album?: string;
  albumId?: string;
  dateAdded?: string;
  transpose: number;
  speed?: number;
  bpm?: number;
  disabledTracks?: string;
  mergeNotes?: boolean;
  mergeMilliseconds?: number;
  holdNotes?: boolean;
  tapThresholdMs?: number;
  imagePath?: string;
  imageMissing?: boolean;
  provenance?: MidiFile['provenance'];
  cachedDurationMs?: number;
  cachedNativeBpm?: number;
  chordDetectionMilliseconds?: number;
  keyChanges?: string;
  enableKeyChangeMarkers?: boolean;
  isMissing: boolean;
}

/** The payload emitted by Rust when a MIDI file has been parsed for playback. */
export interface RawLoadedMidiFile {
  id: string;
  title: string;
  artist: string;
  album: string;
  durationMs: number;
  durationSeconds?: number;
  bpm: number;
  tempo?: number;
  filePath: string;
  tracks?: Array<Record<string, unknown>>;
  notes?: Array<Record<string, unknown>>;
}

export interface RawLoadedBundle {
  config: {
    id: string;
    displayName: string;
    shortName?: string;
    processNames: string[];
    windowNames?: string[];
    icon?: string;
    defaultInstrument?: string;
    defaultLayout?: string;
  };
  iconPath?: string;
  instruments: Array<{
    id: string;
    name: string;
    category?: string;
    type?: string;
    layoutStyle?: InstrumentLayoutStyle;
    keys?: KeyMatrix<number>;
    pages?: InstrumentConfig['pages'];
    defaultPage?: number;
    notes?: number[];
    keyboardLayouts?: string[];
    chordLayouts?: string[];
    fretLayouts?: string[];
    guitar?: { tuning: number[]; fretCount: number };
    chords?: InstrumentConfig['chords'];
    pluckStrings?: boolean;
    pagedChords?: boolean;
    pagedFrets?: boolean;
    chordMode?: 'pads' | 'wheel';
    supportsPedals?: boolean;
    supportsChords?: boolean;
    subfolder?: string;
    filePath?: string;
  }>;
  folderPath: string;
  configPath?: string;
}

function toTransposeMode(value: number): MidiFile['transposeMode'] {
  switch (value) {
    case 0: return 'Ignore';
    case 1: return 'Smart';
    case 2: return 'Up';
    case 3: return 'Down';
    default: return DEFAULT_APP_SETTINGS.defaultTranspose;
  }
}

function parseKeyMarkers(keyChanges?: string): KeyChangeMarker[] {
  if (!keyChanges) return [];

  try {
    const parsed: unknown = JSON.parse(keyChanges);
    if (!Array.isArray(parsed)) return [];

    return parsed.map((marker, index) => {
      const record = marker as {
        TimeMs?: number;
        KeyOffset?: number;
        Label?: string;
        Transpose?: number;
      };
      const keyOffset = record.KeyOffset ?? 0;
      const noteDisplay = getMarkerNoteDisplay(keyOffset, record.Label);

      return {
        id: `km-${index}-${record.TimeMs ?? 0}`,
        timeMs: record.TimeMs ?? 0,
        time: (record.TimeMs ?? 0) / 1000,
        key: noteDisplay,
        keyOffset,
        noteDisplay,
        offsetDisplay: formatSignedOffset(keyOffset),
        transpose: record.Transpose,
        label: record.Label,
      };
    });
  } catch {
    return [];
  }
}

export function songRecordToMidiFile(
  record: RawSongRecord,
  convertFileSrc?: (filePath: string) => string,
): MidiFile {
  const durationMs = record.cachedDurationMs ?? 0;
  const bpm = record.bpm ?? record.cachedNativeBpm ?? 120;
  const fileName = record.path.split(/[/\\]/).pop()?.replace(/\.midi?$/i, '') || 'Unknown Song';
  const keyMarkers = parseKeyMarkers(record.keyChanges);
  const rawImagePath = record.imagePath?.trim();
  const coverArtUrl = rawImagePath && !record.imageMissing
    ? (/^(https?:|data:|asset:|blob:)/i.test(rawImagePath)
      ? rawImagePath
      : (convertFileSrc ? convertFileSrc(rawImagePath) : undefined))
    : undefined;

  return {
    id: record.id,
    sortOrder: record.sortOrder,
    shuffleOrder: record.shuffleOrder,
    title: record.title || fileName,
    artist: record.artist || 'Unknown Artist',
    album: record.album || 'Unknown Album',
    durationMs,
    durationSeconds: durationMs / 1000,
    bpm,
    nativeBpm: record.cachedNativeBpm ?? 120,
    bpmOverride: record.bpm ?? null,
    tempo: bpm,
    baseKeyOffset: record.baseKey ?? DEFAULT_APP_SETTINGS.defaultBaseKeyOffset,
    baseKey: record.baseKey ?? null,
    keyOffset: record.key ?? DEFAULT_APP_SETTINGS.defaultKeyOffset,
    transposeMode: toTransposeMode(record.transpose),
    speed: record.speed ?? DEFAULT_APP_SETTINGS.defaultSpeed,
    mergeNotes: record.mergeNotes ?? DEFAULT_APP_SETTINGS.defaultMergeNotes,
    mergeToleranceMs: record.mergeMilliseconds ?? DEFAULT_APP_SETTINGS.defaultMergeToleranceMs,
    holdNotes: record.holdNotes ?? DEFAULT_APP_SETTINGS.defaultHoldNotes,
    tapThresholdMs: record.tapThresholdMs ?? DEFAULT_APP_SETTINGS.defaultTapThresholdMs,
    disabledTracks: record.disabledTracks ?? null,
    chordDetectionMilliseconds: record.chordDetectionMilliseconds ?? DEFAULT_APP_SETTINGS.defaultChordDetectionMilliseconds,
    enableKeyChangeMarkers: record.enableKeyChangeMarkers ?? DEFAULT_APP_SETTINGS.defaultEnableKeyChangeMarkers,
    dateAdded: record.dateAdded || new Date().toISOString(),
    filePath: record.path,
    fileHash: record.fileHash?.toLowerCase(),
    coverArtPath: rawImagePath,
    provenance: record.provenance ?? undefined,
    coverArtUrl,
    isMissing: record.isMissing,
    isFavorite: false,
    tracks: [],
    notes: [],
    keyMarkers,
    keyChanges: keyMarkers.map(({ id, time, key }) => ({ id, time: time ?? 0, key: key ?? '' })),
  };
}

/**
 * Makes native playback payloads conform to the renderer model without
 * inventing notes, tracks, or metadata. It is deliberately a normalizer, not
 * a mock-data enricher.
 */
export function loadedMidiToMidiFile(raw: RawLoadedMidiFile | MidiFile): MidiFile {
  const source = raw as unknown as Record<string, unknown>;
  const durationMs = Number(source.durationMs ?? 0);
  const durationSeconds = Number(source.durationSeconds ?? durationMs / 1000);
  const songEndMs = durationMs > 0 ? durationMs : Number.POSITIVE_INFINITY;
  const bpm = Number(source.bpm ?? source.tempo ?? 120);
  const rawNotes = Array.isArray(source.notes) ? source.notes as Array<Record<string, unknown>> : [];
  const notes = rawNotes.map((note, index) => {
    const noteNumber = Number(note.noteNumber ?? note.pitch ?? 60);
    const startMs = Number(note.startMs ?? (Number(note.startTime ?? 0) * 1000));
    const sourceLengthMs = Number(note.lengthMs ?? (Number(note.duration ?? 0) * 1000));
    const lengthMs = Math.max(0, Math.min(sourceLengthMs, songEndMs - startMs));
    const trackIndex = Number(note.trackIndex ?? 0);

    return {
      id: String(note.id ?? `note-${index}`),
      noteNumber,
      pitch: Number(note.pitch ?? noteNumber),
      rawNoteNumber: Number(note.rawNoteNumber ?? noteNumber),
      startMs,
      startBeat: typeof note.startBeat === 'number' && Number.isFinite(note.startBeat) ? note.startBeat : undefined,
      startTime: Number(note.startTime ?? startMs / 1000),
      lengthMs,
      // lengthMs is the canonical native timeline value. Re-derive the
      // seconds alias so stale or differently-unit duration fields cannot
      // stretch notes beyond the song.
      duration: lengthMs / 1000,
      trackIndex,
      trackId: Number(note.trackId ?? trackIndex + 1),
      velocity: Number(note.velocity ?? 80),
    };
  });
  const rawTracks = Array.isArray(source.tracks) ? source.tracks as Array<Record<string, unknown>> : [];
  const tracks = rawTracks.map((track, index) => {
    const trackIndex = Number(track.index ?? index);
    const trackNotes = notes.filter((note) => note.trackIndex === trackIndex);
    const noteCount = Number(track.noteCount ?? trackNotes.length);
    const timeStartMs = Number(track.timeStartMs ?? track.startMs ?? 0);
    const timeDurationMs = Number(track.timeDurationMs ?? track.durationMs ?? durationMs);
    const minPitch = Number(track.minPitch ?? track.pitchMin ?? 0);
    const maxPitch = Number(track.maxPitch ?? track.pitchMax ?? 0);

    return {
      id: Number(track.id ?? trackIndex + 1),
      index: trackIndex,
      name: String(track.name ?? `Track ${index + 1}`),
      instrument: String(track.instrument ?? track.instrumentName ?? 'Unknown'),
      instrumentName: String(track.instrumentName ?? track.instrument ?? 'Unknown'),
      channel: Number(track.channel ?? 0),
      noteCount,
      playableNotes: Number(track.playableNotes ?? noteCount),
      playablePercentage: Number(track.playablePercentage ?? (noteCount > 0 ? 100 : 0)),
      blackKeyRatio: Number(track.blackKeyRatio ?? 0),
      avgDuration: Number(track.avgDuration ?? track.averageDurationMs ?? track.avgDurationMs ?? 0),
      avgDurationMs: Number(track.avgDurationMs ?? track.averageDurationMs ?? track.avgDuration ?? 0),
      frequentRatio: Number(track.frequentRatio ?? track.frequentNotesRatio ?? 0),
      frequentNotesRatio: Number(track.frequentNotesRatio ?? track.frequentRatio ?? 0),
      timeStartMs,
      timeDurationMs,
      timeEndMs: Number(track.timeEndMs ?? timeStartMs + timeDurationMs),
      minPitch,
      pitchMin: minPitch,
      maxPitch,
      pitchMax: maxPitch,
      avgPitch: Number(track.avgPitch ?? 0),
      muted: Boolean(track.muted ?? track.isMuted),
      isMuted: Boolean(track.isMuted ?? track.muted),
      color: typeof track.color === 'string' ? track.color : undefined,
      isActive: Boolean(track.isActive),
      isExpanded: Boolean(track.isExpanded),
      notes: trackNotes,
    };
  });
  const rawMarkers = Array.isArray(source.keyMarkers) ? source.keyMarkers as Array<Record<string, unknown>> : [];
  const keyMarkers = rawMarkers.map((marker, index) => {
    const timeMs = Number(marker.timeMs ?? (Number(marker.time ?? 0) * 1000));
    const keyOffset = Number(marker.keyOffset ?? 0);
    const noteDisplay = getMarkerNoteDisplay(keyOffset, String(marker.noteDisplay ?? marker.key ?? marker.label ?? ''));

    return {
      id: String(marker.id ?? `key-marker-${index}`),
      timeMs,
      time: Number(marker.time ?? timeMs / 1000),
      key: noteDisplay,
      keyOffset,
      noteDisplay,
      offsetDisplay: String(marker.offsetDisplay ?? formatSignedOffset(keyOffset)),
      transpose: typeof marker.transpose === 'number' ? marker.transpose : null,
      label: typeof marker.label === 'string' ? marker.label : undefined,
    };
  });

  return {
    id: String(source.id ?? ''),
    title: String(source.title ?? 'Unknown Song'),
    artist: String(source.artist ?? 'Unknown Artist'),
    album: String(source.album ?? 'Unknown Album'),
    durationMs,
    durationSeconds,
    bpm,
    tempo: Number(source.tempo ?? bpm),
    nativeBpm: Number(source.nativeBpm ?? bpm),
    bpmOverride: typeof source.bpmOverride === 'number' ? source.bpmOverride : null,
    timeSignature: typeof source.timeSignature === 'string' ? source.timeSignature : undefined,
    overallPlayablePercentage: typeof source.overallPlayablePercentage === 'number'
      ? source.overallPlayablePercentage
      : undefined,
    baseKeyOffset: Number(source.baseKeyOffset ?? DEFAULT_APP_SETTINGS.defaultBaseKeyOffset),
    baseKey: source.baseKey === null ? null : Number(source.baseKey ?? source.baseKeyOffset ?? DEFAULT_APP_SETTINGS.defaultBaseKeyOffset),
    keyOffset: Number(source.keyOffset ?? DEFAULT_APP_SETTINGS.defaultKeyOffset),
    transposeMode: source.transposeMode === 'Ignore' || source.transposeMode === 'Smart' || source.transposeMode === 'Up' || source.transposeMode === 'Down'
      ? source.transposeMode
      : DEFAULT_APP_SETTINGS.defaultTranspose,
    speed: Number(source.speed ?? DEFAULT_APP_SETTINGS.defaultSpeed),
    mergeNotes: typeof source.mergeNotes === 'boolean' ? source.mergeNotes : DEFAULT_APP_SETTINGS.defaultMergeNotes,
    mergeToleranceMs: Number(source.mergeToleranceMs ?? DEFAULT_APP_SETTINGS.defaultMergeToleranceMs),
    holdNotes: typeof source.holdNotes === 'boolean' ? source.holdNotes : DEFAULT_APP_SETTINGS.defaultHoldNotes,
    tapThresholdMs: Number(source.tapThresholdMs ?? DEFAULT_APP_SETTINGS.defaultTapThresholdMs),
    disabledTracks: typeof source.disabledTracks === 'string' ? source.disabledTracks : null,
    chordDetectionMilliseconds: Number(source.chordDetectionMilliseconds ?? DEFAULT_APP_SETTINGS.defaultChordDetectionMilliseconds),
    enableKeyChangeMarkers: typeof source.enableKeyChangeMarkers === 'boolean' ? source.enableKeyChangeMarkers : DEFAULT_APP_SETTINGS.defaultEnableKeyChangeMarkers,
    dateAdded: String(source.dateAdded ?? new Date().toISOString()),
    filePath: String(source.filePath ?? ''),
    fileHash: typeof source.fileHash === 'string' ? source.fileHash : undefined,
    coverArtPath: typeof source.coverArtPath === 'string' ? source.coverArtPath : undefined,
    provenance: source.provenance as MidiFile['provenance'],
    gameId: typeof source.gameId === 'string' ? source.gameId : undefined,
    coverArtUrl: typeof source.coverArtUrl === 'string' ? source.coverArtUrl : undefined,
    tags: Array.isArray(source.tags) ? source.tags.filter((tag): tag is string => typeof tag === 'string') : [],
    isFavorite: Boolean(source.isFavorite),
    tracks,
    notes,
    keyMarkers,
    keyChanges: keyMarkers.map(({ id, time, key }) => ({ id, time: time ?? 0, key: key ?? '' })),
  };
}

export function getBundledGameImage(gameId?: string, shortName?: string): string {
  const normalized = `${gameId || ''} ${shortName || ''}`.toLowerCase().replace(/[^a-z0-9]/g, '');
  if (normalized.includes('genshin')) return 'Genshin_Impact.png';
  if (normalized.includes('sky')) return 'Sky.png';
  if (normalized.includes('wuwa') || normalized.includes('wuthering')) return 'Wuthering_Waves.png';
  if (normalized.includes('roblox')) return 'Roblox.png';
  if (normalized.includes('heartopia')) return 'Heartopia.png';
  if (normalized.includes('corekeeper') || normalized.includes('core')) return 'Core_Keeper.png';
  if (normalized.includes('hpma') || normalized.includes('potter')) return 'HPMA.png';
  if (normalized.includes('nte') || normalized.includes('neverness')) return 'NTE.png';
  if (normalized.includes('wwm') || normalized.includes('winds')) return 'WWM.png';
  if (normalized.includes('bpsr') || normalized.includes('blueprotocol') || normalized.includes('protocol')) return 'BPSR.png';
  if (normalized.includes('petitplanet') || normalized.includes('petit')) return 'Petit_Planet.png';
  return 'Genshin_Impact.png';
}

export function loadedBundleToGameInfo(
  bundle: RawLoadedBundle,
  allLayouts: Record<string, RawKeyboardLayout>,
  convertFileSrc?: (filePath: string) => string,
): GameInfo {
  const layoutSet = new Map<string, KeyboardLayoutConfig>();
  const normalizedLayouts = Object.fromEntries(Object.entries(allLayouts).map(([id, layout]) => [id, normalizeKeyboardLayout(layout)]));
  const layouts = Object.values(normalizedLayouts);

  for (const instrument of bundle.instruments || []) {
    for (const layoutId of [...instrument.keyboardLayouts ?? [], ...instrument.chordLayouts ?? [], ...instrument.fretLayouts ?? []]) {
      const layout = normalizedLayouts[layoutId.toLowerCase()] || layouts.find((candidate) =>
        candidate.id.toLowerCase() === layoutId.toLowerCase() ||
        candidate.name.toLowerCase() === layoutId.toLowerCase(),
      );
      if (layout) layoutSet.set(layout.id, layout);
    }
  }

  const instruments: InstrumentConfig[] = (bundle.instruments || []).map((instrument) => ({
    id: instrument.id,
    name: instrument.name,
    category: instrument.category || instrument.subfolder || 'General',
    type: instrument.type || 'diatonic21',
    layoutStyle: instrument.layoutStyle,
    keys: instrument.keys,
    pages: instrument.pages,
    defaultPage: instrument.defaultPage,
    notes: instrumentNotes(instrument),
    keyboardLayouts: instrument.keyboardLayouts || [],
    chordLayouts: instrument.chordLayouts || [],
    fretLayouts: instrument.fretLayouts || [],
    guitar: instrument.guitar,
    chords: instrument.chords || [],
    pluckStrings: instrument.pluckStrings,
    pagedChords: instrument.pagedChords,
    pagedFrets: instrument.pagedFrets,
    chordMode: instrument.chordMode ?? 'pads',
    supportsPedals: instrument.supportsPedals ?? false,
    supportsChords: instrument.supportsChords ?? Boolean(instrument.chords?.length),
    supportsSustain: instrument.supportsPedals ?? false,
    subfolder: instrument.subfolder,
    filePath: instrument.filePath,
    octaves: 3,
    keyCount: instrumentNotes(instrument).length,
    minMidiNote: instrumentNotes(instrument).length ? Math.min(...instrumentNotes(instrument)) : 48,
    maxMidiNote: instrumentNotes(instrument).length ? Math.max(...instrumentNotes(instrument)) : 83,
    noteMap: instrumentNotes(instrument).map(String),
  }));

  return {
    id: bundle.config.id,
    displayName: bundle.config.displayName,
    shortName: bundle.config.shortName || bundle.config.displayName,
    name: bundle.config.displayName,
    iconUrl: bundle.iconPath && convertFileSrc ? convertFileSrc(bundle.iconPath) : undefined,
    imageFileName: getBundledGameImage(bundle.config.id, bundle.config.shortName),
    processNames: bundle.config.processNames || [],
    windowNames: bundle.config.windowNames || [],
    defaultInstrument: bundle.config.defaultInstrument,
    defaultLayout: bundle.config.defaultLayout,
    instruments,
    layouts: [...layoutSet.values()],
    folderPath: bundle.folderPath,
    filePath: bundle.configPath,
    isSelected: false,
    isRunning: false,
  };
}
