import test from 'node:test';
import assert from 'node:assert/strict';
import {
  resizeSongColumns, songColumnLayout, songColumnWidths,
} from '../src/renderer/lib/components/Library/songColumns.ts';
import { songKey, songDate, songDuration } from '../src/renderer/lib/components/Library/songDisplay.ts';

test('resizers connect adjacent visible song columns at each breakpoint', () => {
  for (const [width, visible] of [
    [439, []],
    [440, ['album']],
    [560, ['album', 'date']],
    [780, ['album', 'key', 'date']],
    [880, ['album', 'key', 'bpm', 'date']],
    [980, ['album', 'key', 'bpm', 'transpose', 'date']],
  ]) {
    const layout = songColumnLayout(width);
    assert.deepEqual([...layout.visible], visible);
    assert.deepEqual([...layout.next], visible.map((name, i) => [visible[i - 1] ?? 'title', name]));
  }
});

test('a column drag uses the initial widths and keeps the paired columns within their bounds', () => {
  const widths = songColumnWidths();
  assert.deepEqual(widths, { album: 130, key: 65, bpm: 60, transpose: 80, date: 105 });
  assert.deepEqual(songColumnWidths({ key: 10, album: 205, transpose: 15, date: 42 }),
    { album: 205, key: 65, bpm: 60, transpose: 75, date: 100 });
  const drag = { startX: 100, left: 'album', right: 'date', widths };
  assert.deepEqual(resizeSongColumns(drag, 110), { ...widths, album: 140, date: 95 });
  assert.deepEqual(resizeSongColumns(drag, 400), { ...widths, album: 170, date: 65 });
  assert.deepEqual(resizeSongColumns(drag, 0), { ...widths, album: 60, date: 175 });
  const title = { ...drag, left: 'title', right: 'album' };
  assert.equal(resizeSongColumns(title, 180).album, 60);
  assert.equal(resizeSongColumns(title, -200).album, 300);
  assert.deepEqual(widths, songColumnWidths());
});

test('rows and drag previews format edited songs without stale object caches', () => {
  const song = { baseKeyOffset: -1, durationMs: 128300 };
  assert.equal(songKey(song), 'B2');
  song.baseKey = 0;
  assert.equal(songKey(song), 'C3');
  assert.equal(songDuration(song), '2:08');
  song.durationSeconds = 60.2;
  assert.equal(songDuration(song), '1:00');
  assert.equal(songDuration({ durationSeconds: -5 }), '0:00');
  assert.equal(songDate(new Date(2026, 1, 11)), 'Feb 11, 2026');
  assert.equal(songDate('invalid'), songDate(undefined));
});
