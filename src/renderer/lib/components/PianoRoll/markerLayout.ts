import type { KeyChangeMarker } from '$shared/types/midi';

export function markerTime(marker: KeyChangeMarker) {
  return marker.time ?? marker.timeMs / 1000;
}

/** Rebuild when marker data changes, independently of playback and pointer movement.
 * Keep the song's order for hit testing, but paint the selected badge last. */
export function layoutMarkers(markers: readonly KeyChangeMarker[] = [], selectedId?: string | null) {
  const lines = markers.map(marker => ({
    marker,
    time: markerTime(marker),
    selected: marker.id === selectedId,
    note: marker.noteDisplay || marker.key || 'C',
    label: `${marker.noteDisplay || marker.key} (${marker.offsetDisplay})`,
  }));
  const index = lines.findIndex(item => item.selected);
  if (index < 0 || index === lines.length - 1) return { lines, badges: lines };
  const badges = lines.slice();
  badges.push(...badges.splice(index, 1));
  return { lines, badges };
}

export type MarkerLayout = ReturnType<typeof layoutMarkers>;

export function markerAt(
  { lines }: MarkerLayout,
  surface: 'roll' | 'timeline',
  x: number,
  y: number,
  project: (marker: KeyChangeMarker, time: number) => number,
) {
  const isBadge = y <= (surface === 'roll' ? 20 : 14);
  const radius = isBadge ? (surface === 'roll' ? 28 : 14) : 8;
  for (const { marker, time } of lines) {
    if (Math.abs(x - project(marker, time)) <= radius) return { marker, isBadge };
  }
  return null;
}
