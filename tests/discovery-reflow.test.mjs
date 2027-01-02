import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import {
  createDiscoveryCellPool, discoveryAnchorShift, discoveryLayoutAt, discoveryRow,
  discoveryScrollBuffer, discoverySlide, rebaseDiscoveryLayout, retainDiscoveryRows,
} from '../src/renderer/lib/utils/discoveryReflow.ts';

const gap = 12, rowHeight = 128;
function slide(motion, first, end, total) {
  return discoverySlide(motion, first, end, total, gap, rowHeight);
}

// Sample linear transform interpolation, including the paired keyframes at a wrap.
function sample(plan, frames, progress) {
  const i = frames.findLastIndex(frame => frame.offset <= progress);
  const a = frames[i], b = frames[i + 1] ?? a;
  const p = b === a ? 0 : (progress - a.offset) / (b.offset - a.offset);
  const [x, y] = a.translate.split(' ').map(parseFloat);
  const [endX, endY] = b.translate.split(' ').map(parseFloat);
  const leftInset = plan.face.map(frame => {
    const [, percent, pixels] = frame.translate.match(/^calc\(([^%]+)% \+ (.+)px\)$/);
    return Number(percent) / 100 * (plan.pitch - gap) + Number(pixels);
  });
  const inset = leftInset[0] + (leftInset[1] - leftInset[0]) * progress;
  return {
    x: (x + (endX - x) * p) * plan.pitch / 100 + inset,
    row: (y + (endY - y) * p) / rowHeight,
    width: plan.pitch - gap - inset,
  };
}

function checkSlide(motion, first, end, total) {
  const plan = slide(motion, first, end, total);
  const paths = [...plan.live].map(([index, frames]) => ({ index, frames, live: true })).concat(plan.copies);
  assert.equal(plan.live.size, plan.end - plan.first);
  assert.equal(new Set(plan.copies.map(copy => copy.index)).size, plan.copies.length, 'one mirror per song at most');
  for (const { frames, index } of paths) {
    assert.ok(plan.live.has(index));
    assert.equal(frames[0].offset, 0);
    assert.equal(frames.at(-1).offset, 1);
    for (let i = 1; i < frames.length; i++) assert.ok(frames[i].offset >= frames[i - 1].offset);
  }
  for (const p of [0, 0.001, 0.07, 0.123, 0.32, 0.5, 0.731, 0.93, 0.999, 1]) {
    const { span, origin } = discoveryLayoutAt(motion, p, gap);
    const width = motion.startWidth + (motion.endWidth - motion.startWidth) * p + gap;
    const pitch = width / span;
    const expected = [], actual = [];
    for (let row = first; row < end; row++) {
      const start = origin + row * span;
      for (let index = Math.max(0, Math.floor(start + 1e-8)); index < Math.min(total, start + span - 1e-8); index++) {
        expected.push([row, index]);
      }
    }
    for (const { frames, index, live } of paths) {
      const { x, row, width: rendered } = sample(plan, frames, p);
      assert.ok(Number.isInteger(row) && row >= first && row < end, 'only prepare visible rows');
      assert.ok(Math.abs(rendered - (pitch - gap)) < 1e-6, 'the frame and face agree on the painted width');
      const raw = (index - origin - row * span) * pitch;
      if (raw + pitch < 1e-6) {
        assert.ok(x + rendered <= -16 - 4, 'left fragment clears the gutter and shadow');
        continue;
      }
      if (raw >= width - 1e-6) {
        assert.ok(x >= width - gap + 16 + 4, 'right fragment clears the gutter and shadow');
        continue;
      }
      if (raw + pitch < 4 * gap) {
        assert.ok(x <= raw + 1e-6 && x >= raw - gap - 1e-6);
      } else if (width - raw < 4 * gap) {
        assert.ok(x >= raw - 1e-6 && x <= raw + gap + 1e-6);
      } else {
        assert.ok(Math.abs(x - raw) < 1e-6, 'no change to the spacing of interior cards');
      }
      if (raw + pitch / 2 > 1e-6 && raw + pitch / 2 < width - 1e-6) assert.ok(live, 'the center is interactive');
      actual.push([row, index]);
    }
    assert.deepEqual(actual.sort(([r, i], [s, j]) => r - s || i - j), expected, 'both edges covered at ' + p);
  }
}

