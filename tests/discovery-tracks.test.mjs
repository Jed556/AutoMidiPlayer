import test from 'node:test';
import assert from 'node:assert/strict';
import { parse } from 'svelte/compiler';
import { render } from 'svelte/server';
import { sineInOut } from 'svelte/easing';
import { Tween } from 'svelte/motion';
import { randomSkeletonWidth } from '../src/renderer/lib/components/Text/skeletonWidth.ts';
import { discoveryCardStats, discoveryItem } from '../src/shared/types/onlineMidi.ts';
import { trackCounterValue } from '../src/renderer/lib/utils/discoveryReveal.ts';
import { loadControl } from './svelte-harness.mjs';

const controls = {
  Tween, sineInOut, trackCounterValue,
  t: (key, values) => values ? key + ' ' + (values.number ?? values.count) : key,
  i18n: { currentLocale: 'en-US' },
  animationStore: { durationMs: 200 },
  prefersReducedMotion: { current: false },
  RollingIndex: loadControl('Text/RollingIndex.svelte'),
  DiscoveryBar: loadControl('Discovery/DiscoveryBar.svelte', { randomSkeletonWidth }),
  OverflowText(payload, { text }) { payload.push(text); },
  DiscoveryReveal(payload, { children }) { children(payload); },
  InlineLink(payload, { children }) { children(payload); },
};
const Tracks = loadControl('Discovery/DiscoveryTracks.svelte', controls);
const fallback = ['Flute', 'Clarinet'];
const tracks = [
  { index: 1, name: 'Melody', instrumentName: 'Violin', channel: 0, programId: 40, noteCount: 1234 },
  { index: 3, name: 'Track 4', instrumentName: 'Standard Drum Kit', channel: 9, programId: null, noteCount: 85 },
];

function textContent(html) {
  function readText(node) {
    if (node.type === 'Text') return node.data;
    if (node.type !== 'RegularElement') return '';
    return node.fragment.nodes.map(readText).join('');
  }
  return parse(html, { modern: true }).fragment.nodes.map(readText).join('').replace(/\s+/g, ' ').trim();
}

test('rendered text ignores attributes and comments while keeping adjacent digits together', () => {
  const html = '<span title="2 > 1">0</span><!-- digit --><span>2</span> A &amp; B';
  assert.equal(textContent(html), '02 A & B');
});

