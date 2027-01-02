import * as discovery from '../src/shared/types/onlineMidi.ts';
import { appendDiscoveryPage, countSourcesNeedingAttention, createDiscoveryFeeds, groupDiscoverySongs, interleaveSources, staleDiscoveryCursor } from '../src/renderer/lib/utils/discoveryPool.ts';
import * as sharedDefaults from '../src/shared/defaults/settings.ts';
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { compileModule } from 'svelte/compiler';
import { elementByClass } from './svelte-harness.mjs';
import { dedupeIssuesByKind, groupDuplicateFiles } from '../src/renderer/lib/utils/fileIssueGroups.ts';
import {
  AUDIO_EXTENSIONS,
  createDropRouter,
  filterAudioPaths,
  filterMidiFilePaths,
  normalizeTargetPlaylistId,
  resolveDropTargetPlaylistId,
} from '../src/renderer/lib/utils/midiImport.ts';
import { getMarkerNoteDisplay, formatBpm } from '../src/renderer/lib/utils/musicConstants.ts';

const duplicateIssue = (path, songId, relatedPath) => ({
  kind: 'duplicate', path, songId, relatedPath, title: 'Same title', details: null,
});

test('duplicate cards group all copies by song and include the current file once', () => {
  const songs = [{ id: 'one', title: 'Same title', filePath: 'C:\\MIDIs\\Song.mid' },
    { id: 'two', title: 'Same title', filePath: 'D:\\MIDIs\\Other.mid' }];
  const issues = [duplicateIssue('C:\\MIDIs\\Song (1).mid', 'one', songs[0].filePath),
    duplicateIssue('D:\\Copies\\Song.mid', 'one', songs[0].filePath),
    duplicateIssue('D:\\MIDIs\\Other (1).mid', 'two', songs[1].filePath),
    duplicateIssue('C:\\MIDIs\\Song (1).mid', 'one', songs[0].filePath),
    { ...duplicateIssue('broken.mid', null, null), kind: 'invalid' }];
  const groups = groupDuplicateFiles(issues, songs);
  assert.equal(groups.length, 2, 'Identical titles must not merge different songs');
  assert.deepEqual(groups[0].copies.map(copy => copy.path), [songs[0].filePath, issues[0].path, issues[1].path]);
  assert.deepEqual(groups[0].copies.map(copy => copy.isCurrent), [true, false, false]);
  assert.equal(groups[0].copies[1].name, 'Song (1).mid');

  const replacement = { ...songs[0], filePath: issues[1].path };
  const switched = groupDuplicateFiles([
    duplicateIssue(songs[0].filePath, 'one', replacement.filePath),
    duplicateIssue(issues[0].path, 'one', replacement.filePath),
  ], [replacement]);
  assert.equal(switched[0].id, groups[0].id);
  assert.deepEqual(switched[0].copies.map(copy => copy.path), [replacement.filePath, songs[0].filePath, issues[0].path]);
  assert.equal(switched[0].copies[0].isCurrent, true);
});

test('duplicate cards use the related path when a library record is unavailable', () => {
  const groups = groupDuplicateFiles([
    duplicateIssue('/music/one-copy.mid', null, '/music/one.mid'),
    duplicateIssue('/backup/one-copy.mid', null, '/music/one.mid'),
    duplicateIssue('/music/two-copy.mid', null, '/music/two.mid'),
  ], []);
  assert.equal(groups.length, 2);
  assert.equal(groups[0].title, 'one');
  assert.equal(groups[0].copies.length, 3);
  assert.deepEqual(groups[0].copies[0], { path: '/music/one.mid', name: 'one.mid', isCurrent: true });
});

test('dedupeIssuesByKind keeps one entry per path within a conflict category', () => {
  const issues = [
    { kind: 'missing', path: 'C:\\MIDIs\\Missing.mid', songId: 'song-1', relatedPath: null, title: 'Missing', details: null },
    { kind: 'missing', path: 'C:\\MIDIs\\Missing.mid', songId: 'song-2', relatedPath: null, title: 'Missing', details: null },
    { kind: 'invalid', path: 'C:\\MIDIs\\Missing.mid', songId: null, relatedPath: null, title: 'Missing', details: 'Bad header' },
    { kind: 'missing', path: 'C:\\MIDIs\\Other.mid', songId: 'song-3', relatedPath: null, title: 'Other', details: null },
  ];
  const missing = dedupeIssuesByKind(issues, 'missing');
  assert.deepEqual(missing.map(issue => issue.songId), ['song-1', 'song-3']);
  assert.equal(dedupeIssuesByKind(issues, 'invalid').length, 1);
});

test('Discovery normalizes optional card fields and per-song playback permissions', () => {
  const page = discovery.discoveryPage({ items: [
    { id: 'a', title: 'Solo', tags: ['Study', 'Study'], instruments: ['Piano'], canPreview: true },
    { id: 'b', title: 'Untitled arrangement', canDownload: 'true' },
  ], nextCursor: '2' });
  assert.deepEqual(page.items[0].tags, ['Study']);
  assert.deepEqual(page.items[0].instruments, ['Piano']);
  assert.equal(page.items[0].canPreview, true);
  assert.deepEqual(page.items[1].details, []);
  assert.equal(page.items[1].canDownload, false);
  assert.equal(page.nextCursor, '2');
  assert.throws(() => discovery.discoveryPage({ items: [{}] }), /identity/);
});

test('Discovery normalizes artwork, detail avatars, and passes filterField', async () => {
  const item = discovery.discoveryItem({
    id: 'art-1',
    title: 'Artwork Song',
    artwork: ' /art/cover.png ',
    details: [{ label: 'Arranger', value: 'Maker', avatar: ' /avatars/maker.png ' }],
    uploader: 'UploaderName',
    uploaderAvatar: 'https://cdn.example/pfp.png',
  });
  assert.equal(item.artwork, '/art/cover.png');
  assert.deepEqual(item.details, [
    { label: 'Arranger', value: 'Maker', avatar: '/avatars/maker.png' },
    { label: 'Uploader', value: 'UploaderName', avatar: 'https://cdn.example/pfp.png' },
  ]);

  const { api, calls } = await nativeHarness();
  await api.onlineMidi.page('nanomidi', 'Maker', null, 'arranger');
  assert.deepEqual(calls.at(-1), ['discovery_catalog', {
    sourceId: 'nanomidi', query: 'Maker', cursor: null, filterField: 'arranger',
  }]);
});

test('Discover requests track metadata separately from playback and respects the preview flag', async () => {
  const { api, calls } = await nativeHarness();
  await api.onlineMidi.tracks('source', 'first', false);
  await api.onlineMidi.tracks('source', 'second', true);
  assert.deepEqual(calls, [
    ['discovery_tracks', { sourceId: 'source', id: 'first', canPreview: false }],
    ['discovery_tracks', { sourceId: 'source', id: 'second', canPreview: true }],
  ]);
});

test('Discovery sorts loaded pages together and keeps missing metadata last', () => {
  const song = (id, uploaded, likes) => discovery.discoveryItem({ id, title: 'Song ' + id, details: [
    { label: 'Uploaded', value: uploaded }, { label: 'Likes', value: likes },
  ] });
  const songs = [song('3', null, null), song('10', '2025-03-01', '0'), song('2', '2026-02-01', '1,200')];
  assert.deepEqual(discovery.availableDiscoverySorts(songs), ['newest', 'oldest', 'likes', 'title']);
  const ids = mode => discovery.sortDiscoveryItems(songs, mode, 'en-US').map(song => song.id);
  assert.equal(discovery.defaultDiscoverySort, 'newest');
  assert.deepEqual(ids(discovery.defaultDiscoverySort), ['2', '10', '3']);
  assert.deepEqual(ids('oldest'), ['10', '2', '3']);
  assert.deepEqual(ids('likes'), ['2', '10', '3']);
  assert.deepEqual(ids('title'), ['2', '3', '10']);
  assert.deepEqual(songs.map(song => song.id), ['3', '10', '2']);
});

