import test from 'node:test';
import assert from 'node:assert/strict';
import { sortLibrarySongs } from '../src/renderer/lib/utils/libraryOrdering.ts';

const songs = [
  { id: 'a', title: 'Alpha', artist: 'Zed', durationSeconds: 20, dateAdded: '2026-01-02' },
  { id: 'b', title: 'Bravo', artist: 'Amy', durationMs: 30000, dateAdded: '2026-01-01' },
  { id: 'c', title: 'Charlie', artist: 'Bob', durationSeconds: 10, dateAdded: '2026-01-03' },
];
const ids = songs => songs.map(song => song.id);

test('library fields sort in both directions without changing backend arrays', () => {
  for (const [mode, ascending] of [
    ['title', ['a', 'b', 'c']], ['artist', ['b', 'c', 'a']],
    ['duration', ['c', 'a', 'b']], ['dateAdded', ['b', 'a', 'c']],
  ]) {
    assert.deepEqual(ids(sortLibrarySongs(songs, mode, 'asc', true)), ascending);
    assert.deepEqual(ids(sortLibrarySongs(songs, mode, 'desc', true)), [...ascending].reverse());
  }
  assert.deepEqual(ids(songs), ['a', 'b', 'c']);
});

test('custom order retains saved ranks, appends new songs and ignores sort direction', () => {
  const ranked = [{...songs[0], sortOrder: 3}, {...songs[1], sortOrder: null}, {...songs[2], sortOrder: 0}, {id: 'd'}];
  for (const direction of ['asc', 'desc']) {
    assert.deepEqual(ids(sortLibrarySongs(ranked, 'custom', direction, true)), ['c', 'a', 'b', 'd']);
    assert.deepEqual(ids(sortLibrarySongs(ranked, 'custom', direction, false)), ['a', 'b', 'c', 'd']);
  }
});

test('missing metadata and equal sort values preserve source order', () => {
  const equal = [{ id: 'a', title: 'Same', dateAdded: 'bad-date' }, { id: 'b', title: 'Same' }];
  for (const mode of ['title', 'duration', 'dateAdded']) {
    assert.deepEqual(ids(sortLibrarySongs(equal, mode, 'asc', true)), ['a', 'b']);
  }
});
