import type { MidiTrack } from '../../../shared/types/midi';

export const studioTrackLayout = { height: 47, gap: 6, padding: 10 } as const;

export function trackRows(tracks: readonly MidiTrack[]) {
  return tracks.map(track => ({
    track,
    number: track.index + 1,
    empty: !(track.noteCount || track.notes?.length),
  }));
}

export type TrackRow = ReturnType<typeof trackRows>[number];

// Store the end of every row, including its gap. Consecutive empty tracks
// reveal as one block so even a long run never mounts hundreds of tiny rows.
export function trackOffsets(rows: readonly TrackRow[], step: number, panelHeight: number,
  expansion: readonly number[], reveal: number) {
  const offsets = [0];
  let runStart = 0;
  for (let i = 0; i < rows.length; i++) {
    const height = step + panelHeight * (expansion[i] ?? 0);
    offsets.push(offsets[i] + height);
    if (rows[i].empty && reveal < 1) {
      if (rows[i + 1]?.empty) continue;
      const edge = runStart + (offsets[i + 1] - runStart) * reveal;
      for (let end = i + 1; offsets[end] > edge; end--) offsets[end] = edge;
    }
    runStart = offsets[i + 1];
  }
  return offsets;
}

// A zero-height row is hidden. Binary search jumps over these rows as well
// as the ones above the viewport.
function trackAt(offsets: readonly number[], y: number) {
  let low = 0;
  let high = offsets.length - 1;
  while (low < high) {
    const mid = (low + high) >>> 1;
    if (offsets[mid + 1] <= y) low = mid + 1;
    else high = mid;
  }
  return low;
}

// Keep the fractional inset when the browser rounds a programmatic scroll.
// Using that rounded position as the next frame's anchor accumulates drift.
export function trackAnchor(offsets: readonly number[], top: number) {
  const index = top > 0 ? trackAt(offsets, top) : 0;
  return { index, inset: top - offsets[index] };
}

export function trackScrollTop(offsets: readonly number[], anchor: ReturnType<typeof trackAnchor>) {
  const { index, inset } = anchor;
  if (index + 1 >= offsets.length) return 0;
  return Math.min(offsets[index + 1], offsets[index] + inset);
}

export function trackWindow(offsets: readonly number[], scrollTop: number, viewport: number, overscan: number) {
  const top = Math.max(0, Math.min(scrollTop, offsets[offsets.length - 1] - viewport));
  const bottom = top + viewport + overscan;
  const indices: number[] = [];
  let i = trackAt(offsets, Math.max(0, top - overscan));
  while (i + 1 < offsets.length && offsets[i] < bottom) {
    indices.push(i);
    i++;
    if (offsets[i] === offsets[i + 1]) i = trackAt(offsets, offsets[i]);
  }
  return indices;
}
