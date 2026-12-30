import test from 'node:test';
import assert from 'node:assert/strict';
import { layoutMarkers, markerAt } from '../src/renderer/lib/components/PianoRoll/markerLayout.ts';

const marker = (id, timeMs) => ({ id, timeMs, key: 'D', noteDisplay: 'D', offsetDisplay: '+2' });

test('the selected badge paints last without changing song order or the editable marker', () => {
  const song = [marker('a', 300), marker('b', 1000), marker('c', 2600)];
  const layout = layoutMarkers(song, 'b');
  assert.deepEqual(layout.lines.map(item => item.time), [0.3, 1, 2.6]);
  assert.deepEqual(layout.badges.map(item => item.marker.id), ['a', 'c', 'b']);
  assert.deepEqual(song.map(item => item.id), ['a', 'b', 'c']);
  assert.equal(layout.badges[2].marker, song[1]);
  assert.equal(layout.badges[2].selected, true);
  assert.equal(layout.badges[2].label, 'D (+2)');
  assert.equal(layout.badges[2].note, 'D');

  song[1].time = 1.75;
  song[1].offsetDisplay = '+5';
  const updated = layoutMarkers(song);
  assert.equal(updated.lines[1].time, 1.75);
  assert.equal(updated.lines[1].label, 'D (+5)');
  assert.equal(updated.badges, updated.lines);
});

test('the roll and timeline distinguish their badges from a narrower seek line', () => {
  const original = marker('a', 1000);
  const layout = layoutMarkers([original]);
  const project = (_, time) => time * 100;
  for (const [surface, height, radius] of [['roll', 20, 28], ['timeline', 14, 14]]) {
    const hit = (x, y) => markerAt(layout, surface, x, y, project);
    assert.deepEqual(hit(100 + radius, height), { marker: original, isBadge: true });
    assert.equal(hit(100 - radius - 1, height), null);
    assert.deepEqual(hit(92, height + 1), { marker: original, isBadge: false });
    assert.equal(hit(109, height + 1), null);
    assert.equal(markerAt(layoutMarkers(), surface, 100, 1, project), null);
  }
});
