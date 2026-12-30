import type { RollNote } from '$shared/types/midi';

export const noteStart = (note: RollNote) => note.startTime ?? note.startMs / 1000;
export const noteDuration = (note: RollNote) => note.duration ?? note.lengthMs / 1000;

/** Built once per note collection, not once per frame or pointer event. */
export function createNoteIndex(notes: readonly RollNote[]) {
  const byTime = (a: RollNote, b: RollNote) => noteStart(a) - noteStart(b);
  const sorted = [...notes].sort(byTime);
  const starts = sorted.map(noteStart);
  const ends = sorted.map((note, index) => starts[index] + noteDuration(note));
  const blockSize = 128;
  const blockEnds: number[] = [];
  function rebuildBlocks(first: number) {
    blockEnds.length = Math.floor(first / blockSize);
    for (let i = blockEnds.length * blockSize; i < sorted.length; i++) {
      const block = Math.floor(i / blockSize);
      blockEnds[block] = Math.max(blockEnds[block] ?? -Infinity, ends[i]);
    }
  }
  rebuildBlocks(0);
  function firstStartAfter(time: number) {
    let lo = 0;
    let hi = starts.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (starts[mid] <= time) lo = mid + 1;
      else hi = mid;
    }
    return lo;
  }
  return {
    notes: sorted,
    append(incoming: readonly RollNote[]) {
      if (!incoming.length) return;
      // A callback can include late notes. Only merge the overlapping suffix,
      // preserving stable order for simultaneous attacks across batches.
      const added = [...incoming].sort(byTime);
      const first = firstStartAfter(noteStart(added[0]));
      const tail = sorted.splice(first);
      let cursor = 0;
      for (const note of added) {
        while (cursor < tail.length && byTime(tail[cursor], note) <= 0) sorted.push(tail[cursor++]);
        sorted.push(note);
      }
      while (cursor < tail.length) sorted.push(tail[cursor++]);
      for (let i = first; i < sorted.length; i++) {
        starts[i] = noteStart(sorted[i]);
        ends[i] = starts[i] + noteDuration(sorted[i]);
      }
      rebuildBlocks(first);
    },
    lastStartedAt(time: number): RollNote | undefined {
      return sorted[firstStartAfter(time) - 1];
    },
    *between(start: number, end: number): Generator<RollNote> {
      const lo = firstStartAfter(end);
      // Skip expired blocks independently: one sustained note must not force a
      // scan of every intervening note in a dense song.
      for (let block = 0; block * blockSize < lo; block++) {
        if (blockEnds[block] < start) continue;
        const limit = Math.min(lo, (block + 1) * blockSize);
        for (let i = block * blockSize; i < limit; i++) {
          if (ends[i] >= start) yield sorted[i];
        }
      }
    },
  };
}

export interface NoteLayer {
  notes: readonly RollNote[];
  color: string;
  muted?: boolean;
  // The index mutates in place. Record the count at publication so a frame
  // skipped between callbacks forces a repaint rather than losing a batch.
  revision?: { count: number; added: readonly RollNote[] };
}

/** An indexed layer shared by song playback, live previews and the timeline. */
export type RollTrack = ReturnType<typeof createNoteIndex> & NoteLayer & {
  index: number;
  labelColor: string;
};

/** Return only the notes needed to extend a cached bitmap, or null if its
 * colors, layer ordering or source changed and it must be repainted. */
export function appendedNotes(previous: NoteLayer[] | undefined, current: NoteLayer[]) {
  if (!previous || previous.length > current.length) return null;
  const additions: (readonly RollNote[])[] = [];
  for (const [i, next] of current.entries()) {
    const prior = previous[i];
    if (!prior) additions.push(next.notes);
    else if (prior === next) additions.push([]);
    else if (prior.notes === next.notes && next.color === prior.color && next.muted === prior.muted &&
        next.revision && prior.revision?.count === next.revision.count - next.revision.added.length) {
      additions.push(next.revision.added);
    } else return null;
  }
  return additions;
}
