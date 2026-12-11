import test from 'node:test';
import assert from 'node:assert/strict';
import {
  createDiscoveryCellPool, discoveryAnchorShift, discoveryCells, discoveryScrollBuffer,
  discoverySidebarLayout, rebaseDiscoveryLayout, retainDiscoveryRows,
} from '../src/renderer/lib/utils/discoveryReflow.ts';

test('opening the sidebar keeps the selected song on its screen row at any catalog depth', () => {
  for (const row of [0, 100, 10000]) {
    const index = row * 7 + 2;
    const initial = { span: 7, origin: 0 };
    const shift = discoveryAnchorShift(index, initial, 6);
    const anchorRow = row + shift;
    const motion = { hostWidth: 2264, startWidth: 2232, endWidth: 1936, endColumns: 6,
      start: rebaseDiscoveryLayout(initial, shift) };
    const firstSong = anchorRow * motion.start.span + motion.start.origin;
    assert.equal(firstSong, row * 7);
    for (const width of [2232, 2217, 2100, 1970, 1936]) {
      const { span, origin, cardPitch } = discoverySidebarLayout(motion, width, 12);
      assert.equal(cardPitch, (motion.startWidth + 12) / 7, 'reuse the initial card width for the whole slide');
      const cells = discoveryCells(anchorRow, anchorRow + 6, span, index + 100, origin);
      assert.deepEqual(cells.filter(cell => cell.index === index && cell.edge === null).map(cell => cell.row), [anchorRow]);
      assert.ok(cells[0].index >= firstSong - 6 && cells[0].index <= firstSong + 6);
      assert.ok(cells.length <= 6 * 8);
    }
  }
});

test('reversing an interrupted sidebar wrap starts at the current song positions', () => {
  const initial = { span: 7, origin: 0 }, index = 700;
  const shift = discoveryAnchorShift(index, initial, 6);
  const opening = { hostWidth: 2264, startWidth: 2232, endWidth: 1936, endColumns: 6,
    start: rebaseDiscoveryLayout(initial, shift) };
  const midway = discoverySidebarLayout(opening, 2080, 12);
  const reverseShift = discoveryAnchorShift(index, midway, 7);
  const closing = { hostWidth: 2264, startWidth: 2080, endWidth: 2216, endColumns: 7,
    start: rebaseDiscoveryLayout(midway, reverseShift) };
  const resumed = discoverySidebarLayout(closing, 2080, 12);
  const first = Math.floor((index + 0.5 - midway.origin) / midway.span);
  const before = discoveryCells(first, first + 5, midway.span, 2000, midway.origin);
  const after = discoveryCells(first + reverseShift, first + 5 + reverseShift, resumed.span, 2000, resumed.origin);
  assert.deepEqual(before.map(cell => cell.index), after.map(cell => cell.index));
  before.forEach((cell, i) => assert.ok(Math.abs(cell.column - after[i].column) < 1e-9));
  const end = discoverySidebarLayout(closing, 2216, 12);
  assert.equal(end.span, 7);
  assert.equal(end.origin, 0);
});

test('a large change in card width lays out the contents at their actual size', () => {
  const motion = { hostWidth: 836, startWidth: 804, endWidth: 508, endColumns: 1, start: { span: 2, origin: 0 } };
  for (const width of [804, 650, 508]) {
    const { span, cardPitch } = discoverySidebarLayout(motion, width, 12);
    assert.equal(cardPitch, (width + 12) / span);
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
  const render = (first, end, focused) => assign(discoveryCells(first, end, 2, 1000), index => `song-${index}`, focused);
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
  const positions = discoveryCells(0, 2, 2, 4);
  const skeletons = assign(positions, () => undefined);
  const titles = ['a', 'b', 'c', 'd'];
  const loaded = assign(positions, index => titles[index]);
  assert.deepEqual(loaded.map(cell => cell.slot), skeletons.map(cell => cell.slot));
  const sorted = assign(positions, index => titles[3 - index]);
  assert.deepEqual(sorted.map(cell => cell.slot), loaded.map(cell => cell.slot).reverse());
  const wrapping = assign(discoveryCells(0, 3, 1.6, 4), index => titles[3 - index]);
  assert.equal(new Set(wrapping.map(cell => cell.slot)).size, wrapping.length);
  assert.deepEqual(wrapping.filter(cell => cell.edge === null).map(cell => cell.slot), sorted.map(cell => cell.slot));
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

test('intermediate widths cover every row and give each song one interactive card', () => {
  const total = 53;
  for (const span of [4, 3.98, 2.1, 5.4, 1, 1.01, 2.5, 4]) {
    const rows = Math.ceil(total / span);
    const cells = discoveryCells(0, rows, span, total);
    assert.deepEqual(cells.filter(cell => cell.edge === null).map(cell => cell.index),
      Array.from({ length: total }, (_, index) => index));
    const edges = cells.filter(cell => cell.edge !== null).map(cell => cell.edge);
    assert.equal(new Set(edges).size, edges.length, 'each row boundary can reuse a single inert card');
    for (let row = 0; row < rows; row++) {
      const strip = cells.filter(cell => cell.row === row);
      let covered = 0;
      for (const cell of strip) {
        assert.ok(cell.column <= covered + 1e-9, 'gap before the next card');
        covered = cell.column + 1;
      }
      assert.ok(covered >= Math.min(span, total - row * span) - 1e-9, 'gap at the right edge');
    }
    assert.deepEqual(discoveryCells(3, 6, span, total), cells.filter(cell => cell.row >= 3 && cell.row < 6));
  }
});
