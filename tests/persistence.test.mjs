import * as sharedDefaults from '../src/shared/defaults/settings.ts';
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { compileModule } from 'svelte/compiler';
import * as normalization from '../src/renderer/lib/utils/sessionPreferences.ts';

let harnessId = 0;
async function loadModule(path, mocks, runes = false) {
  const key = `__persistenceHarness${++harnessId}`;
  globalThis[key] = mocks;
  let source = stripTypeScriptTypes(readFileSync(new URL(path, import.meta.url), 'utf8'), { mode: 'transform' })
    .replace(/^import \{([^}]+)\} from '([^']+)';/gm,
      (_, names, path) => `const {${names}} = globalThis.${key}[${JSON.stringify(path)}];`);
  if (runes) source = compileModule(source, { filename: 'uiStore.svelte.js', generate: 'client' }).js.code
    .replace("'svelte/internal/client'", JSON.stringify(import.meta.resolve('svelte/internal/client')));
  const module = await import(`data:text/javascript;base64,${Buffer.from(source).toString('base64')}`);
  delete globalThis[key];
  return module;
}

async function createUi(preferences = {}) {
  const saved = [];
  const { uiStore } = await loadModule('../src/renderer/lib/state/uiStore.svelte.ts', {
    '../../../shared/defaults/settings.js': sharedDefaults,
    '../backend/preferences.js': { loadUiPreferences: async () => preferences, saveUiPreferences: value => saved.push(structuredClone(value)) },
    '../ui/notificationCenter.svelte': { notificationCenter: {} },
    '../infrastructure/logger.js': { logger: { pageVisit() {} } },
    '../utils/sessionPreferences.js': normalization,
  }, true);
  await uiStore.init();
  return { ui: uiStore, saved };
}

test('transcription speed persists separately for recordings and their versions', async () => {
  const { ui, saved } = await createUi({ transcriptionSpeeds: [['bad', 100], ['bad2', '0.7'], null] });
  assert.equal(ui.transcriptionSpeed('bad'), 1);
  assert.equal(ui.transcriptionSpeed('bad2'), 1);
  ui.rememberTranscriptionSpeed('a', undefined, 0.75);
  ui.rememberTranscriptionSpeed('a', 'first', 1.25);
  ui.rememberTranscriptionSpeed('b', 'first', 2);
  const { ui: restored } = await createUi(saved.at(-1));
  assert.equal(restored.transcriptionSpeed('a'), 0.75);
  assert.equal(restored.transcriptionSpeed('a', 'first'), 1.25);
  assert.equal(restored.transcriptionSpeed('a', 'second'), 0.75);
  assert.equal(restored.transcriptionSpeed('b', 'first'), 2);
  assert.equal(restored.transcriptionSpeed('b'), 1);
});

test('mixed deep links wait for dialogs, deduplicate while open and visit the intended views in order', async () => {
  const { ui, saved } = await createUi();
  const model = { kind: 'addModel', url: 'https://shared.example/manifest.json', model: null };
  const source = { kind: 'addSource', url: model.url };
  const variant = { ...model, model: 'small' };
  const builtin = { kind: 'selectModel', model: 'dettato' };
  ui.openDialog('edit', {title:'Unsaved'});
  ui.enqueueDeepLinks([model, source, model, variant, builtin]);
  ui.openNextDeepLink();
  assert.equal(ui.dialogData.title, 'Unsaved');
  assert.equal(ui.pendingDeepLink, undefined);
  ui.closeDialog();
  ui.openNextDeepLink();
  assert.equal(ui.activeTab, 'converter');
  assert.equal(ui.pendingDeepLink, model);
  const review = Promise.withResolvers();
  const adding = ui.handleDeepLink(model, () => review.promise);
  ui.enqueueDeepLinks([{ ...model }, { ...builtin }]);
  ui.openNextDeepLink();
  assert.equal(ui.nextDeepLink, undefined);
  assert.equal(ui.pendingDeepLink, undefined);
  await ui.handleDeepLink(model, async () => assert.fail('duplicate request'));
  review.resolve('Cancelled');
  await adding;
  ui.openNextDeepLink();
  assert.equal(ui.pendingDeepLink, source);
  assert.equal(ui.activeTab, 'settings');
  assert.equal(ui.requestedSettingsSection, 'section-midi-sources');
  await ui.handleDeepLink(source, async () => {});
  for (const link of [variant, builtin]) {
    ui.openNextDeepLink();
    assert.equal(ui.activeTab, 'converter');
    assert.equal(ui.pendingDeepLink, link);
    await ui.handleDeepLink(link, async () => {});
  }
  assert.equal(ui.nextDeepLink, undefined);
  ui.persistPreferences('songs');
  assert.doesNotMatch(JSON.stringify(saved), /shared\.example/);
});