test('opening the sidebar keeps the selected song on its screen row at any catalog depth', () => {
  for (const row of [0, 100, 10000]) {
    const index = row * 7 + 2;
    const initial = { span: 7, origin: 0 };
    const shift = discoveryAnchorShift(index, initial, 6);
    const anchorRow = row + shift;
    const motion = { startWidth: 2232, endWidth: 1936, endColumns: 6,
      start: rebaseDiscoveryLayout(initial, shift) };
    const firstSong = anchorRow * motion.start.span + motion.start.origin;
    assert.equal(firstSong, row * 7);
    for (const width of [2232, 2217, 2100, 1970, 1936]) {
      const { span, origin } = discoveryLayoutAt(motion, (motion.startWidth - width) / (motion.startWidth - motion.endWidth), gap);
      assert.equal(discoveryRow(index, span, origin), anchorRow);
    }
    checkSlide(motion, anchorRow, anchorRow + 6, index + 100);
  }
});

test('reversing an interrupted sidebar wrap starts at the current song positions', () => {
  const initial = { span: 7, origin: 0 }, index = 700;
  const shift = discoveryAnchorShift(index, initial, 6);
  const opening = { startWidth: 2232, endWidth: 1936, endColumns: 6,
    start: rebaseDiscoveryLayout(initial, shift) };
  const midway = discoveryLayoutAt(opening, (2232 - 2080) / (2232 - 1936), gap);
  const reverseShift = discoveryAnchorShift(index, midway, 7);
  const closing = { startWidth: 2080, endWidth: 2216, endColumns: 7,
    start: rebaseDiscoveryLayout(midway, reverseShift) };
  const resumed = discoveryLayoutAt(closing, 0, gap);
  const first = Math.floor((index + 0.5 - midway.origin) / midway.span);
  for (let row = first; row < first + 5; row++) {
    const before = midway.origin + row * midway.span;
    const after = resumed.origin + (row + reverseShift) * resumed.span;
    assert.ok(Math.abs(before - after) < 1e-9);
  }
  checkSlide(closing, first + reverseShift, first + reverseShift + 5, 2000);
  const end = discoveryLayoutAt(closing, 1, gap);
  assert.equal(end.span, 7);
  assert.equal(end.origin, 0);
});

test('the last animated width matches the settled card even for a fractional change in pitch', () => {
  for (const [startWidth, endWidth, span, endColumns] of [
    [3392, 3112, 11, 10], [3112, 3392, 10, 11], [844, 556, 2, 1], [556, 828, 1, 2],
  ]) {
    const motion = { startWidth, endWidth, endColumns, start: { span, origin: 0 } };
    const plan = slide(motion, 0, 10, 200);
    const cardWidth = (startWidth + gap) / span - gap;
    const targetWidth = (endWidth + gap) / endColumns - gap;
    for (const frames of plan.live.values()) {
      assert.ok(Math.abs(sample(plan, frames, 0).width - cardWidth) < 1e-7);
      assert.ok(Math.abs(sample(plan, frames, 1).width - targetWidth) < 1e-7);
    }
    checkSlide(motion, 0, 10, 200);
  }
});

test('wrap fragments are fully outside both gutters before their nodes disappear', () => {
  for (const [from, to] of [[11, 10], [10, 11]]) {
    const motion = { startWidth: from * 310, endWidth: to * 310, endColumns: to, start: { span: from, origin: 0 } };
    const plan = slide(motion, 0, 10, 200);
    assert.ok(plan.copies.length);
    for (const { frames } of plan.copies) {
      for (const t of [0, 1]) {
        const { x, width } = sample(plan, frames, t);
        const rightEdge = (t ? motion.endWidth : motion.startWidth) + 16;
        assert.ok(x + width < -16 || x > rightEdge, 'even a four-pixel sliver would show through the fade');
      }
    }
  }
});

