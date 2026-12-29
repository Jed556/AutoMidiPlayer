import type { RollNote } from '$shared/types/midi';

export interface Reveal {
  at: number;
  firstMs: number;
  lastMs: number;
}

const STAGGER = 0.7;
const incoming = new WeakMap<RollNote, Reveal>();

/** Notes and waveform bars at the same source time use the same cubic curve. */
export function revealGrowth(reveal: Reveal, sourceMs: number, now: number, durationMs: number) {
  if (durationMs <= 0) return 1;
  const span = Math.max(1, reveal.lastMs - reveal.firstMs);
  const offset = Math.max(0, Math.min(1, (sourceMs - reveal.firstMs) / span));
  const progress = (now - reveal.at) / durationMs - offset * STAGGER;
  if (progress >= 1) return 1;
  return 1 - (1 - Math.max(0, progress)) ** 3;
}

export function revealEnd(reveal: Reveal, durationMs: number) {
  return reveal.at + durationMs * (1 + STAGGER);
}

/** Stagger attacks in source order, even if several instruments arrive at once. */
export function markIncoming(notes: RollNote[], now: number) {
  if (!notes.length) return;
  let first = Infinity;
  let last = -Infinity;
  for (const note of notes) {
    first = Math.min(first, note.startMs);
    last = Math.max(last, note.startMs);
  }
  const reveal = { at: now, firstMs: first, lastMs: last };
  for (const note of notes) incoming.set(note, reveal);
  return reveal;
}

export function noteGrowth(note: RollNote, now: number, durationMs: number) {
  const start = incoming.get(note);
  if (!start) return 1;
  const growth = revealGrowth(start, note.startMs, now, durationMs);
  if (growth === 1) incoming.delete(note);
  return growth;
}