test('another activation restores a model link left waiting at the first-visit notice', async () => {
  const { ui } = await createUi();
  const model = { kind: 'addModel', url: 'https://waiting.example/manifest.json', model: null };
  const next = { kind: 'selectModel', model: 'large' };
  ui.enqueueDeepLinks([model]);
  ui.openNextDeepLink();
  assert.equal(ui.pendingDeepLink, model);
  ui.activeTab = 'settings';
  assert.equal(ui.nextDeepLink, undefined);
  ui.enqueueDeepLinks([next]);
  assert.equal(ui.nextDeepLink, model);
  ui.openNextDeepLink();
  assert.equal(ui.activeTab, 'converter');
  await ui.handleDeepLink(model, async () => {});
  assert.equal(ui.nextDeepLink, next);
});

test('the deep link queue is bounded and a failed handler releases the next request', async () => {
  const { ui } = await createUi();
  const links = Array.from({ length: 20 }, (_, i) => ({ kind: 'addModel', url: 'https://a.example/' + i, model: null }));
  ui.enqueueDeepLinks(links);
  for (let i = 0; i < 16; ++i) {
    ui.openNextDeepLink();
    assert.equal(ui.pendingDeepLink, links[i]);
    await assert.rejects(ui.handleDeepLink(links[i], async () => { throw Error('failed'); }), /failed/);
  }
  assert.equal(ui.nextDeepLink, undefined);
});

test('macOS permission requests preserve an open editor and show only one dialog', async () => {
  const { ui } = await createUi();
  ui.openDialog('edit', { title: 'Unfinished' });
  ui.requestAccessibility();
  ui.requestAccessibility();
  assert.equal(ui.activeDialog, 'edit');
  assert.equal(ui.dialogData.title, 'Unfinished');
  assert.deepEqual(ui.permissionPrompt, { screenRecording: false, lost: false });
  ui.closeDialog();
  assert.equal(ui.activeDialog, 'accessibility');
  ui.requestAccessibility();
  ui.closeDialog();
  assert.equal(ui.activeDialog, null);
  assert.equal(ui.permissionPrompt, null);
});

test('navigation and Studio preferences survive store recreation including history navigation', async () => {
  const { ui, saved } = await createUi();
  ui.activeTab = 'studio';
  ui.studio.zoomX = 175;
  ui.studio.zoomY = 24;
  ui.studio.isLockedToPlayhead = false;
  ui.studio.displayMode = 'SongDefault';
  ui.studio.sidebarTab = 'markers';
  ui.studioSidebarCollapsed = true;
  ui.songsSortMode = 'dateAdded';
  ui.activeTab = 'queue';
  ui.goBack();
  ui.persistPreferences('favorites');
  ui.persistPreferences('favorites');
  assert.equal(saved.length, 1, 'Unchanged preferences do not produce idle writes');
  const restored = (await createUi(saved.at(-1))).ui;
  assert.equal(restored.activeTab, 'studio');
  assert.equal(restored.tabHistory.length, 1);
  assert.deepEqual({ ...restored.studio }, { zoomX: 175, zoomY: 24, isLockedToPlayhead: false,
    displayMode: 'SongDefault', sidebarTab: 'markers' });
  assert.equal(restored.studioSidebarCollapsed, true);
  assert.equal(restored.songsSortMode, 'dateAdded');
  ui.goForward();
  ui.persistPreferences('favorites');
  assert.equal(saved.at(-1).lastViewedPage, 'queue');
});

test('Studio and Tracks share empty-track visibility across navigation in both directions', async () => {
  const { ui } = await createUi();
  ui.activeTab = 'tracks';
  assert.equal(ui.showEmptyTracks, false);
  ui.showEmptyTracks = true;
  ui.activeTab = 'studio';
  assert.equal(ui.showEmptyTracks, true);
  ui.showEmptyTracks = false;
  ui.goBack();
  assert.equal(ui.activeTab, 'tracks');
  assert.equal(ui.showEmptyTracks, false);
});

