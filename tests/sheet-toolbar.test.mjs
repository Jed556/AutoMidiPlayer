import test from 'node:test';
import assert from 'node:assert/strict';
import { sheetToolbarLayout, sheetToolbarPositions } from '../src/renderer/lib/utils/sheetToolbar.ts';

const format = 199, split = 296, label = 83;
const toolbar = width => sheetToolbarLayout(width, format, split, label);

test('Sheet reserves the same icon padding when only the labels need to collapse', () => {
  const expanded = toolbar(609);
  assert.equal(expanded.compact, false);
  assert.equal(expanded.fullWidth, split + 8 + 15 + 8 + label);
  for (const width of [608, 580, 526]) {
    assert.deepEqual(toolbar(width), { ...expanded, compact: true, wrapped: false });
  }
  assert.deepEqual(toolbar(525), { ...expanded, wrapped: true });
});

test('layout and translated action names can change width without causing a wrap loop', () => {
  const width = 584;
  assert.equal(toolbar(width).compact, true);
  assert.equal(sheetToolbarLayout(width, format, split, 48).compact, false);
  for (const actionWidth of [48, 83, 150]) {
    const longer = sheetToolbarLayout(width, format + 110, split, actionWidth);
    assert.equal(longer.wrapped, true);
    assert.equal(longer.compact, false);
  }
  assert.equal(sheetToolbarLayout(width, format + 110, split, 260).compact, true);
});

test('the live row follows the center through the edges and returns to its original position', () => {
  for (const width of [506, 526, 704]) {
    const { fullWidth } = toolbar(width);
    const position = progress => sheetToolbarPositions(width, format, fullWidth, progress);
    const start = position(0), end = position(1);
    assert.equal(start.upper, format);
    assert.equal(start.onLowerRow, false);
    assert.ok(start.lower + fullWidth < 0);
    assert.equal(end.lower, 0);
    assert.equal(end.onLowerRow, true);
    assert.ok(end.upper > width);
    for (const progress of [0.1, 0.35, 0.8, 0.5, 0.2, 0]) {
      const { upper, lower, onLowerRow } = position(progress);
      assert.ok(Math.abs((upper - start.upper) - (lower - start.lower)) < 1e-6);
      assert.equal(onLowerRow, lower >= -fullWidth / 2);
    }
  }
});