test('Newest first stays selected for undated catalogs and keeps their source order', () => {
  const songs = [
    discovery.discoveryItem({ id: 'b', title: 'B', details: [{ label: 'Uploaded', value: 'unknown' }] }),
    discovery.discoveryItem({ id: 'a', title: 'A' }),
  ];
  for (const items of [[], songs]) {
    assert.deepEqual(discovery.availableDiscoverySorts(items), ['newest', 'title']);
    assert.deepEqual(discovery.sortDiscoveryItems(items, discovery.defaultDiscoverySort, 'en-US'), items);
  }
});

test('Discover reserves the source row before the directory arrives and keeps it while loading songs', () => {
  const view = readFileSync(new URL('../src/renderer/lib/views/OnlineMidiView.svelte', import.meta.url), 'utf8');
  const row = elementByClass(view, 'source-count');
  assert.match(view, /<\/h1>\s*<p class="source-count">/);
  assert.match(view, /\.source-count\s*\{[^}]*min-height:\s*1lh/);
  assert.match(view, /sourcesLoading = \$derived\(loading && !sources\.length\)/);
  assert.match(row, /<SkeletonText loading=\{sourcesLoading\}[^>]*>[\s\S]*discover\.activeSources[\s\S]*<\/SkeletonText>/);
  assert.match(row, /\{#if !sourcesLoading && attentionCount > 0\}/);
});

test('Discover counts enabled sources with failed, stale or unavailable catalogs once each', () => {
  const sources = [
    { id: 'a', endpoints: { search: '/search' } },
    { id: 'b', endpoints: { search: '/search' } },
    { id: 'browse-only', endpoints: { browse: '/browse' } },
  ];
  const installed = sources.map(({ id }) => ({ id, enabled: true }));
  installed.push({ id: 'disabled', enabled: false });
  const feeds = createDiscoveryFeeds(sources, 'query');
  const pending = new Set(['disabled']);
  const count = () => countSourcesNeedingAttention(installed, sources, feeds, pending);
  assert.equal(count(), 0);
  pending.add('a');
  assert.equal(count(), 1);
  pending.delete('a');
  assert.equal(count(), 0);
  feeds[0].error = 'Offline';
  pending.add('a');
  assert.equal(count(), 1);
  feeds[0].stale = feeds[1].stale = true;
  assert.equal(count(), 2);
  installed.push({ id: 'missing', enabled: true });
  assert.equal(count(), 3);
  pending.delete('a');
  assert.equal(countSourcesNeedingAttention(installed, sources, createDiscoveryFeeds(sources, 'query'), pending), 1);
});

test('Discover interleaves sources with colliding song IDs and independent cursors', () => {
  const sources = [
    { id: 'a', endpoints: { browse: '/browse', search: '/search' } },
    { id: 'b', endpoints: { browse: '/browse' } },
  ];
  const [a, b] = createDiscoveryFeeds(sources, '');
  const song = (id, title) => discovery.discoveryItem({ id, title });
  appendDiscoveryPage(b, { items: [song('1', 'Bravo')], nextCursor: 'next' });
  appendDiscoveryPage(a, { items: [song('1', 'Alpha'), song('2', 'Another')], nextCursor: 'next' });
  appendDiscoveryPage(a, { items: [song('1', 'Updated Alpha')], nextCursor: 'next' });

  assert.equal(a.cursor, null);
  assert.equal(b.cursor, 'next');
  appendDiscoveryPage(b, { items: [song('2', 'Encore')], nextCursor: null, stale: true });
  assert.equal(b.stale, true);
  assert.equal(a.stale, false);

  const pool = interleaveSources([a.items, b.items]);
  assert.deepEqual(pool.map(item => item.title), ['Updated Alpha', 'Bravo', 'Another', 'Encore']);
  assert.equal(new Set(pool.map(item => item.key)).size, 4);
  assert.deepEqual(discovery.sortDiscoveryItems(pool, 'title', 'en-US').map(item => item.source.id), ['a', 'b', 'b', 'a']);
  assert.deepEqual(createDiscoveryFeeds(sources, 'query').map(feed => feed.source.id), ['a']);
  appendDiscoveryPage(b, { items: [], nextCursor: null, endpoints: { browse: '/browse', search: '/v2/search', preview: '/v2/preview/{id}' } });
  assert.deepEqual(createDiscoveryFeeds(sources, 'query').map(feed => feed.source.id), ['a', 'b']);
  assert.equal(b.items[0].source.endpoints.preview, '/v2/preview/{id}');
});

test('Discover refreshes stale pages in place without losing later results or advancing their cursor', () => {
  const [feed] = createDiscoveryFeeds([{ id: 'music', endpoints: { browse: '/browse' } }], '');
  const page = (title, nextCursor, stale = false) => ({
    items: [discovery.discoveryItem({ id: title, title })], nextCursor, stale,
  });
  appendDiscoveryPage(feed, page('Cached', 'second', true));
  appendDiscoveryPage(feed, page('Second', 'third'));
  appendDiscoveryPage(feed, page('Old third', 'fourth', true));
  const cached = feed.items;
  assert.equal(staleDiscoveryCursor(feed), null);
  appendDiscoveryPage(feed, page('Cached', 'second', true), null);
  assert.equal(feed.items, cached);
  appendDiscoveryPage(feed, page('First', 'second'), null);
  assert.deepEqual(feed.items.map(item => item.title), ['First', 'Second', 'Old third']);
  assert.equal(feed.items[1], cached[1]);
  assert.equal(feed.cursor, 'fourth');
  assert.equal(feed.stale, true);
  assert.equal(staleDiscoveryCursor(feed), 'third');
  appendDiscoveryPage(feed, page('Third', 'next'), 'third');
  assert.equal(feed.cursor, 'next');
  assert.equal(feed.stale, false);
  assert.equal(staleDiscoveryCursor(feed), undefined);
  assert.deepEqual(feed.items.map(item => item.title), ['First', 'Second', 'Third']);
  appendDiscoveryPage(feed, page('Fourth', 'second'));
  assert.equal(feed.cursor, null);
});

test('Discover groups exact MIDI hashes in priority order and preserves each source’s controls and details', () => {
  const sources = ['first', 'second', 'third'].map(id => ({ id, endpoints: { browse: '/browse' } }));
  const feeds = createDiscoveryFeeds(sources, '');
  const hash = 'ab'.repeat(32);
  for (const [i, feed] of feeds.entries()) {
    appendDiscoveryPage(feed, discovery.discoveryPage({ items: [
      { id: 'different-' + i, title: feed.source.id, album: 'Album ' + i, canPreview: i === 2,
        ...(i === 0 ? { sha256: hash.toUpperCase() } : { fileHash: hash }) },
      { id: 'same', title: 'No reliable hash', fileHash: 'invalid' },
    ] }));
  }
  const groups = groupDiscoverySongs(interleaveSources(feeds.reverse().map(feed => feed.items)), sources);
  assert.equal(groups.length, 4);
  assert.deepEqual(groups[0].variants.map(v => v.source.id), ['first', 'second', 'third']);
  assert.equal(groups[0].title, 'first');
  assert.equal(groups[0].variants[2].canPreview, true);
  assert.equal(groups[0].variants[2].details[0].value, 'Album 2');
  assert.equal(groupDiscoverySongs(groups[0].variants, sources.reverse())[0].title, 'third');
});

test('Discover grouping skips metadata until needed and sorting sees updated sidebar details', () => {
  const source = { id: 'a', endpoints: { browse: '/browse' } };
  const [feed] = createDiscoveryFeeds([source], '');
  appendDiscoveryPage(feed, { items: ['A', 'B'].map(id => discovery.discoveryItem({ id, title: id })), nextCursor: null });
  let reads = 0;
  const song = feed.items[0];
  const observed = new Proxy(song, {
    get(target, key) {
      if (key === 'title' || key === 'details') reads++;
      return target[key];
    },
  });
  const groups = groupDiscoverySongs([observed, feed.items[1]], [source]);
  assert.equal(reads, 0);
  assert.deepEqual(discovery.availableDiscoverySorts(groups), ['newest', 'title']);
  song.title = 'Updated title';
  song.details = [{ label: 'Likes', value: '42' }];
  assert.deepEqual(discovery.availableDiscoverySorts(groups), ['newest', 'likes', 'title']);
  assert.equal(discovery.sortDiscoveryItems(groups, 'title', 'en-US')[1].title, song.title);
  assert.equal(discovery.sortDiscoveryItems(groups, 'likes', 'en-US')[0].variants[0].id, 'A');
});

let harnessId = 0;

async function nativeHarness({ openDialog } = {}) {
  const calls = [];
  const mocks = {
    '@tauri-apps/plugin-dialog': { open: openDialog },
    '@tauri-apps/api/core': { convertFileSrc: path => `asset://localhost/${encodeURIComponent(path)}` },
    '$shared/types/onlineMidi.js': discovery,
    '../../../shared/defaults/settings.js': sharedDefaults,
    '../infrastructure/logger.js': { logger: {} },
    '../infrastructure/telemetry.js': { telemetry: {} },
    '../utils/musicConstants.js': { getMarkerNoteDisplay },
    './mappers.js': { songRecordToMidiFile: song => song },
    './runtime.js': {
      invokeTauri: async (_scope, command, args) => {
        calls.push([command, args]);
        if (command === 'get_library_songs') return [{ id: 'new-song' }];
        if (command === 'get_library_snapshot') return {
          songs: [{ id: 'a' }], fileIssues: [{ path: 'missing.mid', kind: 'missing' }],
        };
        if (command === 'discovery_catalog') return { data: { items: [], nextCursor: null }, stale: false };
        return true;
      },
      isTauriEnvironment: true,
    },
  };
  const key = `__nativeLibraryHarness${++harnessId}`;
  globalThis[key] = mocks;
  const source = `const modules = globalThis.${key};\n` + stripTypeScriptTypes(readFileSync(new URL('../src/renderer/lib/backend/nativeApi.ts', import.meta.url), 'utf8'))
    .replaceAll("await import('@tauri-apps/plugin-dialog')", "modules['@tauri-apps/plugin-dialog']")
    .replaceAll("await import('@tauri-apps/api/core')", "modules['@tauri-apps/api/core']")
    .replace(/^import \{([\s\S]*?)\} from '([^']+)';/gm,
      (_, names, path) => `const {${names}} = modules[${JSON.stringify(path)}];`);
  const { createAppApi } = await import(`data:text/javascript;base64,${Buffer.from(source).toString('base64')}`);
  delete globalThis[key];
  return { api: createAppApi(), calls };
}