test('Studio and Transcription coordinate both sidebars at the same width threshold', async () => {
  for (const page of ['studio', 'converter']) {
    const { ui } = await createUi({ libraryWidth: 247, studioSidebarCollapsed: false });
    ui.setConverterSidebarAvailable(true);
    ui.updateWindowWidth(1099);
    ui.activeTab = page;
    const collapsed = () => page === 'studio' ? ui.studioSidebarCollapsed : ui.converterSidebarCollapsed;
    const toggle = () => page === 'studio' ? ui.toggleStudioSidebar() : ui.setConverterSidebarCollapsed(!collapsed());
    assert.equal(ui.libraryWidth, 80);
    toggle();
    assert.equal(ui.libraryWidth, 247);
    toggle();
    assert.equal(ui.libraryWidth, 80);
    ui.toggleLibraryExpanded();
    assert.equal(ui.libraryWidth, 247);
    assert.equal(collapsed(), true);
    ui.setLibraryWidth(230);
    toggle();
    assert.equal(ui.libraryWidth, 80);
    toggle();
    assert.equal(ui.libraryWidth, 230);
    ui.updateWindowWidth(1100);
    toggle();
    assert.equal(ui.libraryWidth, 230);
    assert.equal(collapsed(), false);
    ui.updateWindowWidth(930);
    assert.equal(collapsed(), true);
    assert.equal(ui.libraryWidth, 230);
  }
});

test('Transcription only compresses navigation with a draft and restores it across pages and history', async () => {
  const { ui, saved } = await createUi({ libraryWidth: 265, studioSidebarCollapsed: false });
  ui.updateWindowWidth(912);
  ui.activeTab = 'converter';
  assert.equal(ui.libraryWidth, 265);
  ui.setConverterSidebarAvailable(true);
  assert.equal(ui.libraryWidth, 80);
  ui.activeTab = 'studio';
  assert.equal(ui.libraryWidth, 80);
  ui.activeTab = 'settings';
  assert.equal(ui.libraryWidth, 80);
  ui.goBack();
  ui.goBack();
  assert.equal(ui.activeTab, 'converter');
  assert.equal(ui.libraryWidth, 80);
  ui.setConverterSidebarCollapsed(true);
  assert.equal(ui.libraryWidth, 265);
  assert.equal(ui.studioSidebarCollapsed, false);
  ui.goForward();
  assert.equal(ui.libraryWidth, 80);
  ui.goBack();
  assert.equal(ui.libraryWidth, 265);
  ui.setConverterSidebarCollapsed(false);
  ui.activeTab = 'settings';
  ui.activeTab = 'converter';
  assert.equal(ui.libraryWidth, 80);
  ui.setConverterSidebarAvailable(false);
  assert.equal(ui.libraryWidth, 265);
  ui.setConverterSidebarAvailable(true);
  ui.activeTab = 'songs';
  assert.equal(ui.libraryWidth, 265);
  assert.equal(saved.length, 0, 'temporary sidebar changes do not overwrite saved navigation width');
});

test('transient pages and invalid saved values use usable defaults', async () => {
  const { ui } = await createUi({ lastViewedPage: 'new-playlist', libraryWidth: NaN, libraryExpandedWidth: 'bad',
    studio: { zoomX: Infinity, zoomY: -12, displayMode: 'bad', isLockedToPlayhead: 'false' }, songsSortMode: 'bad' });
  assert.equal(ui.activeTab, 'songs');
  assert.equal(ui.libraryWidth, 80);
  assert.equal(ui.lastExpandedWidth, 340);
  assert.equal(ui.studio.zoomX, 80);
  assert.equal(ui.studio.zoomY, 2);
  assert.equal(ui.studio.displayMode, 'Auto');
  assert.equal(ui.studio.isLockedToPlayhead, true);
  assert.equal(ui.songsSortMode, 'title');
  assert.equal(normalization.normalizePage('Studio'), 'studio');
  assert.equal(normalization.normalizePage('Converter'), 'converter');
});

test('the Note Modifiers display selection survives restart', async () => {
  const { ui, saved } = await createUi();
  ui.activeTab = 'studio';
  ui.studio.displayMode = 'NoteModifiers';
  ui.persistPreferences('songs');
  const restored = (await createUi(saved.at(-1))).ui;
  assert.equal(restored.studio.displayMode, 'NoteModifiers');
});

test('the selected sort and direction persist without rewriting the old song ID list', async () => {
  const { ui, saved } = await createUi({ librarySongOrder: ['song-c', 'unavailable-song', 'song-a', 'song-b'] });
  ui.songsSortMode = 'custom';
  ui.songsSortDirection = 'desc';
  ui.persistPreferences('songs');
  ui.persistPreferences('songs');
  assert.equal(saved.length, 1, 'An unchanged sort does not produce idle writes');
  assert.equal('librarySongOrder' in saved[0], false);
  const restored = (await createUi(saved[0])).ui;
  assert.equal(restored.songsSortMode, 'custom');
  assert.equal(restored.songsSortDirection, 'desc');
  assert.equal('librarySongOrder' in restored, false);
});

test('malformed sorting preferences normalize independently of the obsolete ordering list', async () => {
  const { ui } = await createUi({ songsSortMode: 'invalid', songsSortDirection: 'sideways',
    librarySongOrder: ['song-b', null, '', '   ', 7, 'song-b', 'song-a', false] });
  assert.equal(ui.songsSortMode, 'title');
  assert.equal(ui.songsSortDirection, 'asc');
  const invalidContainer = (await createUi({ librarySongOrder: { id: 'song-a' }, songsSortDirection: false })).ui;
  assert.equal(invalidContainer.songsSortDirection, 'asc');
});

