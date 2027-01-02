import type { RollNote } from '$shared/types/midi';
import type { NoteChange } from '../../state/liveNotes';
import { markIncoming, type Reveal } from '../../utils/noteGrowth.ts';
import type { ConversionVersion, Transcription } from '$shared/types/converter';
import type { t } from '../../i18n';
import { getTrackColor } from '../../utils/musicConstants.ts';
import { getNoteTextColor } from '../../utils/noteAppearance.ts';
import { createNoteIndex, type RollTrack } from '../../utils/noteIndex.ts';

export const COMPACT_FOOTER_WIDTH = 555;

export function modelSize(bytes: number) {
  return bytes < 1e9 ? `${Math.round(bytes / 1e6)} MB` : `${(bytes / 1e9).toFixed(2)} GB`;
}

export function timeLabel(us: number, tenths = false) {
  const seconds = Math.floor(us / 1e6);
  const time = `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
  return tenths ? time + '.' + Math.floor(us / 100_000) % 10 : time;
}

export function instrumentName(id: string) {
  return id.replaceAll('_', ' ').replace(/\b\w/g, c => c.toUpperCase());
}

export function versionName(version: Pick<ConversionVersion, 'customName' | 'number'>, translate: typeof t) {
  return version.customName || translate('converter.version', { number: version.number });
}

export function versionLabel(version: ConversionVersion, translate: typeof t) {
  return versionName(version, translate) + ' · ' + (version.model ? version.name : translate('converter.combined'));
}

export function versionDetails(version: ConversionVersion, activeLabel: string | undefined, translate: typeof t) {
  const status = version.status === 'complete' ? translate('converter.notes', { count: version.notes })
    : activeLabel ?? translate(version.status === 'interrupted' ? 'converter.pending' : 'converter.' + version.status);
  const count = version.instruments.length;
  const target = count === 0 ? translate('converter.auto')
    : translate(count === 1 ? 'converter.instrumentCountOne' : 'converter.instrumentCount', { count });
  return [status, version.model ? target : '', version.device].filter(Boolean).join(' · ');
}

/** A live version keeps its instrument slots and callback order through the
 * final result. Keep the time-sorted index independent of that insertion order. */
export class ConverterRoll {
  private version?: string;
  private tracks: RollTrack[] = [];
  private display?: { source: RollTrack[]; layers: RollTrack[] };
  reveal?: Reveal;

  // The store can still hold the last animated batch when the view remounts.
  private readonly restoredChange?: NoteChange | null;
  constructor(restoredChange?: NoteChange | null) {
    this.restoredChange = restoredChange;
  }

  /** Keep the note indexes and mixer slots intact. Only a change in audibility
   * needs to invalidate the roll and timeline during a fader drag. */
  withMix(source: RollTrack[], levels: readonly number[]) {
    const previous = this.display;
    if (previous?.source === source && previous.layers.every(track => track.muted === (levels[track.index] === 0))) {
      return previous.layers;
    }
    const layers = source.map((track, i) => {
      if (levels[track.index] !== 0) return track;
      if (previous?.source[i] === track && previous.layers[i].muted) return previous.layers[i];
      return { ...track, muted: true };
    });
    this.display = { source, layers };
    return layers;
  }

  render(result: Transcription | null, accent: string | undefined, version: string | undefined, change: NoteChange | null, firstIndex = 0) {
    const previous = this.version === version && change ? this.tracks : [];
    this.version = version;
    this.reveal = undefined;
    if (!result) return this.tracks = [];
    const incoming: RollNote[] = [];
    const tracks = result.tracks.map((track, slot) => {
      const index = firstIndex + slot;
      const color = getTrackColor(index, firstIndex + result.tracks.length, accent);
      const prior = previous[slot];
      const offset = prior?.notes.length ?? 0;
      if (prior && offset === track.notes.length && prior.color === color) return prior;
      const appended = track.notes.slice(offset).map((note, i) => ({
        id: `${index}:${offset + i}`, trackIndex: index, trackId: index + 1,
        noteNumber: note.pitch, pitch: note.pitch, velocity: note.velocity ?? 100,
        startMs: note.startUs / 1000, lengthMs: (note.endUs - note.startUs) / 1000,
      }));
      if (change?.animate && change !== this.restoredChange) for (const note of appended) incoming.push(note);
      prior?.append(appended);
      return {
        ...(prior ?? createNoteIndex(appended)), revision: { count: track.notes.length, added: appended },
        index, color, labelColor: getNoteTextColor(color), muted: false,
      };
    });
    if (incoming.length) this.reveal = markIncoming(incoming, performance.now());
    if (previous.length === tracks.length && tracks.every((track, i) => track === previous[i])) {
      return this.tracks = previous;
    }
    return this.tracks = tracks;
  }
}