test('opening audio creates only linked drafts until the user requests conversion', async () => {
  const paths = ['C:/Piano.opus', 'D:/Concert.webm'];
  const selections = [null, paths[0], paths];
  const { api, calls } = await nativeHarness({ openDialog: async options => {
    assert.equal(options.multiple, true);
    assert.deepEqual(options.filters, [{ name: 'Open Audio', extensions: AUDIO_EXTENSIONS }]);
    return selections.shift();
  } });
  const pick = () => api.converter.openAudio('Open Audio', AUDIO_EXTENSIONS);
  assert.deepEqual(await pick(), []);
  assert.deepEqual(await pick(), [paths[0]]);
  await api.converter.importAudio(await pick());
  assert.deepEqual(calls, [['converter_import', { paths }]]);
  const preview = { action: 'play', startUs: 150000, volume: 0.8 };
  await api.converter.preview('draft', preview);
  await api.converter.preview('draft', { action: 'stop' });
  const request = {
    action: 'downloadAndConvert', modelId: 'medium', draftId: 'draft',
    sha256: 'ac'.repeat(32), instruments: ['piano', 'drums'],
  };
  const selection = { modelId: request.modelId, sha256: request.sha256 };
  await api.converter.prepare(selection);
  await api.converter.visibility(true);
  await api.converter.prepare(selection, {});
  await api.converter.prepare(selection, { draftId: 'draft', versionId: 'original' });
  await api.converter.prepare(null);
  await api.converter.execute(request);
  await api.converter.cancel('attempt');
  assert.deepEqual(calls.slice(1), [
    ['converter_preview', { draftId: 'draft', request: preview }],
    ['converter_preview', { draftId: 'draft', request: { action: 'stop' } }],
    ['converter_prepare', { selection }],
    ['converter_visibility', { visible: true }],
    ['converter_prepare', { selection, opening: {} }],
    ['converter_prepare', { selection, opening: { draftId: 'draft', versionId: 'original' } }],
    ['converter_prepare', { selection: null }],
    ['converter_execute', { request }],
    ['converter_cancel', { attempt: 'attempt' }],
  ]);
});

test('Converter sends version-scoped playback, review and save actions through its own native API', async () => {
  const { api, calls } = await nativeHarness();
  const controls = [{ save: true, volume: 0, muted: true, solo: false }];
  const mix = { midiPercent: 50, levels: [0] };
  const play = { action: 'play', startUs: 220000, volume: 0.5, versionId: 'v1', mix, midiOnly: false };
  const save = { action: 'save', draftId: 'd', versionId: 'v1', destination: 'songs',
    partIds: ['v1-0'], allowSharing: false, title: 'Export MIDI' };
  await api.converter.preview('d', play);
  await api.converter.preview('d', { action: 'mix', mix });
  await api.converter.notes('d', 'v1', 4);
  await api.converter.midiPeaks('d', 'v1', 2, [0]);
  await api.converter.midiPeaks('d', 'v1', 3, [1], 0);
  await api.converter.review('d', 'v1', controls);
  await api.converter.save(save);
  await api.converter.save({ action: 'resolve', token: 'pending', keepBoth: true });
  await api.converter.combine('d', ['v1-0', 'v2-1']);
  await api.converter.releaseScore('v1');
  await api.converter.renameVersion('d', 'v1', 'Piano take');
  await api.converter.removeVersion('d', 'v1');
  assert.deepEqual(calls, [
    ['converter_preview', { draftId: 'd', request: play }],
    ['converter_preview', { draftId: 'd', request: { action: 'mix', mix } }],
    ['converter_notes', { draftId: 'd', versionId: 'v1', after: 4 }],
    ['converter_midi_peaks', { draftId: 'd', versionId: 'v1', tile: 2, levels: [0] }],
    ['converter_midi_peaks', { draftId: 'd', versionId: 'v1', tile: 3, levels: [1], unseenGain: 0 }],
    ['converter_review', { draftId: 'd', versionId: 'v1', controls }],
    ['converter_save', { request: save }],
    ['converter_save', { request: { action: 'resolve', token: 'pending', keepBoth: true } }],
    ['converter_combine', { draftId: 'd', partIds: ['v1-0', 'v2-1'] }],
    ['converter_release_score', { versionId: 'v1' }],
    ['converter_rename_version', { draftId: 'd', versionId: 'v1', name: 'Piano take' }],
    ['converter_remove_version', { draftId: 'd', versionId: 'v1' }],
  ]);
});