test('opening Settings restores the preferred drawer width when leaving it', async () => {
  const { ui } = await createUi({ lastViewedPage: 'settings', libraryWidth: 340 });
  assert.equal(ui.activeTab, 'settings');
  assert.equal(ui.libraryWidth, 80);
  ui.activeTab = 'songs';
  assert.equal(ui.libraryWidth, 340);
});

test('rapid independent preference changes merge and flush before closing', async () => {
  const writes = [];
  const prefs = await loadModule('../src/renderer/lib/backend/preferences.ts', {
    './index.js': { api: { settings: { updateSettings: async value => { writes.push(value); return true; } } } },
  });
  prefs.saveUiPreferences({ studio: { zoomX: 160 }, playback: { isListenMode: true } });
  prefs.saveUiPreferences({ studio: { zoomY: 20 }, playback: { positionSeconds: 42 } });
  prefs.saveUiPreferences({ lastViewedPage: 'studio', pedalsEnabled: false });
  await prefs.flushUiPreferences();
  assert.equal(writes.length, 1);
  assert.deepEqual(writes[0], { ui: { studio: { zoomX: 160, zoomY: 20 },
    playback: { isListenMode: true, positionSeconds: 42 }, lastViewedPage: 'studio', pedalsEnabled: false } });
});

test('independent macOS permission updates keep the latest state of both grants', async () => {
  const writes = [];
  const prefs = await loadModule('../src/renderer/lib/backend/preferences.ts', {
    './index.js': { api: { settings: {
      updateSettings: async value => { writes.push(value); return true; },
      getSettings: async () => writes.at(-1),
    } } },
  });
  prefs.saveUiPreferences({ macosPermissions: { accessibility: true } });
  prefs.saveUiPreferences({ macosPermissions: { screenRecording: true } });
  prefs.saveUiPreferences({ macosPermissions: { accessibility: false }, playback: { isListenMode: true } });
  await prefs.flushUiPreferences();
  assert.equal(writes.length, 1);
  assert.deepEqual(await prefs.loadUiPreferences(), {
    macosPermissions: { accessibility: false, screenRecording: true },
    playback: { isListenMode: true },
  });
});

test('viewport snapshots replace evicted history while coalescing with unrelated preferences', async () => {
  const writes = [];
  const prefs = await loadModule('../src/renderer/lib/backend/preferences.ts', {
    './index.js': { api: { settings: { updateSettings: async value => { writes.push(value); return true; } } } },
  });
  prefs.saveUiPreferences({ scrollPositions: { 'studio:old-song': { x: 120, y: 300 } } });
  prefs.saveUiPreferences({ studio: { zoomX: 200 } });
  prefs.saveUiPreferences({ scrollPositions: { 'studio:new-song': { x: 400, y: 500 } } });
  await prefs.flushUiPreferences();
  assert.deepEqual(writes, [{ ui: { studio: { zoomX: 200 }, scrollPositions: { 'studio:new-song': { x: 400, y: 500 } } } }]);
});

test('failed writes retain changes and a retry keeps the newest preference', async () => {
  let fail = true;
  let release;
  const blocked = new Promise(resolve => release = resolve);
  const writes = [];
  const prefs = await loadModule('../src/renderer/lib/backend/preferences.ts', {
    './index.js': { api: { settings: { updateSettings: async value => {
      writes.push(value);
      if (fail) { await blocked; throw new Error('disk busy'); }
      return true;
    } } } },
  });
  prefs.saveUiPreferences({ playback: { positionSeconds: 2, isListenMode: true } });
  const flushing = prefs.flushUiPreferences();
  await Promise.resolve();
  prefs.saveUiPreferences({ playback: { positionSeconds: 10 } });
  release();
  await assert.rejects(flushing, /disk busy/);
  fail = false;
  await prefs.flushUiPreferences();
  assert.deepEqual(writes.at(-1).ui.playback, { positionSeconds: 10, isListenMode: true });
});

test('instrument stage preferences survive store recreation', async () => {
  const { ui, saved } = await createUi();
  ui.setInstrumentStage('piano');
  ui.setInstrumentToggles(false, true);
  ui.persistPreferences('songs');
  assert.equal(saved.length, 3);
  const restored = (await createUi(saved.at(-1))).ui;
  assert.equal(restored.instrumentStage, 'piano');
  assert.equal(restored.instrumentGameSelected, false);
  assert.equal(restored.instrumentPianoSelected, true);
});
