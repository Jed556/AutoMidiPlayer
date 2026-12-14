import test from 'node:test';
import assert from 'node:assert/strict';
import {
  trackAnchor, trackOffsets, trackRows, trackScrollTop, trackWindow,
} from '../src/renderer/lib/utils/trackList.ts';

test('filtering and scrolling preserve the original MIDI track numbers and objects', () => {
  const tracks = [
    { index: 0, noteCount: 0 },
    { index: 1, noteCount: 12 },
    { index: 2, noteCount: 0 },
    { index: 4, name: '', notes: [{}] },
  ];
  const rows = trackRows(tracks);
  const hidden = trackOffsets(rows, 64, 67, [], 0);
  const shown = trackOffsets(rows, 64, 67, [], 1);
  const numbers = (offsets, top) => trackWindow(offsets, top, 128, 0).map(i => rows[i].number);
  assert.deepEqual(numbers(hidden, 0), [2, 5]);
  assert.deepEqual(numbers(shown, 128), [3, 5]);
  assert.equal(rows[trackWindow(hidden, 64, 64, 0)[0]].track, tracks[3]);
});

test('empty tracks open as a clipped group between playable rows, including expanded details', () => {
  const rows = trackRows([2, 0, 0, 4].map((noteCount, index) => ({ index, noteCount })));
  const offsets = progress => trackOffsets(rows, 60, 80, [0, 0, 1, 0], progress);
  assert.deepEqual(offsets(0), [0, 60, 60, 60, 120]);
  assert.deepEqual(offsets(0.15), [0, 60, 90, 90, 150]);
  assert.deepEqual(offsets(0.5), [0, 60, 120, 160, 220]);
  assert.deepEqual(offsets(1), [0, 60, 120, 260, 320]);
  assert.deepEqual(trackWindow(offsets(0.15), 0, 300, 0), [0, 1, 3]);
  assert.deepEqual(trackWindow(offsets(0), 0, 300, 0), [0, 3]);
});

test('the top track stays anchored through filtering, expansion and wrapping, except at the list start', () => {
  const rows = trackRows(Array.from({ length: 600 }, (_, index) => ({ index, noteCount: index % 3 })));
  const hidden = trackOffsets(rows, 64, 67, [], 0);
  const atStart = trackAnchor(hidden, 0);
  const anchor = trackAnchor(hidden, 11984);
  assert.deepEqual(anchor, { index: 281, inset: 16 });
  for (const progress of [0.15, 0.78, 1, 0.93, 0]) {
    const offsets = trackOffsets(rows, 64, 113, rows.map(() => progress), progress);
    assert.equal(trackScrollTop(offsets, atStart), 0);
    assert.equal(trackScrollTop(offsets, anchor), offsets[281] + 16);
  }
  const shown = trackOffsets(rows, 64, 67, [], 1);
  const empty = trackAnchor(shown, 3 * 64 + 50);
  assert.equal(trackScrollTop(hidden, empty), hidden[4], 'a disappearing row stops at its successor');
});

test('a long run of empty tracks keeps a bounded window during reveal and at the bottom', () => {
  const rows = trackRows(Array.from({ length: 10000 }, (_, index) => ({ index, noteCount: 0 })));
  assert.deepEqual(trackWindow([0], 0, 600, 256), []);
  for (const progress of [0, 0.001, 0.5, 1]) {
    const offsets = trackOffsets(rows, 64, 67, [], progress);
    const visible = trackWindow(offsets, 1e6, 600, 256);
    assert.ok(visible.length <= 15);
    if (!progress) assert.deepEqual(visible, []);
    else assert.equal(visible.at(-1), rows.length * progress - 1);
  }
});
