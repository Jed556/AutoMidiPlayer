export type LibrarySortMode = 'custom' | 'title' | 'artist' | 'duration' | 'dateAdded';
export type LibrarySortDirection = 'asc' | 'desc';

interface SortableSong {
  id: string;
  sortOrder?: number | null;
  title?: string;
  artist?: string;
  dateAdded?: string;
  durationSeconds?: number;
  durationMs?: number;
}

/** Unknown/new songs append in their source order without changing saved ranks. */
export function sortLibrarySongs<T extends SortableSong>(
  songs: readonly T[], mode: LibrarySortMode, direction: LibrarySortDirection, isAllSongs: boolean,
): T[] {
  // Playlists already arrive in PlaylistSongs.SortOrder, independent of All Songs.
  if (mode === 'custom' && !isAllSongs) return [...songs];
  const sign = direction === 'desc' ? -1 : 1;
  const date = (value?: string) => {
    const parsed = value ? Date.parse(value) : 0;
    return Number.isFinite(parsed) ? parsed : 0;
  };
  return [...songs].sort((a, b) => {
    if (mode === 'custom') return (a.sortOrder ?? Infinity) - (b.sortOrder ?? Infinity) || 0;
    if (mode === 'title' || mode === 'artist') return (a[mode] ?? '').localeCompare(b[mode] ?? '') * sign;
    if (mode === 'duration') return ((a.durationSeconds ?? (a.durationMs ?? 0) / 1000)
      - (b.durationSeconds ?? (b.durationMs ?? 0) / 1000)) * sign;
    return (date(a.dateAdded) - date(b.dateAdded)) * sign;
  });
}
