import test from 'node:test';
import assert from 'node:assert/strict';
import { createSearch } from '../src/renderer/lib/utils/search.ts';

test('spaces, hyphens and underscores match in every direction', () => {
  const variants = ['Moon Light', 'Moon-Light', 'Moon_Light'];
  for (const query of variants) {
    assert.deepEqual(variants.filter(createSearch(query).matches), variants);
  }
});

test('mixed separators collapse without changing substring or punctuation matching', () => {
  const search = createSearch('  moon__- light  ');
  assert.ok(search.matches('Blue MOON - Light (Live)'));
  assert.ok(!search.matches('Moonlight'));
  assert.ok(!search.matches('Moon.Light'));
  assert.ok(!search.matches('Light Moon'));
  assert.ok(createSearch('C++_Mix').matches('C++ Mix'));
});

test('song search checks title, artist and album independently', () => {
  const song = { title: 'Winter-Sky', artist: 'Quiet_Night', album: 'First Light' };
  assert.ok(createSearch('winter sky').matchesSong(song));
  assert.ok(createSearch('quiet-night').matchesSong(song));
  assert.ok(createSearch('first_light').matchesSong(song));
  assert.ok(!createSearch('sky quiet').matchesSong(song));
  assert.ok(!createSearch('night').matchesSong({ title: 'Winter-Sky' }));
});

test('empty and separator-only queries leave the list unfiltered', () => {
  for (const query of ['', ' ', '-', '_', ' _-- ']) {
    const search = createSearch(query);
    assert.equal(search.active, false);
    assert.ok(search.matchesSong({ title: 'Solo' }));
  }
});
