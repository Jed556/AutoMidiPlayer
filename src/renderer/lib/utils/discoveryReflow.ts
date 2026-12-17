type RowWindow = { first: number; end: number };

export interface DiscoveryLayout { span: number; origin: number }

export function discoveryRow(index: number, span: number, origin: number) {
  return Math.floor((index + 0.5 - origin) / span);
}

export function discoveryAnchorShift(index: number, layout: DiscoveryLayout, columns: number) {
  return discoveryRow(index, columns, 0) - discoveryRow(index, layout.span, layout.origin);
}

// A row starts at origin + row * span. Compensating the origin for a scroll
// adjustment preserves every card's screen position, even mid-transition.
export function rebaseDiscoveryLayout({ span, origin }: DiscoveryLayout, shift: number): DiscoveryLayout {
  return { span, origin: origin - shift * span };
}

export interface DiscoveryReflow {
  startWidth: number;
  endWidth: number;
  start: DiscoveryLayout;
  endColumns: number;
}

export function discoveryLayoutAt(motion: DiscoveryReflow, progress: number, gap: number) {
  const { startWidth, endWidth, start, endColumns } = motion;
  const remaining = 1 - progress;
  const startPitch = (startWidth + gap) / start.span;
  const endPitch = (endWidth + gap) / endColumns;
  const pitch = endPitch + (startPitch - endPitch) * remaining;
  const span = (endWidth + (startWidth - endWidth) * remaining + gap) / pitch;
  const origin = start.origin * startPitch * remaining / pitch;
  return { span, origin };
}

type CardFrame = { offset: number; translate: string };
type RowChange = { row: number; offset: number };

// The live card follows its center. At a row boundary a pair of keyframes
// with the same offset swaps it with the fragment on the opposite edge.
export function discoverySlide(
  motion: DiscoveryReflow, firstRow: number, endRow: number, total: number,
  gap: number, rowHeight: number,
) {
  const { start, startWidth, endWidth, endColumns } = motion;
  const from = (startWidth + gap) / start.span;
  const to = (endWidth + gap) / endColumns;
  // Paint at the larger width. The outer clip tracks the right edge and
  // the inner face tracks the left edge. Neither stretches the contents.
  const pitch = Math.max(from, to);
  const face = [from, to].map(value => {
    const inset = 1 - value / pitch;
    return { translate: `calc(${inset * 100}% + ${inset * gap}px)` };
  });
  const outline = [from, to].map(value => ({ scale: `${(value - gap) / (pitch - gap)} 1` }));
  // The gutter is wider than the gap. Carry the last part of each card
  // through the fade and park it beyond the clip, including its shadow.
  const fadeRun = 4 * gap;
  const extend = (distance: number) => distance <= 0 ? -gap - distance : Math.min(0, (distance - fadeRun) / 4);
  const firstSong = Math.min(start.origin + firstRow * start.span, firstRow * endColumns);
  const first = Math.min(total, Math.max(0, Math.floor(firstSong)));
  const last = Math.ceil(Math.max(start.origin + endRow * start.span, endRow * endColumns));
  const end = endRow <= firstRow ? first : Math.max(first, Math.min(total, last));
  // A card outside the viewport can enter along the nearest visible row.
  // Don't create layers for all the rows it crosses off screen.
  const visibleRow = (row: number) => Math.max(firstRow, Math.min(row, endRow - 1));
  const live = new Map<number, CardFrame[]>();
  const copies: { index: number; frames: CardFrame[] }[] = [];
  for (let index = first; index < end; index++) {
    const left = (index - start.origin) * from;
    const right = index * to;
    function keyframes(route: RowChange[]) {
      const frames: CardFrame[] = [];
      for (let i = 0; i < route.length; i++) {
        const { row, offset } = route[i];
        const until = route[i + 1]?.offset ?? 1;
        const x0 = left - row * (startWidth + gap);
        const x1 = right - row * (endWidth + gap);
        const offsets = [offset, until];
        // Each projection is linear between the fade and clip boundaries.
        // Add only those crossings that occur while this copy owns the row.
        function addEdge(a: number, b: number) {
          if (a === b || Math.min(a, b) >= fadeRun) return;
          for (const distance of [0, fadeRun]) {
            const t = (distance - a) / (b - a);
            if (t > offset && t < until) offsets.push(t);
          }
        }
        addEdge(x0 + from, x1 + to);
        addEdge(startWidth + gap - x0, endWidth + gap - x1);
        if (offsets.length > 2) offsets.sort((a, b) => a - b);
        for (const t of offsets) {
          const x = x0 + (x1 - x0) * t;
          const current = from + (to - from) * t;
          const width = startWidth + gap + (endWidth - startWidth) * t;
          const position = x + extend(x + current) - extend(width - x);
          const rightAligned = position + current - pitch;
          frames.push({ offset: t, translate: `${100 * rightAligned / pitch}% ${row * rowHeight}px` });
        }
      }
      return frames;
    }

    function crossing(boundary: number) {
      const d0 = left + from / 2 - boundary * (startWidth + gap);
      const d1 = right + to / 2 - boundary * (endWidth + gap);
      return Math.max(0, Math.min(1, d0 / (d0 - d1)));
    }

    const initial = visibleRow(discoveryRow(index, start.span, start.origin));
    const final = visibleRow(Math.floor(index / endColumns));
    const route: RowChange[] = [{ row: initial, offset: 0 }];
    const mirror: RowChange[] = [];

    // An interrupted wrap can already have a fragment on either side.
    const head = visibleRow(Math.floor((index - start.origin) / start.span));
    const tail = visibleRow(Math.ceil((index + 1 - start.origin) / start.span) - 1);
    let other = head !== initial ? head : tail;
    if (other !== initial) mirror.push({ row: other, offset: 0 });

    const step = Math.sign(final - initial);
    for (let row = initial; row !== final; row += step) {
      const next = row + step;
      if (!mirror.length) {
        mirror.push({ row: next, offset: 0 });
      } else if (other !== next) {
        // At the center of a row both fragments are out of sight. Reuse
        // the same inert copy even when a song crosses several rows.
        mirror.push({ row: next, offset: crossing(row + 0.5) });
      }
      const offset = crossing(Math.max(row, next));
      route.push({ row: next, offset });
      mirror.push({ row, offset });
      other = row;
    }
    live.set(index, keyframes(route));
    if (mirror.length) copies.push({ index, frames: keyframes(mirror) });
  }
  return { first, end, live, copies, pitch, face, outline };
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
  return (first: number, end: number, songKey: (index: number) => string | undefined, focusedSong?: string) => {
    const assigned = Array.from({ length: end - first }, (_, offset) => {
      const index = first + offset;
      const key = songKey(index) ?? index;
      // A newly loaded song inherits the skeleton at its position.
      const from = previous.has(key) ? key : index;
      const slot = previous.get(from) ?? -1;
      previous.delete(from);
      return { index, key, slot };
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
