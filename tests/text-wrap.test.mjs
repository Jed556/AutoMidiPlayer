import test from 'node:test';
import assert from 'node:assert/strict';
import { textAnchor, textLayoutAt, textRanges, textSlides } from '../src/renderer/lib/utils/textWrap.ts';

test('wrap measurements group ordinary words and preserve breakable graphemes and UTF-16 offsets', () => {
  const parts = (text, anywhere = false) => textRanges(text, anywhere).map(({ start, end }) => text.slice(start, end));
  assert.deepEqual(parts('Play  MIDI2-file / 音乐 🎹 🎵'), ['Play', 'MIDI2', '-', 'file', '/', '音', '乐', '🎹', '🎵']);
  assert.deepEqual(parts('abc e\u0301 👩‍🎤', true), ['a', 'b', 'c', 'e\u0301', '👩‍🎤']);
  assert.deepEqual(parts('Word\u00adwrap'), ['Word', '\u00ad', 'wrap']);
});

function layout(width, ...positions) {
  return { width, points: positions.map(([row, x], start) => ({ row, x, start, end: start + 1 })) };
}

function edges(lines) {
  return [...lines].sort(([a], [b]) => a - b).map(([, { left, right }]) => [left, right]);
}

const wide = layout(106, [0, 0], [0, 20], [0, 80], [0, 91]);
const narrow = layout(95, [0, 0], [0, 20], [1, 0], [1, 11]);

function position(run, width, anchor = 0) {
  return (anchor + run.shift) * width + run.to;
}

test('only the crossed edges fade and the first words stay still in either direction', () => {
  for (const [from, to] of [[wide, narrow], [narrow, wide]]) {
    const lines = textSlides(from, to);
    assert.deepEqual(edges(lines), [[false, true], [true, false]]);
    assert.deepEqual(lines.get(0).runs[0], { start: 0, end: 2, part: 0, x: 0, to: 0, shift: 0 });
    assert.equal(lines.get(0).runs.length, 2);
    assert.equal(lines.get(1).runs.length, 1);
  }
  const down = textSlides(wide, narrow);
  assert.deepEqual(down.get(0).runs[1], { start: 2, end: 4, part: 0, x: 80, to: 0, shift: 1 });
  assert.deepEqual(down.get(1).runs[0], { start: 2, end: 4, part: 0, x: -26, to: 0, shift: 0 });
  const up = textSlides(narrow, wide);
  assert.deepEqual(up.get(1).runs[0], { start: 2, end: 4, part: 0, x: 0, to: 80, shift: -1 });
  assert.deepEqual(up.get(0).runs[1], { start: 2, end: 4, part: 0, x: 95, to: 80, shift: 0 });
});

test('the final frame tracks the live width even when no further words wrap', () => {
  for (const [align, fraction] of [['left', 0], ['center', 0.5], ['right', 1]]) {
    const anchor = textAnchor(align, 'ltr');
    const initial = layout(750, [0, -700 * anchor], [0, 605 - 700 * anchor]);
    const wrapped = layout(654, [0, -600 * anchor], [1, -95 * anchor]);
    const lines = textSlides(initial, wrapped);
    for (const width of [617, 654, 660]) {
      assert.equal(position(lines.get(0).runs[0], width, anchor), (width - 600) * fraction);
      assert.equal(position(lines.get(1).runs[0], width, anchor), (width - 95) * fraction);
      assert.ok(position(lines.get(0).runs[1], width, anchor) >= width, 'departing copy stays past the right edge');
    }
  }
  const up = textSlides(narrow, wide);
  assert.equal(position(up.get(1).runs[0], 116), -36);
});

test('inline links stay separate from adjacent text even when the whole phrase moves together', () => {
  const before = layout(200, [0, 0], [0, 90], [0, 110], [0, 150]);
  const after = layout(130, [0, 0], [1, 0], [1, 20], [1, 60]);
  for (const state of [before, after]) {
    for (const [i, part] of [0, 0, 1, 2].entries()) {
      const start = part === 0 ? i : 0;
      Object.assign(state.points[i], { part, start, end: start + 1 });
    }
  }
  const lines = textSlides(before, after);
  assert.deepEqual(lines.get(1).runs.map(run => run.part), [0, 1, 2]);
  assert.deepEqual(lines.get(0).runs.map(run => run.part), [0, 0, 1, 2]);
  assert.deepEqual(edges(lines), [[false, true], [true, false]]);
});

test('a change of line breaks can move several words without changing the height', () => {
  const before = layout(100, [0, 0], [0, 86], [1, 0], [1, 83], [2, 0]);
  const after = layout(90, [0, 0], [1, 0], [1, 12], [2, 0], [2, 18]);
  const lines = textSlides(before, after);
  assert.deepEqual(edges(lines), [[false, true], [true, true], [true, false]]);
  assert.deepEqual(lines.get(1).runs[1], { start: 2, end: 3, part: 0, x: 0, to: 12, shift: 0 });
  assert.deepEqual(edges(textSlides(after, after)), [[false, false], [false, false], [false, false]]);
});

test('the start of a later line stays opaque if only its end wraps', () => {
  const before = layout(100, [0, 0], [1, 0], [1, 80]);
  const after = layout(90, [0, 0], [1, 0], [2, 0]);
  assert.deepEqual(edges(textSlides(before, after)), [[false, false], [false, true], [true, false]]);
});

test('a resize during a wrap preserves both pieces at their painted positions', () => {
  assert.deepEqual(textLayoutAt(wide, narrow, 0), wide);
  assert.deepEqual(textLayoutAt(wide, narrow, 1), narrow);
  const mid = textLayoutAt(wide, narrow, 0.5);
  for (const target of [wide, narrow]) {
    const lines = textSlides(mid, target);
    assert.deepEqual(edges(lines), [[false, true], [true, false]]);
    assert.equal(lines.get(0).runs[1].x, 87.5);
    assert.equal(lines.get(1).runs[0].x, -13);
  }
  const wider = { ...narrow, width: 101 };
  const reversed = textSlides(textLayoutAt(wide, wider, 0.5), wide);
  assert.equal(reversed.get(0).runs[1].x, 90.5);
  assert.equal(reversed.get(1).runs[0].x, -13);
});

test('native UTF-16 offsets survive grouping, including whitespace and emoji', () => {
  const text = '中文 🎹';
  const points = [{ start: 0, end: 1, row: 0, x: 0 }, { start: 1, end: 2, row: 0, x: 18 },
    { start: 3, end: 5, row: 0, x: 42 }];
  const lines = textSlides({ width: 60, points }, {
    width: 38, points: [points[0], points[1], { ...points[2], row: 1, x: 0 }],
  });
  const words = row => lines.get(row).runs.map(({ start, end }) => text.slice(start, end));
  assert.deepEqual(words(0), ['中文', '🎹']);
  assert.deepEqual(words(1), ['🎹']);
});
