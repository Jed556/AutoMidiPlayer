import type { UiPreferences } from '$shared/types/settings';

type ColumnWidths = Required<NonNullable<UiPreferences['songColumnWidths']>>;
type DataColumn = keyof ColumnWidths;
type Column = 'title' | DataColumn;

export const songColumns = [
  { id: 'title', label: 'songs.colTitle', showAt: 0 },
  { id: 'album', label: 'songs.colAlbum', showAt: 440 },
  { id: 'key', label: 'songs.colKey', showAt: 780 },
  { id: 'bpm', label: 'songs.colBpm', showAt: 880 },
  { id: 'transpose', label: 'songs.colTranspose', showAt: 980 },
  { id: 'date', label: 'songs.colDateAdded', showAt: 560 },
] as const;

export function songColumnLayout(width: number) {
  const visible = new Set<DataColumn>();
  const next = new Map<Column, DataColumn>();
  let previous: Column = 'title';
  for (const { id, showAt } of songColumns) {
    if (id === 'title' || width < showAt) continue;
    visible.add(id);
    next.set(previous, id);
    previous = id;
  }
  return { visible, next };
}

export function songColumnWidths(saved: Partial<ColumnWidths> = {}): ColumnWidths {
  return {
    album: Math.max(saved.album ?? 130, 60),
    key: Math.max(saved.key ?? 65, 65),
    bpm: Math.max(saved.bpm ?? 60, 60),
    transpose: Math.max(saved.transpose ?? 80, 75),
    date: Math.max(saved.date ?? 105, 100),
  };
}

export interface ColumnDrag {
  left: Column;
  right: DataColumn;
  startX: number;
  widths: ColumnWidths;
}

// The title flexes to fill the available space. Other dividers redistribute
// the two starting widths, even when hidden columns lie between them.
export function resizeSongColumns({ left, right, startX, widths }: ColumnDrag, x: number): ColumnWidths {
  const delta = x - startX;
  if (left === 'title') {
    return { ...widths, album: Math.max(60, Math.min(300, widths.album - delta)) };
  }
  const total = widths[left] + widths[right];
  const minLeft = left === 'album' ? 60 : 35;
  const minRight = right === 'date' ? 65 : 35;
  const width = Math.max(minLeft, Math.min(total - minRight, widths[left] + delta));
  return { ...widths, [left]: width, [right]: total - width };
}