test('Combine auditions and waveform tiles share source order while mix updates only send gains', async () => {
  const { api, calls } = await nativeHarness();
  const extraVersionIds = ['v3', 'v1'];
  const levels = [1, 0, 0.25, 1];
  const mix = { midiPercent: 75, levels };
  await api.converter.preview('d', { action: 'play', startUs: 88000, volume: 0.8, versionId: 'v2', extraVersionIds, mix });
  await api.converter.midiPeaks('d', 'v2', 4, levels, undefined, extraVersionIds);
  await api.converter.preview('d', { action: 'mix', mix });
  await api.converter.midiPeaks('d', 'v2', 5, [1], undefined, []);
  assert.deepEqual(calls, [
    ['converter_preview', { draftId: 'd', request: {
      action: 'play', startUs: 88000, volume: 0.8, versionId: 'v2', extraVersionIds: ['v3', 'v1'], mix,
    } }],
    ['converter_midi_peaks', { draftId: 'd', versionId: 'v2', tile: 4, levels, extraVersionIds: ['v3', 'v1'] }],
    ['converter_preview', { draftId: 'd', request: { action: 'mix', mix } }],
    ['converter_midi_peaks', { draftId: 'd', versionId: 'v2', tile: 5, levels: [1] }],
  ]);
});

test('the cover picker previews one local image without saving and treats cancellation as no change', async () => {
  const path = 'C:/Pictures/Album Art/cover #1.jpg';
  const selections = [path, null];
  const { api, calls } = await nativeHarness({ openDialog: async options => {
    assert.equal(options.multiple, false);
    assert.deepEqual(options.filters[0].extensions, ['png', 'jpg', 'jpeg', 'webp', 'gif']);
    return selections.shift();
  } });
  assert.deepEqual(await api.songs.chooseSongCover('Choose cover'), {
    path, url: 'asset://localhost/C%3A%2FPictures%2FAlbum%20Art%2Fcover%20%231.jpg',
  });
  assert.equal(await api.songs.chooseSongCover('Change cover'), null);
  assert.deepEqual(calls, []);
});

test('saving a song strips legacy label offsets while preserving numeric marker metadata', async () => {
  const { api, calls } = await nativeHarness();
  await api.songs.saveSong({ id: 'song', keyOffset: 0, baseKeyOffset: 0, transposeMode: 'Smart',
    tracks: [], keyMarkers: [{ timeMs: 183013, keyOffset: -26, transpose: 2, label: 'A♯0 (-26)' }],
  }, { kind: 'instrument', gameId: 'a', instrumentId: 'lyre' });
  assert.deepEqual(JSON.parse(calls[0][1].settings.keyChanges), [
    { TimeMs: 183013, KeyOffset: -26, Transpose: 2, Label: 'A♯0' },
  ]);
});

test('song serialization preserves merge settings and note processing reaches the native command', async () => {
  const { api, calls } = await nativeHarness();
  await api.songs.saveSong({ id: 'song', keyOffset: 0, baseKeyOffset: 0, transposeMode: 'Smart',
    tracks: [], mergeNotes: true, mergeToleranceMs: 175, chordDetectionMilliseconds: 65,
  }, { kind: 'instrument', gameId: 'a', instrumentId: 'lyre' });
  assert.equal(calls[0][1].settings.mergeNotes, true);
  assert.equal(calls[0][1].settings.mergeMilliseconds, 175);
  assert.equal(calls[0][1].settings.chordDetectionMilliseconds, 65);
  await api.playback.setNoteProcessing(true, 175, 65);
  assert.deepEqual(calls.at(-1), ['set_note_processing', {
    mergeNotes: true, mergeToleranceMs: 175, chordDetectionMilliseconds: 65,
  }]);
});

test('one native request loads the current instrument’s songs and file issues together', async () => {
  const { api, calls } = await nativeHarness();
  const context = { gameId: 'game-a', instrumentId: 'lyre' };
  api.songs.setSettingsContext(context);
  const snapshot = await api.songs.getSnapshot();
  assert.deepEqual(calls, [['get_library_snapshot', { context }]]);
  assert.deepEqual(snapshot.songs, [{ id: 'a' }]);
  assert.deepEqual(snapshot.fileIssues, [{ path: 'missing.mid', kind: 'missing' }]);
});

test('manual refresh scans the folder before reading songs, even with auto scan disabled', async () => {
  const { api, calls } = await nativeHarness();
  const songs = await api.songs.scanFolder('C:/MIDIs');
  assert.deepEqual(calls, [
    ['scan_library_folder', { folderPath: 'C:/MIDIs' }],
    ['get_library_songs', { context: null }],
  ]);
  assert.deepEqual(songs, [{ id: 'new-song' }]);
});

test('a scan followed by library initialization skips the redundant song list request', async () => {
  const { api, calls } = await nativeHarness();
  await api.songs.scanFolder('C:/MIDIs', { includeSongs: false });
  assert.deepEqual(calls, [['scan_library_folder', { folderPath: 'C:/MIDIs' }]]);
});

test('refresh with an unset folder reports the problem instead of returning cached songs', async () => {
  const { api, calls } = await nativeHarness();
  for (const folder of [undefined, '', '   ']) {
    await assert.rejects(api.songs.scanFolder(folder), /Choose a MIDI library folder in Settings/);
  }
  assert.deepEqual(calls, []);
  await api.songs.watchFolder(null);
  assert.deepEqual(calls, [['watch_library_folder', { folderPath: null }]]);
});

test('failed refresh reaches the caller and resets scanning state without replacing the library', async () => {
  const failure = new Error('Folder cannot be read');
  const key = `__libraryHarness${++harnessId}`;
  globalThis[key] = { ...sharedDefaults, api: { songs: { scanFolder: async () => { throw failure; } } }, isTauri: false };
  const source = stripTypeScriptTypes(readFileSync(new URL('../src/renderer/lib/state/libraryStore.svelte.ts', import.meta.url), 'utf8'))
    .replace("import { DEFAULT_UI_PREFERENCES } from '../../../shared/defaults/settings.js';", `const { DEFAULT_UI_PREFERENCES } = globalThis.${key};`)
    .replace("import { api, isTauri } from '../backend/index.js';", `const { api, isTauri } = globalThis.${key};`)
    .replace("import { notificationCenter } from '../ui/notificationCenter.svelte';", 'const notificationCenter = {};')
    .replace("import { t } from '../i18n';", 'const t = key => key;');
  const compiled = compileModule(source, { filename: 'libraryStore.svelte.js', generate: 'client' }).js.code
    .replace("'svelte/internal/client'", JSON.stringify(import.meta.resolve('svelte/internal/client')));
  const { libraryStore } = await import(`data:text/javascript;base64,${Buffer.from(compiled).toString('base64')}`);
  delete globalThis[key];
  libraryStore.songs = [{ id: 'existing' }];
  const originalError = console.error;
  try {
    console.error = () => {};
    await assert.rejects(libraryStore.scanFolder('C:/MIDIs'), error => error === failure);
  } finally {
    console.error = originalError;
  }
  assert.equal(libraryStore.isScanning, false);
  assert.equal(libraryStore.songs[0].id, 'existing');
});

