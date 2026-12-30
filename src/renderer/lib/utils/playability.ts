import type { InstrumentConfig } from '$shared/types/games';
import type { RollNote, TransposeMode } from '$shared/types/midi';

type Range = Pick<InstrumentConfig, 'minMidiNote' | 'maxMidiNote' | 'keyCount'>;
type Playable = (note: RollNote) => boolean;
const whiteKeys = [0, 2, 4, 5, 7, 9, 11];

/** The card and song totals use the same pitch rules. The player rebuilds this
 * predicate only when the instrument, transpose mode or offset changes. */
export function createPlayableNoteTest(instrument: Range | undefined | null, mode: TransposeMode, offset: number): Playable {
  if (mode === 'Smart') return () => true;
  const min = instrument?.minMidiNote ?? 48;
  const max = instrument?.maxMidiNote ?? 83;
  const available = new Set<number>();
  if (instrument?.keyCount === 21) {
    for (let octave = 0; octave < 3; octave++) {
      for (const interval of whiteKeys) {
        const pitch = min + octave * 12 + interval;
        if (pitch <= max) available.add(pitch);
      }
    }
  } else {
    for (let pitch = min; pitch <= max; pitch++) available.add(pitch);
  }
  return note => {
    let pitch = (note.pitch ?? note.noteNumber ?? 60) + offset;
    if (mode === 'Up' || mode === 'Down') {
      if (pitch < min) pitch += Math.ceil((min - pitch) / 12) * 12;
      if (pitch > max) pitch -= Math.ceil((pitch - max) / 12) * 12;
    }
    return available.has(pitch);
  };
}

interface Counts {
  total: number;
  playable: number;
}

/** Keep per-track totals independent of mute state. A mute change only needs
 * to combine the remaining track counts, even for songs with millions of notes. */
export function countSongNotes(notes: readonly RollNote[], canPlay: Playable) {
  const counts = new Map<number, Counts>();
  for (const note of notes) {
    const index = note.trackIndex ?? (note.trackId ? note.trackId - 1 : 0);
    let track = counts.get(index);
    if (!track) {
      track = { total: 0, playable: 0 };
      counts.set(index, track);
    }
    track.total++;
    if (canPlay(note)) track.playable++;
  }
  return counts;
}

export function trackPercentage(notes: readonly RollNote[], canPlay: Playable) {
  if (!notes.length) return 100;
  let playable = 0;
  for (const note of notes) if (canPlay(note)) playable++;
  return Math.round(playable / notes.length * 100);
}
