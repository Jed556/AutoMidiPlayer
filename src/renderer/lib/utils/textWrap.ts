// x is relative to the line's alignment point. Keep fractional advances
// so a moving container doesn't introduce drift on the lower lines.
export interface TextPoint {
  start: number;
  end: number;
  row: number;
  x: number;
  part?: number;
  departingRow?: number;
}

interface TextSlide {
  start: number;
  end: number;
  part: number;
  x: number;
  to: number;
  shift: number;
}

interface TextLine {
  left: boolean;
  right: boolean;
  runs: TextSlide[];
}

export interface TextLayout {
  width: number;
  points: TextPoint[];
}

const graphemes = new Intl.Segmenter(undefined, { granularity: 'grapheme' });

// Ordinary Latin words move as a unit. Keep individual graphemes where
// the browser can wrap within a word, including CJK and long paths.
export function textRanges(text: string, breakAnywhere: boolean) {
  const ranges: { start: number; end: number }[] = [];
  let inWord = false;
  for (const { index, segment } of graphemes.segment(text)) {
    const letter = !breakAnywhere && /^[a-zA-Z0-9]$/.test(segment);
    const end = index + segment.length;
    if (letter && inWord) ranges[ranges.length - 1].end = end;
    else if (segment.trim()) ranges.push({ start: index, end });
    inWord = letter;
  }
  return ranges;
}

// Keep the alignment point live in CSS between line breaks. A drag can
// keep changing the width long after the last word has changed rows.
export function textAnchor(align: string, direction: string) {
  if (align === 'center') return 0.5;
  if (align === 'right' || align === (direction === 'rtl' ? 'start' : 'end')) return 1;
  return 0;
}

function project(layout: TextLayout, index: number, row: number) {
  const point = layout.points[index];
  return point.x + (point.row - row) * layout.width;
}

// A line break is a seam at the right edge of one line and the left edge
// of the next. Both fragments must still exist if a drag reverses here.
export function textLayoutAt(before: TextLayout, after: TextLayout, progress: number): TextLayout {
  if (progress <= 0) return before;
  if (progress >= 1) return after;
  const width = before.width + (after.width - before.width) * progress;
  const points = after.points.map((point, i) => {
    const old = before.points[i];
    const from = project(before, i, point.row);
    const departingRow = old.row === point.row ? old.departingRow : old.row;
    return { ...point, departingRow, x: from + (point.x - from) * progress };
  });
  return { width, points };
}

// Coalesce adjacent glyphs taking the same path. A typical wrap needs
// just the stationary prefix, departing tail and arriving prefix.
export function textSlides(before: TextLayout, after: TextLayout) {
  const lines = new Map<number, TextLine>();
  function add(index: number, row: number) {
    const old = before.points[index];
    const { start, end, row: target, x: to, part = 0 } = after.points[index];
    let line = lines.get(row);
    if (!line) {
      line = { left: false, right: false, runs: [] };
      lines.set(row, line);
    }
    // Fade only edges crossed by text. In particular the beginning of
    // the first line never crosses its left edge.
    if (old.row < row || target < row || (old.departingRow ?? row) < row) line.left = true;
    if (old.row > row || target > row || (old.departingRow ?? row) > row) line.right = true;
    const x = project(before, index, row);
    // Keep the destination's whole-line distance separate from its
    // pixel offset. The exit must stay outside the *current* edge.
    const shift = target - row;
    const last = line.runs.at(-1);
    if (last && last.end === after.points[index - 1].end && last.part === part && last.shift === shift
        && Math.abs((last.to - last.x) - (to - x)) < 0.1) {
      last.end = end;
    } else {
      line.runs.push({ start, end, part, x, to, shift });
    }
  }
  after.points.forEach((point, i) => {
    const old = before.points[i];
    add(i, point.row);
    if (old.row !== point.row) add(i, old.row);
    else if (old.departingRow !== undefined) add(i, old.departingRow);
  });
  return lines;
}
