import test from 'node:test';
import assert from 'node:assert/strict';
import { formatPlaylistTooltip } from '../src/renderer/lib/utils/playlistTooltip.ts';

const translate = (key, { count }) => `${count} ${key === 'nav.playlistSong' ? 'Song' : 'Songs'}`;
const tooltip = songs => formatPlaylistTooltip('All Songs', songs, translate);

test('playlist tooltip separates title from count and total playback time', () => {
  assert.equal(tooltip([]), 'All Songs\n0 Songs • 0:00');
  assert.equal(tooltip([{ durationMs: 65000 }]), 'All Songs\n1 Song • 1:05');
  assert.equal(tooltip(Array(12).fill({ durationSeconds: 5 })), 'All Songs\n12 Songs • 1:00');
  assert.equal(tooltip(Array(1200).fill({ durationMs: 3000 })), 'All Songs\n1.2k Songs • 1:00:00');
});