async function storeHarness() {
  let songs = [{ id: 'a', title: 'Song A' }, { id: 'b', title: 'Song B' }];
  let issues = [];
  const calls = [];
  const toasts = [];
  const api = {
    songs: {
      getSnapshot: async () => ({ songs, fileIssues: issues }),
      excludeSongs: async ids => {
        calls.push(['exclude', ids]);
        for (const song of songs.filter(song => ids.includes(song.id))) {
          issues.push({ kind: 'excluded', path: `${song.id}.mid`, title: song.title });
        }
        songs = songs.filter(song => !ids.includes(song.id));
        return true;
      },
      resolveFileIssue: async (path, action) => {
        calls.push(['resolve', path, action]);
        issues = issues.filter(issue => issue.path !== path);
        if (action === 'restore') songs = [...songs, { id: path.slice(0, 1), title: 'Restored' }];
        return true;
      },
    },
    playlists: { getPlaylists: async () => [], getPlaylistSongs: async () => [] },
  };
  const key = `__libraryStoreHarness${++harnessId}`;
  globalThis[key] = {
    '$shared/types/onlineMidi.js': discovery,
    '../../../shared/defaults/settings.js': sharedDefaults,
    '../backend/index.js': { api, isTauri: false },
    '../ui/notificationCenter.svelte': { notificationCenter: {
      success: (...args) => toasts.push(['success', ...args]),
      warning: (...args) => toasts.push(['warning', ...args]),
    } },
    '../i18n': { t: (key, params) => `${key}:${JSON.stringify(params ?? {})}` },
  };
  const source = stripTypeScriptTypes(readFileSync(new URL('../src/renderer/lib/state/libraryStore.svelte.ts', import.meta.url), 'utf8'))
    .replace(/^import \{([^}]+)\} from '([^']+)';/gm,
      (_, names, path) => `const {${names}} = globalThis.${key}[${JSON.stringify(path)}];`);
  const compiled = compileModule(source, { filename: 'libraryStore.svelte.js', generate: 'client' }).js.code
    .replace("'svelte/internal/client'", JSON.stringify(import.meta.resolve('svelte/internal/client')));
  const {
    libraryStore: store,
    ALL_SONGS_PLAYLIST_ID,
    LIKED_SONGS_PLAYLIST_ID,
    isBuiltInPlaylist,
  } = await import(`data:text/javascript;base64,${Buffer.from(compiled).toString('base64')}`);
  delete globalThis[key];
  return { store, ALL_SONGS_PLAYLIST_ID, LIKED_SONGS_PLAYLIST_ID, isBuiltInPlaylist, api, calls, toasts };
}

