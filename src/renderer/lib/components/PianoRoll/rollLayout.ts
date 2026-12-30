import type { RollTrack } from '../../utils/noteIndex';

export const KEY_WIDTH = 58;

export function visiblePitchRange(
  tracks: readonly Pick<RollTrack, 'muted' | 'notes'>[],
  minPitch: number,
  maxPitch: number,
) {
  let lowest = Infinity;
  let highest = -Infinity;
  for (const track of tracks) {
    if (track.muted) continue;
    for (const note of track.notes) {
      const pitch = note.pitch ?? note.noteNumber;
      if (pitch < minPitch || pitch > maxPitch) continue;
      lowest = Math.min(lowest, pitch);
      highest = Math.max(highest, pitch);
    }
  }
  return Number.isFinite(lowest) ? { lowest, highest } : null;
}

/** Only incoming notes should move a manually positioned transcription view. */
export function addedNotesOutsideView(
  previous: readonly Pick<RollTrack, 'notes' | 'revision'>[],
  current: readonly Pick<RollTrack, 'notes' | 'revision' | 'muted'>[],
  zoomY: number, scrollY: number, height: number, minPitch = 21, maxPitch = 108,
) {
  for (const [index, track] of current.entries()) {
    const prior = previous[index];
    if (track.muted || track === prior) continue;
    // The sorted index is mutated in place and late notes can land anywhere.
    // Use the published count, falling back to the full track after skipped batches.
    const count = prior?.revision?.count ?? prior?.notes.length ?? 0;
    const delta = track.notes.length - count;
    if (delta <= 0) continue;
    const notes = track.revision?.added.length === delta ? track.revision.added : track.notes;
    for (const note of notes) {
      const pitch = note.pitch ?? note.noteNumber;
      if (pitch < minPitch || pitch > maxPitch) continue;
      const top = (maxPitch - pitch) * zoomY - scrollY;
      if (top < -0.01 || top + zoomY > height + 0.01) return true;
    }
  }
  return false;
}

/** Fit to height parameters: target zoom and vertical center in pitch units from top. */
export function calculateFitKeyHeight(
  containerH: number,
  notesRange: { lowest: number; highest: number } | null,
  minPitch = 21,
  maxPitch = 108,
) {
  let lowest = notesRange?.lowest ?? 48;
  let highest = notesRange?.highest ?? 83;
  if (!Number.isFinite(lowest) || !Number.isFinite(highest)) {
    lowest = 48;
    highest = 83;
  }
  const paddedLow = Math.max(minPitch, lowest - 3);
  const paddedHigh = Math.min(maxPitch, highest + 3);
  const targetZoom = Math.max(2, Math.min(40, containerH / (paddedHigh - paddedLow + 1)));
  const targetCenterFromTop = maxPitch - (lowest + highest) / 2 + 0.5;
  return { targetZoom, targetCenterFromTop };
}

/** Calculate clamped scrollY for a given center in pitch units from the top. */
export function calculateScrollYFromCenter(
  centerFromTop: number,
  zoomY: number,
  containerH: number,
  totalPitches = 88,
): number {
  const maxScrollY = Math.max(0, totalPitches * zoomY - containerH);
  return Math.max(0, Math.min(maxScrollY, centerFromTop * zoomY - containerH / 2));
}

/** Smoothly interpolate both zoom level and viewport center position. */
export function interpolateZoomAndCenterScroll(
  zoomFrom: number,
  zoomTo: number,
  centerFrom: number,
  centerTo: number,
  easedProgress: number,
  containerH: number,
  totalPitches = 88,
): { zoomY: number; scrollY: number } {
  const currentZoom = zoomFrom + (zoomTo - zoomFrom) * easedProgress;
  const currentCenter = centerFrom + (centerTo - centerFrom) * easedProgress;
  const currentScrollY = calculateScrollYFromCenter(currentCenter, currentZoom, containerH, totalPitches);
  return { zoomY: currentZoom, scrollY: currentScrollY };
}
