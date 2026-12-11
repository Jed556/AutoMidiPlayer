interface DiscoveryCell {
  index: number;
  row: number;
  column: number;
  // Which row boundary owns the inert copy while a card wraps.
  edge: number | null;
}

type RowWindow = { first: number; end: number };

export interface DiscoveryLayout { span: number; origin: number }

export function discoveryAnchorShift(index: number, layout: DiscoveryLayout, columns: number) {
  return Math.floor((index + 0.5) / columns) - Math.floor((index + 0.5 - layout.origin) / layout.span);
}

// A row starts at origin + row * span. Compensating the origin for a scroll
// adjustment preserves every card's screen position, even mid-transition.
export function rebaseDiscoveryLayout({ span, origin }: DiscoveryLayout, shift: number): DiscoveryLayout {
  return { span, origin: origin - shift * span };
}

export interface DiscoverySidebarReflow {
  hostWidth: number;
  startWidth: number;
  endWidth: number;
  start: DiscoveryLayout;
  endColumns: number;
}

export function discoverySidebarLayout(motion: DiscoverySidebarReflow, width: number, gap: number) {
  const { startWidth, endWidth, start, endColumns } = motion;
  const remaining = Math.max(0, Math.min(1, (width - endWidth) / (startWidth - endWidth)));
  const startPitch = (startWidth + gap) / start.span;
  const endPitch = (endWidth + gap) / endColumns;
  const pitch = endPitch + (startPitch - endPitch) * remaining;
  const span = (endWidth + (startWidth - endWidth) * remaining + gap) / pitch;
  const origin = start.origin * startPitch * remaining / pitch;
  // For small width changes, one transform on the whole grid avoids laying
  // out every title and control each frame. Larger changes use the actual width.
  const screenPitch = (width + gap) / span;
  const cardPitch = Math.abs(startPitch - endPitch) <= gap && Math.abs(startPitch - screenPitch) <= gap
    ? startPitch : screenPitch;
  return { span, origin, cardPitch };
}

// Keep some prepared rows behind the wheel for an immediate reversal.
export function discoveryScrollBuffer(rowsPerSide: number, step: number) {
  if (!step) return { before: 0, after: 0 };
  const behind = Math.ceil(rowsPerSide / 2);
  // Small wheel movements can reuse the same rows in both directions.
  // For a fling, prepare up to two more steps within the existing card budget.
  const ahead = Math.max(behind, Math.min(2 * rowsPerSide - behind, 2 * Math.abs(step)));
  return step > 0 ? { before: behind, after: ahead } : { before: ahead, after: behind };
}

// Keep overlapping songs on their existing DOM nodes and reuse departing
// cards for incoming songs, including after a large scrollbar jump.
export function createDiscoveryCellPool() {
  let previous = new Map<string | number, number>();
  let nextSlot = 0;
  return (cells: DiscoveryCell[], songKey: (index: number) => string | undefined, focusedSong?: string) => {
    const assigned = cells.map(cell => {
      const key = cell.edge === null ? songKey(cell.index) ?? cell.index : `edge-${cell.edge}`;
      // A newly loaded song inherits the skeleton at its position.
      const from = cell.edge === null && !previous.has(key) ? cell.index : key;
      const slot = previous.get(from) ?? -1;
      previous.delete(from);
      return { ...cell, key, slot };
    });
    // A control that still has keyboard focus must never be rebound to a different song.
    if (focusedSong !== undefined) previous.delete(focusedSong);
    const spare = previous.values();
    previous = new Map();
    for (const cell of assigned) {
      if (cell.slot < 0) cell.slot = spare.next().value ?? nextSlot++;
      previous.set(cell.key, cell.slot);
    }
    return assigned;
  };
}

// Keep recently visited rows for reversals. A scrollbar jump starts a new
// window immediately instead of rendering the gap between the two positions.
export function retainDiscoveryRows(current: RowWindow, first: number, end: number, rows: number, capacity: number): RowWindow {
  if (current.end <= first || current.first >= end || capacity <= end - first) return { first, end };
  // Evict a trailing row in the same update that needs its cards. The top and
  // bottom of the viewport can cross row boundaries on different scroll events.
  const start = Math.max(end - capacity, Math.min(first, current.first));
  return {
    first: start,
    end: Math.min(rows, start + capacity, Math.max(end, current.end)),
  };
}

// Both edges of a wrapping card are visible during a resize. Keep the live card
// in the row containing its center and draw an inert fragment in the other row.
export function discoveryCells(firstRow: number, endRow: number, span: number, total: number, origin = 0) {
  const cells: DiscoveryCell[] = [];
  for (let row = firstRow; row < endRow; row++) {
    const start = origin + row * span;
    const end = Math.min(total, Math.ceil(origin + (row + 1) * span));
    for (let index = Math.max(0, Math.floor(start)); index < end; index++) {
      const column = index - start;
      const liveRow = Math.floor((index + 0.5 - origin) / span);
      cells.push({
        index,
        row,
        column,
        edge: liveRow === row ? null : Math.max(liveRow, row),
      });
    }
  }
  return cells;
}