test('the song list counter keeps decimal places separate and only pads on request', () => {
  for (const [value, minDigits, expected] of [[2, undefined, '2'], [0, 2, '00'], [9, 2, '09'], [10, 2, '10'], [101, 2, '101']]) {
    const { body } = render(controls.RollingIndex, { props: { value, minDigits } });
    assert.equal(textContent(body), expected);
    assert.equal(body.match(/class="counter-digit/g).length, expected.length);
  }
});

test('all Discover counters keep the last roll for the same finish regardless of track number', () => {
  const targets = [1, 2, 3, 6, 8, 12, 105];
  const at = elapsed => targets.map(n => trackCounterValue(n, sineInOut(elapsed)));
  assert.deepEqual(at(0), targets.map(() => 0));
  const halfway = at(0.51);
  assert.deepEqual(halfway.slice(0, 5), [0, 1, 1, 3, 4]);
  let previous = at(0);
  for (let frame = 1; frame < 100; frame++) {
    const next = at(frame / 100);
    assert.ok(next.every((n, i) => Number.isInteger(n) && n >= previous[i] && n < targets[i]));
    previous = next;
  }
  assert.deepEqual(at(1), targets);
  assert.equal(trackCounterValue(0, 0.7), 0);
});

test('track placeholders line up with instrument and note columns and start at 00', () => {
  for (const instruments of [fallback, [], Array(20).fill('Piano')]) {
    const { body } = render(Tracks, { props: { tracks: null, pending: true, instruments } });
    const count = Math.min(instruments.length || 5, 16);
    assert.match(body, /aria-busy="true"[\s\S]*tracks.notes[\s\S]*<ol aria-hidden="true"/);
    assert.doesNotMatch(body, /data-tooltip=|track-name|discover.channel/);
    assert.equal(body.match(/class="track-row/g).length, count);
    assert.equal(body.match(/data-shape="label"/g).length, count);
    assert.equal(body.match(/data-shape="value"/g).length, count);
    for (const [row] of body.matchAll(/<li\b.*?<\/li>/gs)) assert.match(textContent(row), /^00/);
  }
});

test('Discover cards show only the counts selected by the add-on and keep BPM in Details', () => {
  const Card = loadControl('Discovery/DiscoveryCard.svelte', {
    ...controls, discoveryCardStats, DiscoveryArtwork() {}, SourceIcon() {}, PlayPauseIcon() {},
    FluentIcon(payload, { name }) { payload.push(name); },
  });
  const source = { id: 'fixture', name: 'Example', endpoints: { download: true, preview: true } };
  const item = { source, id: 'study', title: 'Study', instruments: fallback, tags: ['Classical'], canDownload: true,
    canPreview: true, details: [{ label: 'BPM', value: '120' }, { label: 'Downloads', value: '23' }, { label: 'Plays', value: '1234' }] };
  const show = (cardTags, trackCount) => render(Card, { props: {
    source, item: { ...item, cardTags }, trackCount, variants: [item], nextSource: source,
  } }).body;
  const body = show(['downloads', 'tracks'], 5);
  assert.doesNotMatch(body, /Flute|Clarinet|Classical|BPM|play-outline|data-shape="chip"/);
  assert.match(body, /data-shape="source-icon"/);
  assert.match(textContent(body), /ArrowDownload\s*23\s*Guitar\s*5/);
  assert.match(body, /data-shape="save"[\s\S]*data-shape="preview"/);
  const plays = show(['plays', 'tracks']);
  assert.match(plays, /play-outline[\s\S]*1,234/);
  assert.doesNotMatch(plays, /discover.card.downloads|Guitar|BPM/);
  assert.doesNotMatch(show([], 4), /data-shape="stat"/);
});

test('source card tags keep order, reject invalid counts and never infer tracks from instruments', () => {
  const raw = { id: 'a', title: 'Study', instruments: fallback, cardTags: ['junk', 'plays', 'plays', 'tracks', 'likes'],
    details: [{ label: 'Plays', value: '0' }, { label: 'Tracks', value: '16' }, { label: 'Likes', value: '8' }] };
  const item = discoveryItem(raw);
  assert.deepEqual(item.cardTags, ['plays', 'tracks']);
  assert.deepEqual(discoveryCardStats(item), [{ tag: 'plays', count: 0 }, { tag: 'tracks', count: 16 }]);
  assert.deepEqual(discoveryCardStats(item, 3), [{ tag: 'plays', count: 0 }, { tag: 'tracks', count: 3 }]);
  assert.deepEqual(discoveryCardStats(discoveryItem({ ...raw, cardTags: [] }), 4), []);
  assert.deepEqual(discoveryCardStats(discoveryItem({ ...raw, cardTags: ['likes', 'views'], details: [
    { label: 'Likes', value: '-5' }, { label: 'Views', value: '2,900' },
  ] })), [{ tag: 'views', count: 2900 }]);
  const recent = discoveryItem({ ...raw, details: [], trackCount: 12 });
  assert.deepEqual(discoveryCardStats(recent), [{ tag: 'tracks', count: 12 }]);
  assert.deepEqual(discoveryCardStats(discoveryItem({ ...raw, details: [] })), []);
});

test('the selected song shows playable tracks below details with original numbering and MIDI instruments', () => {
  const Details = loadControl('Discovery/DiscoveryDetails.svelte', {
    ...controls, onMount() {}, DiscoveryArtwork() {}, SourceIcon() {},
    DiscoveryHeaderText: loadControl('Discovery/DiscoveryHeaderText.svelte'),
    CustomScrollViewer(payload, { children }) { payload.push('<main>'); children(payload); payload.push('</main>'); },
    DiscoveryTracks(payload, props) { Tracks(payload, { ...props, pending: false, tracks }); },
  });
  const item = { id: 'test', title: 'Study', instruments: fallback, tags: ['Classical'],
    details: [{ label: 'Artist', value: 'Example' }] };
  const { body } = render(Details, { props: { item, source: { name: 'Fixture', endpoints: {} } } });
  assert.doesNotMatch(body, /Classical|Clarinet|Flute|Track 4/);
  assert.match(body, /song-header[\s\S]*?Study[\s\S]*?Fixture[\s\S]*?<main>[\s\S]*?discover.details/);
  assert.match(body, /discover.details[\s\S]*Artist[\s\S]*nav.tracks[\s\S]*tracks.notes/);
  assert.match(textContent(body), /02\s*Violin\s*Melody\s*1,234\s*04\s*Standard Drum Kit/);
  assert.equal(body.match(/class="track-name/g).length, 1);
  assert.match(body, /data-tooltip-follow="true" data-tooltip="discover.channel 1 · discover.program 40"/);
  assert.match(body, /data-tooltip-follow="true" data-tooltip="discover.channel 10"/);
});

test('source instrument names never become invented track rows and errors remain retryable', () => {
  const show = (props) => render(Tracks, { props: { tracks: null, instruments: [], ...props } }).body;
  const names = show({ instruments: fallback });
  assert.match(names, /discover.instruments[\s\S]*Flute, Clarinet/);
  assert.doesNotMatch(names, /track-row|nav.tracks/);
  assert.match(show({}), /discover.tracksUnavailable/);
  assert.match(show({ tracks: [] }), /discover.noTracks/);
  assert.match(show({ failed: true, instruments: fallback }), /Flute, Clarinet[\s\S]*discover.trackError[\s\S]*discover.retry/);
});