test('the title fade and action backdrop follow the hovered Discover card during wrapping', () => {
  const card = readFileSync(new URL('../src/renderer/lib/components/Discovery/DiscoveryCard.svelte', import.meta.url), 'utf8');
  const tint = card.match(/\.select:hover::before\s*\{[^}]*background:\s*([^;]+);/)?.[1];
  const surface = card.match(/article:has\(\.select:hover\)\s*\{[^}]*--wrap-surface:\s*([^;]+);/)?.[1];
  assert.ok(tint && surface?.includes(tint) && surface.includes('var(--card-bg)'), 'layer the hover tint over the base color');
  assert.match(card, /article::after,\s*:global\(\.wrapping\) \.actions::before\s*\{[^}]*background:\s*var\(--wrap-surface,/);
  assert.doesNotMatch(card, /(?:article::after|\.actions::before)\s*\{[^}]*background:\s*var\(--card-bg\)/);
});

test('wrapping positions the two edges without scaling artwork, labels or controls', () => {
  const motion = { startWidth: 844, endWidth: 556, endColumns: 1, start: { span: 2, origin: 0 } };
  const plan = slide(motion, 0, 7, 16);
  for (const frame of [...plan.face, ...plan.live.values()].flat()) {
    assert.ok('translate' in frame && !('scale' in frame) && !('transform' in frame));
  }
  const card = plan.live.get(0);
  for (const progress of [0, 0.25, 0.5, 0.75, 1]) {
    const { x, width } = sample(plan, card, progress);
    assert.ok(Math.abs(x) < 1e-7, 'artwork and text stay anchored at the left');
    const outline = plan.outline.map(frame => parseFloat(frame.scale));
    const borderWidth = (plan.pitch - gap) * (outline[0] + progress * (outline[1] - outline[0]));
    assert.ok(Math.abs(width - borderWidth) < 1e-7, 'the outline follows the controls');
  }
});

test('a wide grid wraps in both directions without evicting cached songs or rendering the catalog', () => {
  for (const [from, to] of [[12, 11], [11, 12], [7, 6], [6, 7], [2, 1], [1, 2]]) {
    const row = 10000;
    const start = { span: from, origin: 0 };
    const index = row * from;
    const first = row + discoveryAnchorShift(index, start, to);
    const motion = { startWidth: from * 310, endWidth: to * 310, endColumns: to, start: rebaseDiscoveryLayout(start, first - row) };
    const cached = { first: index - 60, end: index + 160 };
    const plan = slide(motion, first, first + 12, 200000);
    assert.deepEqual(retainDiscoveryRows(cached, plan.first, plan.end, 200000, 220), cached);
    assert.equal(plan.first, Math.min(index, first * to));
    assert.equal(plan.end, Math.max(index + 12 * from, (first + 12) * to));
    checkSlide(motion, first, first + 12, 200000);
  }
});

test('a resize can cross multiple rows, stop at a partial last row and reverse at the same width', () => {
  const motion = { startWidth: 1800, endWidth: 1800, endColumns: 6, start: { span: 3, origin: 0 } };
  checkSlide(motion, 0, 10, 53);
  checkSlide(motion, 3, 6, 53);
  checkSlide({ ...motion, start: discoveryLayoutAt(motion, 0.38, gap), endColumns: 3 }, 3, 9, 53);
  for (const [first, end, total] of [[0, 3, 0], [2, 2, 10], [20, 30, 53]]) {
    const plan = slide(motion, first, end, total);
    assert.equal(plan.live.size, 0);
    assert.equal(plan.copies.length, 0);
    assert.equal(plan.first, plan.end);
  }
});

test('a seven-column viewport prepares the next wheel step in either direction within the same card budget', () => {
  const rowsPerSide = 6, overscan = 2, visibleRows = 10;
  const capacity = visibleRows + 1 + 2 * (overscan + rowsPerSide);
  let firstVisible = 100;
  let mounted = { first: firstVisible, end: firstVisible + visibleRows };
  assert.deepEqual(discoveryScrollBuffer(rowsPerSide, 0), { before: 0, after: 0 });
  assert.deepEqual(discoveryScrollBuffer(rowsPerSide, 1), discoveryScrollBuffer(rowsPerSide, -1));
  assert.deepEqual(discoveryScrollBuffer(rowsPerSide, 150), { before: 3, after: 9 });
  for (const [move, nextMove] of [[5, 5], [5, -5], [-5, -5], [-5, 5]]) {
    firstVisible += move;
    const { before, after } = discoveryScrollBuffer(rowsPerSide, move);
    mounted = retainDiscoveryRows(mounted, firstVisible - overscan - before,
      firstVisible + visibleRows + overscan + after, 1000, capacity);
    assert.ok(mounted.first <= firstVisible + nextMove);
    assert.ok(mounted.end >= firstVisible + nextMove + visibleRows);
    assert.ok((mounted.end - mounted.first) * 7 <= 189);
  }
});

test('scrolling reuses departing cards while protecting focus and keeping overlapping songs on their nodes', () => {
  const assign = createDiscoveryCellPool();
  const render = (first, end, focused) => assign(first * 2, end * 2, index => `song-${index}`, focused);
  const first = render(0, 3);
  const next = render(1, 4, 'song-0');
  assert.deepEqual(next.slice(0, 4).map(cell => cell.slot), first.slice(2).map(cell => cell.slot));
  assert.ok(next.every(cell => cell.slot !== first[0].slot), 'retire the focused node when its song leaves');
  assert.ok(next.some(cell => cell.slot === first[1].slot), 'reuse an unfocused node');
  const jump = render(150, 153);
  assert.deepEqual(new Set(jump.map(cell => cell.slot)), new Set(next.map(cell => cell.slot)));
});

test('loading, sorting, and wrapping keep a unique node for each song and each edge fragment', () => {
  const assign = createDiscoveryCellPool();
  const skeletons = assign(0, 4, () => undefined);
  const titles = ['a', 'b', 'c', 'd'];
  const loaded = assign(0, 4, index => titles[index]);
  assert.deepEqual(loaded.map(cell => cell.slot), skeletons.map(cell => cell.slot));
  const sorted = assign(0, 4, index => titles[3 - index]);
  assert.deepEqual(sorted.map(cell => cell.slot), loaded.map(cell => cell.slot).reverse());
  const motion = { startWidth: 620, endWidth: 470, endColumns: 1, start: { span: 2, origin: 0 } };
  const range = slide(motion, 0, 4, 4);
  const wrapping = assign(range.first, range.end, index => titles[3 - index]);
  assert.deepEqual(wrapping, sorted);
  checkSlide(motion, 0, 4, 4);
});

test('scroll reversals reuse recent rows within a bounded window', () => {
  let mounted = { first: 10, end: 21 };
  for (let first = 11; first <= 20; first++) {
    mounted = retainDiscoveryRows(mounted, first, first + 11, 1000, 25);
  }
  assert.deepEqual(mounted, { first: 10, end: 31 });
  assert.deepEqual(retainDiscoveryRows(mounted, 10, 21, 1000, 25), mounted);
  assert.deepEqual(retainDiscoveryRows(mounted, 28, 39, 1000, 25), { first: 14, end: 39 });
  assert.deepEqual(retainDiscoveryRows(mounted, 900, 911, 1000, 25), { first: 900, end: 911 });
  assert.deepEqual(retainDiscoveryRows(mounted, 0, 5, 5, 25), { first: 0, end: 5 });
  assert.deepEqual(retainDiscoveryRows(mounted, 15, 24, 1000, 0), { first: 15, end: 24 });
  const full = { first: 0, end: 25 };
  assert.deepEqual(retainDiscoveryRows(full, 15, 25, 1000, 25), full, 'retain spare cards until their replacements arrive');
  assert.deepEqual(retainDiscoveryRows(full, 15, 26, 1000, 25), { first: 1, end: 26 });
});

test('interrupted layouts keep both partial ends of the viewport covered', () => {
  for (const span of [4, 3.98, 2.1, 5.4, 1, 1.01, 2.5]) {
    const motion = { startWidth: 1030, endWidth: 1326, endColumns: 4, start: { span, origin: 0.2 } };
    checkSlide(motion, 0, 9, 53);
    checkSlide(motion, 3, 6, 53);
  }
});