test('All Songs follows the live accent without recoloring saved playlists', async () => {
  const h = await storeHarness();
  const saved = [
    { id: h.LIKED_SONGS_PLAYLIST_ID, title: 'Liked Songs', gradient: 'linear-gradient(purple, blue)', bannerColor: 'purple' },
    { id: 'custom', title: 'Custom', gradient: 'linear-gradient(#1DB954, #0d9488)', bannerColor: 'rgba(29, 185, 84, 0.45)' },
  ];
  h.api.playlists.getPlaylists = async () => saved;
  await h.store.init();

  const [allSongs, ...others] = h.store.playlists;
  assert.equal(allSongs.id, h.ALL_SONGS_PLAYLIST_ID);
  assert.match(allSongs.gradient, /^linear-gradient\(135deg, var\(--accent\).*var\(--accent-gradient-end\)/);
  assert.match(allSongs.bannerColor, /var\(--accent\)/);
  assert.equal(others.length, saved.length);
  for (const [i, playlist] of others.entries()) {
    assert.equal(playlist.gradient, saved[i].gradient);
    assert.equal(playlist.bannerColor, saved[i].bannerColor);
  }
});

test('library changes show batched add/remove toasts and quiet scans show none', async () => {
  const h = await storeHarness();
  await h.store.init();
  assert.equal(h.toasts.length, 0, 'Loading the existing library is quiet');
  h.store.notifyChanges({ addedFiles: ['One', 'Two'], removedFiles: ['Missing'] });
  assert.equal(h.toasts.length, 2);
  assert.equal(h.toasts[0][0], 'success');
  assert.match(h.toasts[0][2], /"count":2/);
  assert.equal(h.toasts[1][0], 'warning');
  assert.match(h.toasts[1][2], /Missing/);
  h.store.notifyChanges({ addedFiles: [], removedFiles: [] });
  assert.equal(h.toasts.length, 2);
  h.store.notifyChanges({ addedFiles: [], removedFiles: [], newConflicts: 2 });
  assert.equal(h.toasts.length, 3);
  assert.match(h.toasts[2][2], /"count":2/);
});

test('deleting library selection exposes file conflicts and restoring clears the warning', async () => {
  const h = await storeHarness();
  const unavailable = [];
  h.store.onSongsUnavailable = async ids => unavailable.push(ids);
  await h.store.init();
  assert.equal(h.store.hasFileIssues, false);
  await h.store.deleteSongs(['a', 'a']);
  assert.deepEqual(h.calls[0], ['exclude', ['a']]);
  assert.deepEqual([...h.store.songs].map(song => song.id), ['b']);
  assert.equal(h.store.hasFileIssues, true);
  assert.equal(h.store.fileIssues[0].kind, 'excluded');
  assert.deepEqual(unavailable, [['a']]);
  await h.store.resolveFileIssue('a.mid', 'restore');
  assert.equal(h.store.hasFileIssues, false);
  assert.equal(h.store.songs.length, 2);
});

test('native file conflict actions keep disk deletion separate from library removal', async () => {
  const { api, calls } = await nativeHarness();
  await api.songs.excludeSongs(['a', 'b']);
  await api.songs.getFileIssues();
  await api.songs.resolveFileIssue('a.mid', 'restore');
  await api.songs.resolveFileIssue('a.mid', 'deleteFile');
  assert.deepEqual(calls, [
    ['exclude_library_songs', { ids: ['a', 'b'] }],
    ['get_library_file_issues', undefined],
    ['resolve_library_file_issue', { path: 'a.mid', action: 'restore' }],
    ['resolve_library_file_issue', { path: 'a.mid', action: 'deleteFile' }],
  ]);
});

test('library and queue writes pass their own positions to the correct native commands', async () => {
  const { api, calls } = await nativeHarness();
  await api.songs.reorderLibrary(['b', 'a']);
  await api.queue.setQueue(['a', 'b'], ['b', 'a']);
  await api.queue.setQueue(['a', 'b'], [], true);
  assert.deepEqual(calls, [
    ['reorder_library', { songIds: ['b', 'a'] }],
    ['set_queue', { songIds: ['a', 'b'], shuffledSongIds: ['b', 'a'], shuffleOnly: false }],
    ['set_queue', { songIds: ['a', 'b'], shuffledSongIds: [], shuffleOnly: true }],
  ]);
});

test('library reorder reloads database ranks only after successful persistence', async () => {
  const h = await storeHarness();
  let ranked = false;
  h.api.songs.getSnapshot = async () => ({
    songs: [{ id: 'a', sortOrder: ranked ? 1 : null }, { id: 'b', sortOrder: ranked ? 0 : null }], fileIssues: [],
  });
  h.api.songs.reorderLibrary = async ids => {
    assert.deepEqual(ids, ['b', 'a']);
    ranked = true;
    return true;
  };
  await h.store.init();
  await h.store.reorderLibrary(['b', 'a']);
  assert.deepEqual(h.store.songs.map(song => song.sortOrder), [1, 0]);
  h.api.songs.reorderLibrary = async () => false;
  await assert.rejects(h.store.reorderLibrary(['a', 'b']), /could not be saved/);
  assert.deepEqual(h.store.songs.map(song => song.sortOrder), [1, 0]);
});

test('playlist ordering goes through the playlist API and refreshes its stored membership order', async () => {
  const h = await storeHarness();
  const currentSongs = [{ id: 'a', title: 'A' }, { id: 'b', title: 'B' }];
  let playlistSongs = [...currentSongs];
  h.api.playlists.getPlaylists = async () => [{ id: 'liked-songs', title: 'Liked Songs' }];
  h.api.playlists.getPlaylistSongs = async () => playlistSongs;
  h.api.playlists.reorderPlaylist = async (playlistId, ids) => {
    h.calls.push(['reorder-playlist', playlistId, ids]);
    playlistSongs = ids.map(id => currentSongs.find(song => song.id === id));
    return true;
  };
  await h.store.init();
  await h.store.reorderPlaylist('liked-songs', ['b', 'a']);
  assert.deepEqual(h.calls, [['reorder-playlist', 'liked-songs', ['b', 'a']]]);
  assert.deepEqual(h.store.songsByPlaylist['liked-songs'].map(song => song.id), ['b', 'a']);
  h.api.playlists.reorderPlaylist = async () => false;
  await assert.rejects(h.store.reorderPlaylist('liked-songs', ['a', 'b']), /could not be saved/);
  assert.deepEqual(h.store.songsByPlaylist['liked-songs'].map(song => song.id), ['b', 'a']);
});

test('Liked Songs batch helpers deduplicate, skip duplicates, preserve order, and report failures', async () => {
  const h = await storeHarness();
  const catalog = [{ id: 'a', title: 'Song A' }, { id: 'b', title: 'Song B' }, { id: 'c', title: 'Song C' }];
  let liked = [catalog[0]];
  let reloadCount = 0;

  h.api.songs.getSnapshot = async () => ({ songs: catalog, fileIssues: [] });
  h.api.playlists.getPlaylists = async () => [{ id: 'liked-songs', title: 'Liked Songs' }];
  h.api.playlists.getPlaylistSongs = async (playlistId) => {
    reloadCount++;
    return playlistId === 'liked-songs' ? [...liked] : [];
  };
  h.api.playlists.addToPlaylist = async (playlistId, songId) => {
    h.calls.push(['add', playlistId, songId]);
    const song = catalog.find(item => item.id === songId);
    if (song && !liked.some(item => item.id === songId)) liked = [...liked, song];
    return true;
  };
  h.api.playlists.removeFromPlaylist = async (playlistId, songId) => {
    h.calls.push(['remove', playlistId, songId]);
    liked = liked.filter(item => item.id !== songId);
    return true;
  };

  await h.store.init();
  reloadCount = 0;
  assert.equal(h.LIKED_SONGS_PLAYLIST_ID, 'liked-songs');
  assert.equal(h.store.isSongLiked('a'), true);
  assert.equal(h.store.isSongLiked('b'), false);

  assert.equal(await h.store.addSongsToPlaylist('liked-songs', ['a', 'c', 'b', 'c']), 2);
  assert.deepEqual(h.calls, [['add', 'liked-songs', 'c'], ['add', 'liked-songs', 'b']]);
  assert.equal(reloadCount, 1);
  assert.deepEqual([...h.store.likedSongIds], ['a', 'c', 'b']);
  assert.equal(h.store.isSongLiked('b'), true);

  h.calls.length = 0;
  assert.equal(await h.store.addSongsToPlaylist('liked-songs', ['a', 'b']), 0);
  assert.deepEqual(h.calls, []);
  assert.equal(reloadCount, 1);

  assert.equal(await h.store.removeSongsFromPlaylist('liked-songs', ['a', 'missing', 'a']), 1);
  assert.deepEqual(h.calls, [['remove', 'liked-songs', 'a']]);
  assert.equal(reloadCount, 2);
  assert.equal(h.store.isSongLiked('a'), false);
  assert.equal(h.store.isSongLiked('c'), true);

  h.api.playlists.addToPlaylist = async () => false;
  await assert.rejects(h.store.addSongsToPlaylist('liked-songs', ['a']), /could not be added/);

  h.api.playlists.removeFromPlaylist = async () => false;
  await assert.rejects(h.store.removeSongsFromPlaylist('liked-songs', ['c']), /could not be removed/);
});

test('custom playlists can be created, edited, deleted, and built-in playlists are protected', async () => {
  const h = await storeHarness();
  let playlists = [{
    id: 'liked-songs',
    title: 'Liked Songs',
    subtitle: 'Favorite songs',
    icon: 'Heart',
    gradient: 'linear-gradient(135deg, #450af5 0%, #8e8ee5 100%)',
    bannerColor: 'rgba(69, 10, 245, 0.45)',
    songCount: 0,
  }];
  const songsMap = { 'liked-songs': [] };

  h.api.playlists.getPlaylists = async () => playlists.map(p => ({ ...p }));
  h.api.playlists.getPlaylistSongs = async (id) => songsMap[id] ?? [];
  h.api.playlists.createPlaylist = async (title, icon, bannerColor, subtitle, gradient) => {
    h.calls.push(['create-playlist', title, icon, bannerColor, subtitle, gradient]);
    const created = {
      id: 'pl-1',
      title,
      subtitle: subtitle ?? null,
      icon,
      bannerColor,
      gradient,
      songCount: 0,
    };
    playlists.push(created);
    songsMap[created.id] = [];
    return created;
  };
  h.api.playlists.updatePlaylist = async (id, details) => {
    h.calls.push(['update-playlist', id, details]);
    const target = playlists.find(p => p.id === id);
    Object.assign(target, details);
    return { ...target };
  };
  h.api.playlists.deletePlaylist = async (id) => {
    h.calls.push(['delete-playlist', id]);
    playlists = playlists.filter(p => p.id !== id);
    delete songsMap[id];
    return true;
  };

  await h.store.init();
  assert.equal(h.isBuiltInPlaylist(h.ALL_SONGS_PLAYLIST_ID), true);
  assert.equal(h.isBuiltInPlaylist('liked-songs'), true);
  assert.equal(h.isBuiltInPlaylist('pl-1'), false);
  assert.deepEqual([...h.store.customPlaylists], []);

  const created = await h.store.createPlaylist(
    'Practice Mix',
    'Star',
    'rgba(37, 99, 235, 0.45)',
    'Warm-up tracks',
    'linear-gradient(135deg, #2563eb 0%, #06b6d4 100%)'
  );
  assert.equal(created.id, 'pl-1');
  assert.equal(h.store.customPlaylists.length, 1);
  assert.equal(h.store.customPlaylists[0].description, 'Warm-up tracks');
  assert.equal(h.store.customPlaylists[0].isBuiltIn, false);

  await h.store.updatePlaylist('pl-1', { title: 'Concert Prep', subtitle: '', icon: 'Headphones' });
  assert.equal(h.store.customPlaylists[0].title, 'Concert Prep');
  assert.equal(h.store.customPlaylists[0].description, undefined);
  assert.equal(h.store.customPlaylists[0].subtitle, 'Playlist • 0 songs');

  await assert.rejects(h.store.updatePlaylist('songs', { title: 'Nope' }), /Built-in playlists/);
  await assert.rejects(h.store.updatePlaylist('liked-songs', { title: 'Nope' }), /Built-in playlists/);
  await assert.rejects(h.store.deletePlaylist('songs'), /Built-in playlists/);
  await assert.rejects(h.store.deletePlaylist('liked-songs'), /Built-in playlists/);

  h.store.selectedPlaylistId = 'pl-1';
  await h.store.deletePlaylist('pl-1');
  assert.equal(h.store.selectedPlaylistId, 'songs');
  assert.deepEqual([...h.store.customPlaylists], []);
});

test('audio imports accept supported extensions only and never claim MIDI or Guitar Pro', () => {
  const files = ['MP3', 'wav', 'AIFF', 'aif', 'flac', 'OGG', 'oga', 'AAC', 'm4a', 'Opus', 'webm']
    .map(ext => 'C:/Recordings/v1.audio.' + ext);
  assert.deepEqual(filterAudioPaths([...files, null, '', ' ' + files[0] + ' ', 'test.mid', 'test.gp5',
    'clip.webm.exe', 'audio.wav/folder', 'video.mp4', 'not-a-file']), files);
  assert.deepEqual(filterAudioPaths(null), []);
});

test('a mixed drop imports each path once across native and WebView events, in either order', () => {
  const files = ['song.MID', 'riff.gp5', ' song.MID ', 'piano.MP3', 'piano.MP3', 'readme.txt'];
  const expected = { songs: ['song.MID', 'riff.gp5'], audio: ['piano.MP3'] };
  for (const [first, other] of [['webview', 'native'], ['native', 'webview']]) {
    const route = createDropRouter();
    assert.deepEqual(route(files, first, 100), expected);
    assert.deepEqual(route([...files.toReversed(), 'new.opus'], other, 180), { songs: [], audio: ['new.opus'] });
    assert.deepEqual(route(files, first, 200), expected, 'a second real drop must work');
    assert.deepEqual(route(files, first, 220), expected, 'same-listener repeats are intentional');
    assert.deepEqual(route(files, other, 1300), expected, 'an expired event cannot swallow a new drop');
  }
});

test('filterMidiFilePaths filters .mid/.midi and Guitar Pro extensions case-insensitively, ignores unsupported files, and deduplicates', () => {
  assert.deepEqual(
    filterMidiFilePaths([
      'C:\\MIDIs\\One.MID',
      ' C:\\MIDIs\\One.MID ',
      'C:\\MIDIs\\Two.midi',
      'C:\\Tabs\\Three.GP',
      'C:\\Tabs\\Four.gpX',
      'C:\\Tabs\\Five.gp5',
      'C:\\Tabs\\Six.GP4',
      'C:\\Tabs\\Seven.gp3',
      'C:\\MIDIs\\readme.txt',
      'C:\\MIDIs\\cover.png',
      'C:\\MIDIs\\Three.MiDi',
      '',
    ]),
    [
      'C:\\MIDIs\\One.MID',
      'C:\\MIDIs\\Two.midi',
      'C:\\Tabs\\Three.GP',
      'C:\\Tabs\\Four.gpX',
      'C:\\Tabs\\Five.gp5',
      'C:\\Tabs\\Six.GP4',
      'C:\\Tabs\\Seven.gp3',
      'C:\\MIDIs\\Three.MiDi',
    ],
  );
  assert.deepEqual(filterMidiFilePaths([]), []);
  assert.deepEqual(filterMidiFilePaths(null), []);
});

test('the desktop window accepts file drops for song imports', () => {
  const config = JSON.parse(readFileSync(new URL('../src-tauri/tauri.conf.json', import.meta.url), 'utf8'));
  assert.equal(config.app.windows[0].dragDropEnabled, true);
});

test('resolveDropTargetPlaylistId resolves All Songs, Liked Songs, custom playlists, and hovered sidebar targets', () => {
  assert.equal(normalizeTargetPlaylistId('songs'), null);
  assert.equal(normalizeTargetPlaylistId('all-songs'), null);
  assert.equal(normalizeTargetPlaylistId(null), null);
  assert.equal(normalizeTargetPlaylistId('liked-songs'), 'liked-songs');
  assert.equal(normalizeTargetPlaylistId('pl-1'), 'pl-1');

  assert.equal(
    resolveDropTargetPlaylistId({ activeTab: 'songs', selectedPlaylistId: 'songs' }),
    null,
  );
  assert.equal(
    resolveDropTargetPlaylistId({ activeTab: 'songs', selectedPlaylistId: 'liked-songs' }),
    'liked-songs',
  );
  assert.equal(
    resolveDropTargetPlaylistId({ activeTab: 'songs', selectedPlaylistId: 'pl-1' }),
    'pl-1',
  );
  assert.equal(
    resolveDropTargetPlaylistId({ activeTab: 'studio', selectedPlaylistId: 'liked-songs' }),
    null,
  );
  assert.equal(
    resolveDropTargetPlaylistId({
      activeTab: 'studio',
      selectedPlaylistId: 'songs',
      hoveredPlaylistId: 'liked-songs',
    }),
    'liked-songs',
  );
  assert.equal(
    resolveDropTargetPlaylistId({
      activeTab: 'songs',
      selectedPlaylistId: 'pl-1',
      hoveredPlaylistId: 'songs',
    }),
    null,
  );
});

test('libraryStore.importFiles adds imported songs to both All Songs and the target playlist (including Liked Songs)', async () => {
  const h = await storeHarness();
  let allSongs = [{ id: 'existing', title: 'Existing' }];
  const playlistSongsMap = {
    'liked-songs': [],
    'pl-custom': [],
  };

  h.api.songs.getSnapshot = async () => ({ songs: allSongs.map(song => ({ ...song })), fileIssues: [] });
  h.api.playlists.getPlaylists = async () => [
    { id: 'liked-songs', title: 'Liked Songs', songCount: playlistSongsMap['liked-songs'].length },
    { id: 'pl-custom', title: 'Custom Mix', songCount: playlistSongsMap['pl-custom'].length },
  ];
  h.api.playlists.getPlaylistSongs = async (id) => (playlistSongsMap[id] ?? []).map(song => ({ ...song }));
  h.api.playlists.addToPlaylist = async (playlistId, songId) => {
    h.calls.push(['add', playlistId, songId]);
    const song = allSongs.find(item => item.id === songId);
    if (song && !playlistSongsMap[playlistId].some(item => item.id === songId)) {
      playlistSongsMap[playlistId].push(song);
    }
    return true;
  };
  h.api.songs.importFiles = async (paths = []) => {
    h.calls.push(['import', paths]);
    const created = paths.map((p, idx) => ({ id: `imp-${h.calls.length}-${idx}`, title: p }));
    allSongs = [...allSongs, ...created];
    return created;
  };

  await h.store.init();

  await h.store.importFiles(['C:\\all.mid'], 'songs');
  assert.deepEqual(h.calls, [['import', ['C:\\all.mid']]]);
  assert.equal(h.store.songs.some(song => song.title === 'C:\\all.mid'), true);

  h.calls.length = 0;
  const likedImported = await h.store.importFiles(['C:\\liked1.mid', 'C:\\liked2.midi'], 'liked-songs');
  assert.equal(likedImported.length, 2);
  assert.deepEqual(h.calls, [
    ['import', ['C:\\liked1.mid', 'C:\\liked2.midi']],
    ['add', 'liked-songs', likedImported[0].id],
    ['add', 'liked-songs', likedImported[1].id],
  ]);
  assert.equal(h.store.songs.some(song => song.id === likedImported[0].id), true);
  assert.equal(h.store.songsByPlaylist['liked-songs'].some(song => song.id === likedImported[0].id), true);
  assert.equal(h.store.songsByPlaylist['liked-songs'].some(song => song.id === likedImported[1].id), true);

  h.calls.length = 0;
  const customImported = await h.store.importFiles(['C:\\custom.mid'], 'pl-custom');
  assert.equal(customImported.length, 1);
  assert.deepEqual(h.calls, [
    ['import', ['C:\\custom.mid']],
    ['add', 'pl-custom', customImported[0].id],
  ]);
  assert.equal(h.store.songs.some(song => song.id === customImported[0].id), true);
  assert.equal(h.store.songsByPlaylist['pl-custom'].some(song => song.id === customImported[0].id), true);
});

test('formatBpm safely handles valid, null, undefined, and non-finite BPM values', () => {
  assert.equal(formatBpm(120), '120');
  assert.equal(formatBpm(128.5714), '128.57');
  assert.equal(formatBpm(95.4), '95.4');

  assert.equal(formatBpm(null), '');
  assert.equal(formatBpm(undefined), '');
  assert.equal(formatBpm(Number.NaN), '');
  assert.equal(formatBpm(Number.POSITIVE_INFINITY), '');
  assert.equal(formatBpm(Number.NEGATIVE_INFINITY), '');
});

test('playlist gradients use the Settings swatch with an independent cutout check for each color', () => {
  const dialog = readFileSync(new URL('../src/renderer/lib/components/Dialogs/PlaylistDialog.svelte', import.meta.url), 'utf8');
  const palette = readFileSync(new URL('../src/renderer/lib/components/Settings/AccentPalette.svelte', import.meta.url), 'utf8');
  const swatch = readFileSync(new URL('../src/renderer/lib/components/Common/ColorSwatch.svelte', import.meta.url), 'utf8');
  assert.match(dialog, /<ColorSwatch\b[^>]*role="radio"[^>]*color=\{theme\.gradient\}[^>]*selected=\{selectedTheme\.id === theme\.id\}/);
  assert.match(palette, /<ColorSwatch\b[^>]*color=\{color\.value\}/);
  assert.match(swatch, /\$props\.id\(\)/);
  assert.match(swatch, /style:mask="url\(#\{id\}-check\)"/);
  assert.match(swatch, /background:\s*var\(--swatch\) border-box no-repeat/);
});

test('playlist artwork mounts in its selected state without triggering icon morphs', () => {
  const dialog = readFileSync(new URL('../src/renderer/lib/components/Dialogs/PlaylistDialog.svelte', import.meta.url), 'utf8');
  assert.match(dialog, /\{#key selectedIcon\}\s*<FluentIcon name=\{selectedIcon\}/);
  assert.match(dialog, /\{#key active\}\s*<FluentIcon [^>]*filled=\{active\}/);
  assert.doesNotMatch(dialog, /\.icon-choice\s*\{[^}]*transition:/);
});

test('sidebar and both playlist transition layers scale cover icons without clipping their edges', () => {
  const drawer = readFileSync(new URL('../src/renderer/lib/components/Layout/NavigationDrawer.svelte', import.meta.url), 'utf8');
  const view = readFileSync(new URL('../src/renderer/lib/views/SongsView.svelte', import.meta.url), 'utf8');
  const styles = readFileSync(new URL('../src/renderer/app.css', import.meta.url), 'utf8');
  assert.match(styles, /\.playlist-cover-icon\s*\{[^}]*overflow:\s*visible/);
  for (const [source, layer] of [[drawer, 'compressed-thumb'], [drawer, 'card-thumb'],
    [view, 'hero-artwork-prev'], [view, 'hero-artwork-curr']]) {
    const icon = source.slice(source.indexOf(layer)).match(/<FluentIcon\b[^>]*>/)?.[0] ?? '';
    assert.match(icon, /class="playlist-cover-icon"/, layer);
    assert.doesNotMatch(icon, /\bsize=/, layer);
  }
});

test('the playlist header centers both transition layers and keeps long names on one line', () => {
  const view = readFileSync(new URL('../src/renderer/lib/views/SongsView.svelte', import.meta.url), 'utf8');
  assert.match(view, /\.hero-banner\s*\{[^}]*align-items:\s*center/);
  assert.match(view, /\.hero-info-host\s*\{[^}]*align-items:\s*center/);
  assert.match(view, /\.hero-title\s*\{[^}]*font-size:\s*clamp\([^)]+,\s*57px\)/);
  assert.match(elementByClass(view, 'hero-title'), /<OverflowText text=\{item\.title\} showTooltip="overflow"/);
  assert.match(view, /@media \(prefers-reduced-motion: reduce\)[\s\S]*?\.hero-artwork-prev,\s*\.hero-info-prev\s*\{\s*display:\s*none/);
});

test('playlist rows fade below the sticky header only after the hero scrolls away', () => {
  const view = readFileSync(new URL('../src/renderer/lib/views/SongsView.svelte', import.meta.url), 'utf8');
  assert.match(view, /bind:offsetHeight=\{heroHeight\}/);
  assert.match(view, /scrollTop - heroHeight/);
  assert.match(view, /--song-row-fade: \$\{rowFade\}/);
  const fade = view.match(/\.table-header::before\)\s*\{([^}]+)\}/)?.[1] ?? '';
  assert.match(fade, /inset: 100% 0 auto/);
  assert.match(fade, /background: linear-gradient/);
  assert.match(fade, /opacity: var\(--song-row-fade, 0\)/);
  assert.match(fade, /pointer-events: none/);
});

test('the sticky playlist title uses the space left by search and bounces on overflow', () => {
  const view = readFileSync(new URL('../src/renderer/lib/views/SongsView.svelte', import.meta.url), 'utf8');
  assert.match(view, /\.action-left\s*\{[^}]*container-type:\s*inline-size/);
  assert.match(view, /\.sticky-playlist-title\s*\{[^}]*max-width:[^;]*100cqi/);
  assert.match(view, /<OverflowText\b[^>]*hoverBehavior="bounce"[^>]*hoverTarget="\.sticky-playlist-title"/);

  // The final f in Segoe UI Bold can extend 2.5px past the text advance at 24px.
  const viewport = view.match(/\.sticky-playlist-title\s*:global\(\.overflow-text\)\s*\{([^}]+)\}/)?.[1] ?? '';
  const padding = Number(viewport.match(/padding-inline-end:\s*([\d.]+)em/)?.[1]);
  assert.ok(padding * 24 > 2.5);
});

test('the sticky playlist title leaves room for descenders and stays neutral on hover', () => {
  const view = readFileSync(new URL('../src/renderer/lib/views/SongsView.svelte', import.meta.url), 'utf8');
  const title = elementByClass(view, 'sticky-playlist-title');
  assert.match(title, /^<span\b/);
  assert.doesNotMatch(title, /\btitle=/);
  assert.match(title, /showTooltip=\{false\}/);
  assert.doesNotMatch(view, /\.sticky-playlist-title:hover\s*\{[^}]*color:/);
  const lineHeight = view.match(/\.sticky-playlist-title\s*\{[^}]*line-height:\s*([\d.]+);/)?.[1];
  assert.ok(Number(lineHeight) >= 1.4);
});

test('EditDialog handles cleared BPM input without throwing toFixed on null', () => {
  const editDialogSource = readFileSync(new URL('../src/renderer/lib/components/Dialogs/EditDialog.svelte', import.meta.url), 'utf8');

  // Verify the binding handles null and doesn't invoke toFixed on null
  assert.match(editDialogSource, /bind:value=\{\(\) => bpm == null \? null : Number\(formatBpm\(bpm\)\), value => bpm = value \?\? undefined\}/);
  assert.match(editDialogSource, /if \(bpm != null && \(!Number\.isFinite\(bpm\)/);
  assert.match(editDialogSource, /const bpmOverride = bpm == null \|\| Math\.abs\(bpm - nativeBpm\) < 0\.01 \? null : bpm;/);
});

test('songRecordToMidiFile converts saved Album Art imagePath into coverArtUrl', async () => {
  const key = `__mappersHarness${++harnessId}`;
  globalThis[key] = {
    '../../../shared/defaults/settings.js': sharedDefaults,
    '../../../shared/utils/instrumentLayout.js': { instrumentNotes: () => [], normalizeKeyboardLayout: v => v },
    '../utils/musicConstants.js': { formatSignedOffset: () => '', getMarkerNoteDisplay },
  };
  const source = stripTypeScriptTypes(readFileSync(new URL('../src/renderer/lib/backend/mappers.ts', import.meta.url), 'utf8'))
    .replace(/^import \{([\s\S]*?)\} from '([^']+)';/gm,
      (_, names, path) => `const {${names}} = globalThis.${key}[${JSON.stringify(path)}];`);
  const { songRecordToMidiFile } = await import(`data:text/javascript;base64,${Buffer.from(source).toString('base64')}`);
  delete globalThis[key];

  const mapped = songRecordToMidiFile(
    {
      id: 'song-art-1',
      key: 0,
      transpose: 1,
      path: 'C:\\MIDIs\\Middle C.mid',
      imagePath: 'C:\\MIDIs\\Album Art\\Middle C.png',
      isMissing: false,
    },
    (filePath) => `asset://localhost/${encodeURIComponent(filePath)}`,
  );
  assert.equal(mapped.coverArtUrl, 'asset://localhost/C%3A%5CMIDIs%5CAlbum%20Art%5CMiddle%20C.png');

  const withoutArt = songRecordToMidiFile({
    id: 'song-art-2',
    key: 0,
    transpose: 1,
    path: 'C:\\MIDIs\\NoArt.mid',
    isMissing: false,
  });
  assert.equal(withoutArt.coverArtUrl, undefined);
  const missingArt = songRecordToMidiFile({
    id: 'song-art-3', path: 'song.mid', imagePath: 'saved.png', imageMissing: true,
    provenance: { lastEditedBy: 'source', downloadedFrom: null },
  }, () => assert.fail('a missing cover must not be served from the browser cache'));
  assert.equal(missingArt.coverArtPath, 'saved.png');
  assert.equal(missingArt.coverArtUrl, undefined);
  assert.equal(missingArt.provenance.downloadedFrom, null);
});
