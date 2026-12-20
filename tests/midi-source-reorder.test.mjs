import assert from 'node:assert/strict';
import test from 'node:test';
import { sourceDisplayIndex, sourceDropIndex, sourceDropSlots } from '../src/renderer/lib/utils/midiSourceReorder.ts';

test('MIDI source drop slots account for wrapped tags above or below the dragged row', () => {
  const heights = [78, 95, 112, 78];
  assert.deepEqual(sourceDropSlots(heights, 0), [0, 95, 207, 285]);
  const slots = sourceDropSlots(heights, 1);
  assert.deepEqual(slots, [0, 78, 190, 268]);
  assert.equal(sourceDropIndex(slots, 1, -100), 0);
  assert.equal(sourceDropIndex(slots, 0, 190), 2);
  assert.equal(sourceDropIndex(slots, 2, 900), 3);
  assert.equal(sourceDropIndex(slots, 3, 78), 1);
});

test('MIDI source insertion stays stable around a midpoint in either direction', () => {
  const slots = sourceDropSlots([78, 78, 78], 1);
  assert.equal(sourceDropIndex(slots, 0, 40), 0);
  assert.equal(sourceDropIndex(slots, 0, 43), 1);
  assert.equal(sourceDropIndex(slots, 1, 38), 1);
  assert.equal(sourceDropIndex(slots, 1, 35), 0);
});

test('MIDI source preview ranks and gap positions match the final insertion for every move', () => {
  const heights = [78, 95, 78, 112, 78];
  for (const from of heights.keys()) {
    const slots = sourceDropSlots(heights, from);
    for (const to of heights.keys()) {
      const order = [...heights.keys()];
      order.splice(from, 1);
      order.splice(to, 0, from);
      let top = 0;
      for (const [index, original] of order.entries()) {
        const rank = sourceDisplayIndex(original, from, to);
        assert.equal(rank, index);
        const start = heights.slice(0, original).reduce((sum, height) => sum + height, 0);
        assert.equal(original === from ? slots[to] : start + (rank - original) * heights[from], top);
        top += heights[original];
      }
    }
  }
});
