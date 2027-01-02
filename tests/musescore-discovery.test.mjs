import test from 'node:test';
import assert from 'node:assert/strict';
import { render } from 'svelte/server';
import { loadControl } from './svelte-harness.mjs';
import { MIDI_SOURCE_PRESETS } from '../src/shared/defaults/midiSources.ts';
import { discoveryCardStats, discoveryItem, discoveryPage } from '../src/shared/types/onlineMidi.ts';
import { appendDiscoveryPage, createDiscoveryFeeds, discoverySong } from '../src/renderer/lib/utils/discoveryPool.ts';
import createReader from '../src-tauri/src/discovery/musescore/reader.js';

const source = MIDI_SOURCE_PRESETS.find(s => s.id === 'musescore');
const score = { id: 123, user: { id: 12, name: 'Player' }, title: 'Study', is_free: true,
  is_public_domain: true, is_private: false, is_pdf: false, is_official: false, is_downloadable: true };

function page(data) {
  const state = JSON.stringify({ config: {}, store: { page: { data } } }).replaceAll('"', '&quot;');
  return new Response('<div data-catalog="' + state + '"></div>');
}

test('local MuseScore search avoids canonical redirects on the first and next page', async () => {
  const requests = [];
  const reader = createReader((url, options) => {
    assert.equal(options.redirect, 'error');
    requests.push(url.search);
    return page({ scores: [score], pagination: { defaultPageSize: 20, totalCount: 40 },
      query_page: url.searchParams.get('page') ?? 1 });
  });
  const first = await reader.list(0, 'do re mi');
  const second = await reader.list(Number(first.nextCursor), 'do re mi');
  assert.equal(second.nextCursor, null);
  await reader.list(0, 'onyx');
  await reader.list(0, 'C++ ~ * & 100%');
  assert.deepEqual(requests, [
    '?score_format=interactive&text=do%20re%20mi',
    '?score_format=interactive&page=2&text=do%20re%20mi',
    '?score_format=interactive&text=onyx',
    '?score_format=interactive&text=C%2B%2B%20~%20%2A%20%26%20100%25'
  ]);
});

test('on-device catalog and detail cards offer preview and download for every non-PDF score', async () => {
  const scores = [
    { ...score, id: 121, title: 'Official score', is_official: true },
    { ...score, id: 122, is_pdf: 1 }, score,
    { ...score, id: 124, title: 'View only', is_downloadable: false },
    { ...score, id: 125, title: 'Non-free score', is_free: false, is_public_domain: false }
  ];
  const reader = createReader(url => {
    if (url.href === 'https://musescore.com/sheetmusic/interactive') {
      return page({ scores, pagination: { defaultPageSize: 20, totalCount: 40 }, query_page: 1 });
    }
    const detail = scores.find(s => url.href === 'https://musescore.com/user/12/scores/' + s.id);
    assert.ok(detail, 'Unexpected score URL ' + url.href);
    return page({ score: detail });
  });
  const [feed] = createDiscoveryFeeds([source], '');
  appendDiscoveryPage(feed, discoveryPage(await reader.list()));
  assert.equal(feed.cursor, '1');
  assert.deepEqual(feed.items.map(item => item.id), ['12-121', '12-123', '12-124', '12-125']);
  assert.equal(await reader.lookup('12-122'), null);

  const Card = loadControl('Discovery/DiscoveryCard.svelte', {
    discoveryCardStats,
    t: key => key, i18n: { currentLocale: 'en' }, SourceIcon() {}, DiscoveryArtwork() {},
    OverflowText() {}, FluentIcon() {}, PlayPauseIcon() {},
  });
  function checkActions(item) {
    assert.deepEqual(item.cardTags, ['downloads', 'tracks']);
    const { body } = render(Card, { props: { source, item, variants: [item], nextSource: source } });
    assert.ok(body.includes(item.title + ' · MuseScore · discover.details'));
    assert.ok(body.includes('data-shape="save"'), 'Missing download for ' + item.title);
    assert.ok(body.includes('data-shape="preview"'), 'Missing preview for ' + item.title);
  }
  for (const item of feed.items) {
    checkActions(item);
    const detail = discoveryItem(await reader.lookup(item.id));
    assert.equal(detail.id, item.id);
    checkActions(discoverySong(source, detail));
  }
});

test('a MuseScore HTTP 403 stops the media request before LibreScore runs', async () => {
  const requests = [];
  const reader = createReader(url => {
    requests.push(url.href);
    return new Response('Forbidden', { status: 403 });
  }, () => assert.fail('A denied score must never reach LibreScore'));

  await assert.rejects(reader.lookup('12-123', true), { httpStatus: 403, verificationRequired: false });
  assert.deepEqual(requests, ['https://musescore.com/user/12/scores/123']);
});
