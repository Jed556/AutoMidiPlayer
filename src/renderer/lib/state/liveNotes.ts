import type { NoteUpdates, Transcription } from '$shared/types/converter';

export type NoteChange = {
  // A view restored from a snapshot never replays missed animations.
  animate: boolean;
  // Only old tiles intersecting a newly delivered note need replacement.
  affected: [number, number][];
};

/** One cursor per displayed version. The worker returns each track's notes in
 * callback order. Only the render index sorts them into source-time order. */
export class LiveNotes {
  readonly draftId: string;
  readonly versionId: string;
  private readonly durationUs: number;
  private readonly tracks: Transcription['tracks'] = [];
  revision = 0;
  throughUs = 0;
  notes = 0;

  constructor(draftId: string, versionId: string, durationUs: number) {
    this.draftId = draftId;
    this.versionId = versionId;
    this.durationUs = durationUs;
  }

  get result(): Transcription {
    return { durationUs: this.durationUs, tracks: this.tracks.slice() };
  }

  /** Completion may win the race with the final progress poll. The saved
   * score replaces the live arrays, only its unseen tail needs repainting. */
  finish(result: Transcription, animate: boolean): NoteChange | null {
    if (result.tracks.length < this.tracks.length) return null;
    const affected: [number, number][] = [];
    for (const [index, track] of result.tracks.entries()) {
      const prior = this.tracks[index];
      if (prior && (track.program !== prior.program || track.notes.length < prior.notes.length)) return null;
      for (let i = prior?.notes.length ?? 0; i < track.notes.length; i++) {
        const note = track.notes[i];
        if (note.startUs < this.throughUs) affected.push([note.startUs, note.endUs]);
      }
    }
    return { animate, affected };
  }

  accept(update: NoteUpdates, animate: boolean): NoteChange | null {
    if (update.draftId !== this.draftId || update.versionId !== this.versionId ||
        update.after !== this.revision || update.revision <= this.revision ||
        update.throughUs < this.throughUs || update.throughUs > this.durationUs) return null;
    let count = this.tracks.length;
    let notes = this.notes;
    let last = -1;
    for (const part of update.tracks) {
      if (!Number.isInteger(part.index) || part.index <= last || part.index > count) return null;
      if (part.index === count) count++;
      else if (this.tracks[part.index].program !== part.program) return null;
      last = part.index;
      notes += part.notes.length;
    }
    if (notes !== update.notes) return null;
    const affected: [number, number][] = [];
    for (const { index, name, notes, program } of update.tracks) {
      const track = this.tracks[index] ??= { name, program, notes: [] };
      for (const note of notes) {
        track.notes.push(note);
        if (note.startUs < this.throughUs) affected.push([note.startUs, note.endUs]);
      }
    }
    this.revision = update.revision;
    this.throughUs = update.throughUs;
    this.notes = update.notes;
    return { animate, affected };
  }
}
