import { createProtection } from './conversion-protection-harness.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { setImmediate as settle } from 'node:timers/promises';
import { compile, compileModule } from 'svelte/compiler';
import { proxy } from 'svelte/internal/client';
import { elementByClass, loadControl } from './svelte-harness.mjs';
import { formatTime } from '../src/renderer/lib/utils/formatTime.ts';
import { render } from 'svelte/server';
import { SvelteSet } from 'svelte/reactivity';
import { enUS } from '../src/renderer/lib/i18n/locales/en-US.ts';
import { zhCN } from '../src/renderer/lib/i18n/locales/zh-CN.ts';
import * as midiImport from '../src/renderer/lib/utils/midiImport.ts';
import * as versionUtils from '../src/renderer/lib/utils/versionUtils.ts';
import * as liveNotes from '../src/renderer/lib/state/liveNotes.ts';
import * as presentation from '../src/renderer/lib/components/Converter/presentation.ts';
import { appendedNotes } from '../src/renderer/lib/utils/noteIndex.ts';
import { BAR_WIDTH, easePeakChanges, midiTileKey, MidiPeakCache, peakBars, peakPath, visibleReveal, waveformPosition, WAVE_BLEND, toggleWaveform, WaveformReveals, WaveformTiles } from '../src/renderer/lib/components/Converter/waveform.ts';
import { markIncoming, noteGrowth, revealEnd } from '../src/renderer/lib/utils/noteGrowth.ts';

let harnessId = 0;
async function stateModule(name, mocks) {
  const key = '__converterHarness' + ++harnessId;
  globalThis[key] = mocks;
  try {
    const file = new URL('../src/renderer/lib/state/' + name + '.svelte.ts', import.meta.url);
    const source = stripTypeScriptTypes(readFileSync(file, 'utf8'))
      .replace(/^import \{([^}]+)\} from '([^']+)';/gm,
        (_, names, path) => `const {${names.replace('default as ', 'default: ')}} = globalThis.${key}[${JSON.stringify(path)}];`);
    const code = compileModule(source, { filename: name + '.svelte.js', generate: 'client' }).js.code
      .replace("'svelte/internal/client'", JSON.stringify(import.meta.resolve('svelte/internal/client')));
    return await import('data:text/javascript;base64,' + Buffer.from(code).toString('base64'));
  } finally {
    delete globalThis[key];
  }
}

function recording(id) {
  return { id, name: id + '.webm', durationUs: 7_000_000, versions: [] };
}

async function harness(overrides = {}) {
  const calls = [];
  const speeds = new Map();
  const uiStore = proxy({
    activeTab: 'songs',
    transcriptionSpeed: (draft, version) => speeds.get(draft + '/' + version) ?? speeds.get(draft + '/undefined') ?? 1,
    rememberTranscriptionSpeed: (draft, version, speed) => speeds.set(draft + '/' + version, speed),
  });
  const prefs = proxy({ preloadModels: true, processingDevice: 'auto', modelOrder: [], hiddenModels: [] });
  const settingsStore = {
    settings: { midiTranscription: prefs, alerts: { localTranscription: true } },
    async setTranscription(key, value) { prefs[key] = value; return true; },
    async setAlert(key, enabled) {
      calls.push(['alert', key, enabled]);
      this.settings.alerts[key] = enabled;
      return true;
    },
    refreshStorage() {},
  };
  const playbackStore = { volume: 0.8, isPlaying: false, currentTimeSeconds: 213, selectedTracks: [6, 4] };
  const discoveryPreviewStore = { stop() {}, isPlaying: false, hasPreview: false };
  const entry = { id: 'medium', sha256: 'a'.repeat(64), bytes: 123 };
  const choice = { entry, installed: null, localCandidate: false };
  const state = {
    models: { defaultModel: 'medium', choices: [choice] },
    operation: null, drafts: [recording('one'), recording('two')],
  };
  const converter = {
    hardware: async () => ({ instruments: ['piano'] }),
    visibility: async () => {},
    prepare: async () => {},
    snapshot: async () => structuredClone(state),
    addon: async () => ({ selected: null, warnings: [] }),
    refresh: async manual => calls.push(['refresh', manual]),
    importAudio: async paths => {
      calls.push(['import', paths]);
      return { ids: ['two'], errors: [] };
    },
    waveform: async id => ({ id, peaks: [], linkError: null }),
    review: async (id, version, controls) => calls.push(['review', id, version, controls]),
    releaseScore: async () => {},
    result: async (id, version) => ({ id, version, durationUs: 7_000_000, tracks: state.drafts.find(d => d.id === id)
      .versions.find(v => v.id === version).parts.map(p => ({ name: p.name, notes: [] })) }),
    save: async request => {
      calls.push(['save', request]);
      return { kind: 'saved', path: 'test.mid', songId: null };
    },
    preview: async (id, request) => {
      calls.push([request.action, id, request.startUs]);
      return { playing: request.action !== 'stop', positionUs: request.startUs ?? 0 };
    },
    execute: async request => calls.push(['run', request]),
    ...overrides,
  };
  const mocks = {
    'svelte/reactivity': { SvelteSet },
    '../backend': { api: { converter } },
    '../components/Converter/presentation': presentation,
    '../components/Converter/UploadConsent.svelte': { default: () => {} },
    '../i18n': { t: key => key },
    '../utils/midiImport': midiImport,
    '../utils/versionUtils': versionUtils,
    './liveNotes': liveNotes,
    '../ui/notificationCenter.svelte': { notificationCenter: {
      info: (...args) => calls.push(['info', ...args]),
      error: (...args) => calls.push(['error', ...args]),
      success: (...args) => calls.push(['success', ...args]),
      show: notice => calls.push(['notice', notice]),
      dismiss: id => calls.push(['dismiss', id]),
    } },
    './uiStore.svelte': { uiStore },
    './playbackStore.svelte': { playbackStore },
    './settingsStore.svelte': { settingsStore },
    './discoveryPreviewStore.svelte': { discoveryPreviewStore },
  };
  mocks['./conversionProtection.js'] = createProtection({ uiStore, api: mocks['../backend'].api });
  mocks['./originalTransport.svelte'] = await stateModule('originalTransport', mocks);
  mocks['./converterReview.svelte'] = await stateModule('converterReview', mocks);
  mocks['./combinePreview.svelte'] = await stateModule('combinePreview', mocks);
  const { converterStore: store } = await stateModule('converterStore', mocks);
  return { store, state, choice, calls, uiStore, converter, playbackStore, discoveryPreviewStore, prefs, settingsStore };
}

test('Storage deletes only confirmed managed downloads, one installed revision at a time', async () => {
  const { store, state, converter, calls, uiStore, settingsStore } = await harness();
  const download = id => ({
    entry: { id, sha256: 'available-update' },
    installed: { managed: true, model: { id, name: id, sha256: 'installed-' + id, bytes: 1024 ** 3 } },
    inUse: false,
  });
  const manual = download('manual');
  manual.installed.managed = false;
  state.models.choices = [download('small'), { ...download('pinned'), inUse: true }, manual,
    { entry: { id: 'missing' } }, { ...download('published:source:medium'), published: {} }];
  let dialogs = 0;
  uiStore.showActionDialog = async dialog => {
    dialogs++;
    assert.equal(dialog.confirmButton.variant, 'danger');
    assert.equal(dialog.icon, 'Delete');
    return dialogs === 1 ? 'Cancelled' : 'Confirmed';
  };
  await store.deleteModels();
  assert.deepEqual(calls, []);
  const deleted = [];
  let running = false;
  converter.execute = async request => {
    assert.equal(running, false);
    running = true;
    await settle();
    deleted.push(request);
    state.models.choices.find(c => c.entry.id === request.modelId).installed = null;
    running = false;
  };
  let refreshes = 0;
  settingsStore.refreshStorage = async () => { refreshes++; };
  await Promise.all([store.deleteModels(), store.deleteModels()]);
  assert.equal(dialogs, 2);
  assert.deepEqual(deleted, ['small', 'published:source:medium'].map(modelId => ({
    action: 'delete', modelId, sha256: 'installed-' + modelId, instruments: [],
  })));
  assert.equal(refreshes, 1);
  assert.equal(store.catalog.choices[0].installed, null);
  assert.equal(store.draft, null);
  assert.equal(calls.at(-1)[0], 'success');
  await store.deleteModels();
  assert.equal(dialogs, 2);
  assert.equal(calls.at(-1)[2], 'settings.noModelsToDelete');
});

test('Storage leaves paused jobs alone and refreshes usage and models after a partial failure', async () => {
  const { store, state, converter, calls, uiStore, settingsStore } = await harness();
  state.models.choices = ['changed', 'ok'].map(id => ({
    entry: { id }, installed: { managed: true, model: { id, name: id, sha256: id, bytes: 100 } },
  }));
  state.operation = { stage: 'paused', reason: 'manual', canResume: true, versionId: 'one' };
  uiStore.showActionDialog = async () => 'Confirmed';
  await store.deleteModels();
  assert.deepEqual(calls, [['info', 'settings.deleteModels', 'settings.modelsBusy']]);
  store.operation = state.operation;
  assert.equal(store.canDeleteModels, false);
  store.operation = state.operation = null;
  converter.execute = async ({ modelId }) => {
    if (modelId === 'changed') throw new Error('File changed');
    state.models.choices[1].installed = null;
  };
  let refreshed = false;
  settingsStore.refreshStorage = async () => { refreshed = true; };
  await store.deleteModels();
  assert.equal(refreshed, true);
  assert.equal(store.catalog.choices[1].installed, null);
  assert.equal(store.canDeleteModels, true);
  assert.equal(calls.at(-1)[0], 'error');
  assert.match(calls.at(-1)[2], /File changed/);
  assert.ok(!calls.some(([kind]) => kind === 'success'));
});

test('Adaptive sees page entry, hiding, return and leaving independently of playback', async () => {
  const changes = [];
  const { store } = await harness({ visibility: async visible => changes.push(visible) });
  const leave = store.enter();
  store.setBackgrounded(true);
  store.setBackgrounded(true);
  store.setBackgrounded(false);
  leave();
  await settle();
  assert.deepEqual(changes, [true, false, true, false]);
});

test('the picker uses the selected worker and ignores a late response from the previous engine', async () => {
  const probes = [];
  const { store, state, choice } = await harness({
    hardware: (id, digest) => new Promise(resolve => probes.push({ id, digest, resolve })),
  });
  const model = (id, engine, sha256) => ({
    id, engine, sha256, instruments: 'all', capabilities: { instrumentTargeting: true },
  });
  const ms = model('medium', 'muscriptor.cpp', 'm'.repeat(64));
  const de = model('dettato', 'dettato.cpp', 'd'.repeat(64));
  Object.assign(choice, { entry: ms, installed: { model: ms } });
  state.models.choices.push({ entry: de, installed: { model: de } });
  await store.reload();
  assert.equal(probes[0].id, 'medium');
  store.chooseModel('dettato');
  assert.equal(probes[1].id, 'dettato');
  assert.equal(probes[1].digest, de.sha256);
  assert.deepEqual(store.targets, []);
  probes[1].resolve({ instruments: ['piano', 'drums'] });
  await Promise.resolve();
  probes[0].resolve({ instruments: ['acoustic_piano'] });
  await Promise.resolve();
  assert.deepEqual(store.targets, ['piano', 'drums']);
  store.manualTargets = true;
  store.instruments = ['drums'];
  store.chooseModel('medium');
  assert.equal(store.manualTargets, false);
  assert.deepEqual([...store.instruments], []);
  probes[2].resolve({ instruments: ['acoustic_piano'] });
  await Promise.resolve();
  assert.deepEqual(store.targets, ['acoustic_piano']);
});

test('all waits for the correct add-on while a declared subset is available before installation', async () => {
  const { store, state } = await harness({ hardware: async () => ({ instruments: ['acoustic_piano'] }) });
  const entry = { id: 'dettato', engine: 'dettato.cpp', sha256: 'd'.repeat(64), instruments: 'all',
    capabilities: { instrumentTargeting: true } };
  state.models.choices.push({ entry, installed: null });
  await store.reload();
  store.chooseModel('dettato');
  await store.detect();
  assert.deepEqual(store.targets, []);
  assert.equal(store.awaitingWorker, true);
  entry.instruments = ['violin', 'drums'];
  await store.reload();
  assert.deepEqual(store.targets, ['violin', 'drums']);
  assert.equal(store.awaitingWorker, false);
  entry.capabilities.instrumentTargeting = false;
  await store.reload();
  assert.deepEqual(store.targets, []);
});

test('Converter primes only selected local weights without downloading or starting a job', async t => {
  const hints = [];
  const { store, state, choice, calls } = await harness({ prepare: async selection => hints.push(selection) });
  const medium = { ...choice.entry, sha256: 'e'.repeat(64) };
  choice.installed = { model: medium };
  const local = { ...choice.entry, id: 'local:test:one', sha256: 'b'.repeat(64) };
  state.models.choices.push(
    { entry: { ...choice.entry, id: 'large' } },
    { entry: local, local: {} },
    { entry: { ...choice.entry, id: 'published:test:server' }, published: { endpoint: 'https://example.test' } },
  );
  t.after(store.enter());
  await store.reload();
  await store.reload();
  store.chooseModel('large');
  store.chooseModel(local.id);
  store.chooseModel('published:test:server');
  store.chooseModel('medium');
  assert.deepEqual(hints, [
    { modelId: 'medium', sha256: medium.sha256 }, null,
    { modelId: local.id, sha256: local.sha256 }, null, { modelId: 'medium', sha256: medium.sha256 },
  ]);
  assert.ok(!calls.some(([name]) => name === 'run'));
});

test('a fresh import can overlap local model loading, never starts a job and releases on failure', async t => {
  const hints = [];
  const file = Promise.withResolvers();
  const { store, state, choice, calls, prefs } = await harness({
    prepare: async (selection, opening) => hints.push([selection, opening]),
    importAudio: () => file.promise,
  });
  choice.installed = { model: choice.entry };
  const selected = { modelId: 'medium', sha256: choice.entry.sha256 };
  state.drafts = [];
  t.after(store.enter());
  await settle();
  assert.deepEqual(hints, [[selected, null]]);
  const imported = store.importAudio(['one.wav', 'two.flac']);
  assert.deepEqual(hints.at(-1), [selected, {}]);
  file.resolve({ ids: [], errors: ['bad file'] });
  await imported;
  assert.deepEqual(hints.at(-1), [selected, null]);
  prefs.preloadModels = false;
  const count = hints.length;
  await store.importAudio(['one.wav']);
  assert.equal(hints.length, count);
  assert.ok(!calls.some(([name]) => name === 'run'));
});

test('dropping audio from another page follows the selected model while the import is pending', async t => {
  const hints = [];
  const file = Promise.withResolvers();
  const { store, state, choice, calls, uiStore } = await harness({
    prepare: async (selection, opening) => hints.push([selection, opening]),
    importAudio: () => file.promise,
  });
  state.drafts = [];
  choice.installed = { model: choice.entry };
  const local = { ...choice.entry, id: 'local:test:linked', sha256: 'b'.repeat(64) };
  const remote = { ...choice.entry, id: 'published:test:service' };
  state.models.choices.push(
    { entry: local, local: {} },
    { entry: remote, published: { endpoint: 'https://example.test' } },
  );
  const imported = store.importAudio(['dropped.flac']);
  assert.equal(uiStore.activeTab, 'converter');
  assert.deepEqual(hints, []);
  t.after(store.enter());
  await settle();
  assert.deepEqual(hints, [[{ modelId: 'medium', sha256: choice.entry.sha256 }, {}]]);
  store.chooseModel(remote.id);
  assert.deepEqual(hints.at(-1), [null, null]);
  store.chooseModel(local.id);
  const selected = { modelId: local.id, sha256: local.sha256 };
  assert.deepEqual(hints.at(-1), [selected, {}]);
  state.drafts = [{ ...recording('new'), path: 'dropped.flac' }];
  file.resolve({ ids: ['new'], errors: [] });
  await imported;
  assert.deepEqual(hints.at(-1), [selected, { draftId: 'new' }]);
  assert.ok(!calls.some(([name]) => name === 'run'));
});

test('only unfinished local drafts preload and resume uses its pinned weights', async t => {
  const hints = [];
  const { store, state, choice, calls } = await harness({
    prepare: async (selection, opening) => hints.push([selection, opening]),
  });
  choice.installed = { model: choice.entry };
  const selected = { modelId: 'medium', sha256: choice.entry.sha256 };
  const saved = { model: 'small', sha256: 'c'.repeat(64), source: 'default', revision: 'old' };
  const v = { id: 'complete', model: saved, status: 'complete', parts: [], instruments: [] };
  state.drafts[0].versions = [v];
  state.drafts[0].path = 'one.webm';
  t.after(store.enter());
  await settle();
  assert.deepEqual(hints, [[selected, null]]);
  await store.select(store.drafts[1]);
  assert.deepEqual(hints.at(-1), [selected, { draftId: 'two' }]);
  const count = hints.length;
  await store.reload();
  await store.reload();
  assert.equal(hints.length, count, 'catalog updates cannot renew an expired preload');
  for (const status of ['paused', 'interrupted', 'pending']) {
    const draft = { ...recording(status), versions: [{ ...v, id: 'saved', status }] };
    await store.select(draft);
    assert.deepEqual(hints.at(-1), [
      { modelId: 'small', sha256: saved.sha256 }, { draftId: status, versionId: 'saved' },
    ]);
  }
  for (const change of [{ status: 'stopped' }, { status: 'complete' }, { remote: {} },
    { checkpoint: { canResume: false } }]) {
    await store.select({ ...recording('review'), versions: [{ ...v, status: 'paused', ...change }] });
    assert.deepEqual(hints.at(-1), [selected, null]);
  }
  assert.ok(!calls.some(([name]) => name === 'run'));
});

test('draft browsing stays available while AMP verifies a locally supplied model', async t => {
  const check = Promise.withResolvers();
  let attempts = 0;
  const { store, choice, calls } = await harness({
    verifyLocal: () => { attempts++; return check.promise; },
  });
  choice.localCandidate = true;
  t.after(store.enter());
  await settle();
  assert.equal(store.selectedModel, 'medium');
  assert.equal(store.checkingLocal, true);
  assert.equal(store.transcriptionStatus.label, 'converter.verifyingShort');
  assert.equal(store.transcriptionStatus.elapsedMs, undefined);
  assert.equal(store.waveform.id, 'one');
  await store.select(store.drafts[1]);
  assert.equal(store.waveform.id, 'two');
  await store.run('downloadAndConvert', store.selected);
  assert.deepEqual(calls, [['refresh', false]]);
  choice.installed = { model: choice.entry, managed: false };
  choice.localCandidate = false;
  check.resolve(true);
  await settle();
  assert.equal(attempts, 1);
  assert.equal(store.checkingLocal, false);
  assert.equal(store.transcriptionStatus, null);
  assert.equal(store.selected.installed.managed, false);
  assert.equal(store.draft.id, 'two');
  assert.equal(store.operation, null);
});

test('an invalid local file cannot cause a verification loop or start a download', async t => {
  let attempts = 0;
  const { store, choice, calls } = await harness({
    verifyLocal: async () => { attempts++; return false; },
  });
  choice.localCandidate = true;
  t.after(store.enter());
  await settle();
  assert.equal(store.checkingLocal, false);
  assert.equal(attempts, 1);
  assert.equal(store.selected.installed, null);
  await store.refresh(true);
  await settle();
  assert.equal(attempts, 2);
  assert.deepEqual(calls, [['refresh', false], ['refresh', true]]);
});

test('audio import is manual and a blank manual target is never treated as automatic', async () => {
  const { store, calls, uiStore } = await harness();
  await store.importAudio(['two.webm', 'score.gp', 'two.webm']);
  assert.equal(uiStore.activeTab, 'converter');
  assert.equal(store.draft.id, 'two');
  store.manualTargets = true;
  await store.run('downloadAndConvert', store.selected);
  assert.deepEqual(calls, [['import', ['two.webm']]]);
  store.instruments = ['piano'];
  await store.run('downloadAndConvert', store.selected);
  assert.deepEqual(calls[1], ['run', {
    action: 'downloadAndConvert', modelId: 'medium', sha256: 'a'.repeat(64),
    draftId: 'two', versionId: undefined, instruments: ['piano'], canPause: true, protect: { song: false, live: false },
  }]);
  assert.deepEqual(calls[2], ['success', 'converter.finished', 'two.webm']);
  await store.select(store.drafts[0]);
  assert.equal(store.manualTargets, false);
  assert.equal(store.instruments.length, 0);
});

test('the local AI reminder appears on first entry and Proceed saves its default choice once', async t => {
  const { store, calls, settingsStore } = await harness();
  t.after(store.enter());
  await settle();
  assert.equal(store.deviceNoticeVisible, true);
  assert.equal(store.neverShowDeviceNoticeAgain, true);
  assert.equal(calls.some(([name]) => ['alert', 'run', 'notice'].includes(name)), false);
  store.dismissDeviceNotice();
  store.dismissDeviceNotice();
  assert.equal(store.deviceNoticeVisible, false);
  assert.deepEqual(calls.filter(([name]) => name === 'alert'), [['alert', 'localTranscription', false]]);
  const next = await harness();
  next.settingsStore.settings.alerts = { ...settingsStore.settings.alerts };
  t.after(next.store.enter());
  await settle();
  assert.equal(next.store.deviceNoticeVisible, false);
});

test('navigation preserves a pending choice and unchecking the reminder dismisses it for one session', async t => {
  const { store, calls, uiStore } = await harness();
  const leave = store.enter();
  await settle();
  store.neverShowDeviceNoticeAgain = false;
  store.openSettings();
  assert.equal(uiStore.activeTab, 'settings');
  assert.equal(uiStore.requestedSettingsSection, 'section-midi-transcription');
  leave();
  const leaveAgain = store.enter();
  await settle();
  assert.equal(store.deviceNoticeVisible, true);
  assert.equal(store.neverShowDeviceNoticeAgain, false);
  store.dismissDeviceNotice();
  leaveAgain();
  t.after(store.enter());
  await settle();
  assert.equal(store.deviceNoticeVisible, false);
  assert.equal(calls.some(([name]) => name === 'alert'), false);
  const next = await harness();
  t.after(next.store.enter());
  await settle();
  assert.equal(next.store.deviceNoticeVisible, true);
  assert.equal(next.store.neverShowDeviceNoticeAgain, true);
});

test('starting, resuming and downloading never show a device toast', async t => {
  const { store, calls, prefs, choice, state } = await harness();
  choice.installed = { model: choice.entry };
  prefs.processingDevice = 'cpu';
  const paused = { ...completed(1, ['Piano']), status: 'paused', model: { model: 'medium', sha256: choice.entry.sha256 } };
  state.drafts[0].versions.push(paused);
  t.after(store.enter());
  await settle();
  store.dismissDeviceNotice();
  await store.run('download', store.selected);
  await store.run('convert', store.selected, paused);
  await store.run('convert', store.selected);
  assert.deepEqual(calls.filter(([kind]) => kind === 'run').map(([, req]) => req.versionId),
    [undefined, paused.id, undefined]);
  assert.equal(calls.some(([name]) => name === 'notice'), false);
  assert.equal(store.deviceNoticeVisible, false);
});

test('a fresh import renders the returned waveform and rechecks the recording on reopen', async () => {
  const waveform = { peaks: [[-0.25, 0.5]], peakBinUs: 10000, linkError: null };
  const reads = [];
  const { store, converter } = await harness({
    importAudio: async () => ({ ids: ['two'], errors: [], waveform }),
    waveform: async id => { reads.push(id); return { ...waveform, linkError: 'File moved' }; },
  });
  await store.importAudio(['two.webm']);
  assert.equal(store.draft.id, 'two');
  assert.deepEqual(store.waveform, waveform);
  assert.deepEqual(reads, []);
  assert.equal(store.transport.available, true);
  converter.importAudio = async () => ({ ids: ['two'], errors: [] });
  const recheck = Promise.withResolvers();
  const read = converter.waveform;
  converter.waveform = async id => {
    await recheck.promise;
    return read(id);
  };
  const reopening = store.importAudio(['two.webm']);
  await settle();
  assert.deepEqual(store.waveform, waveform, 'keep the previous peaks visible during the link check');
  recheck.resolve();
  await reopening;
  assert.deepEqual(reads, ['two']);
  assert.equal(store.transport.available, false);
  assert.equal(store.error, 'File moved');
});

test('a missing imported draft cannot lend its waveform to the fallback selection', async () => {
  const { store } = await harness({
    importAudio: async () => ({ ids: ['gone'], errors: [], waveform: { peaks: [[-1, 1]], linkError: null } }),
  });
  await store.importAudio(['gone.webm']);
  assert.equal(store.draft.id, 'one');
  assert.equal(store.waveform.id, 'one');
});

test('reopening a draft checks moved and restored source files without losing its instrument choices', async t => {
  let linkError = null;
  let reads = 0;
  const { store } = await harness({
    waveform: async id => { reads++; return { id, linkError, peaks: [] }; },
  });
  await store.importAudio(['two.webm']);
  store.instruments = ['piano'];
  store.manualTargets = true;
  assert.equal(store.transport.available, true);
  linkError = 'File moved';
  t.after(store.enter());
  await settle();
  assert.equal(store.transport.available, false);
  assert.equal(store.error, 'File moved');
  await store.refresh(true);
  assert.equal(reads, 2, 'checking the model list should not reload audio');
  linkError = null;
  await store.importAudio(['two.webm']);
  assert.equal(reads, 3);
  assert.equal(store.error, '');
  assert.equal(store.transport.available, true);
  assert.deepEqual([...store.instruments], ['piano']);
  assert.equal(store.manualTargets, true);
});

test('waveform, piano roll and seekbar scrubs restart the preview once on release', async t => {
  const { store, calls } = await harness();
  const preview = store.transport;
  t.after(() => preview.pause());
  await store.importAudio(['two.webm']);
  await preview.togglePlay();
  await settle();
  preview.beginScrub();
  for (const value of [1, 2, 3]) preview.seek(value);
  await settle();
  assert.equal(preview.isPlaying, false);
  preview.endScrub();
  await settle();
  for (const value of [4, 5]) preview.seek(value, { immediate: false });
  await settle();
  preview.seek(5.5, { immediate: true });
  await settle();
  preview.seek(7);
  await settle();
  assert.equal(preview.isPlaying, false);
  assert.deepEqual(calls.filter(([name]) => name === 'play'), [
    ['play', 'two', 0], ['play', 'two', 3000000], ['play', 'two', 5500000],
  ]);
  assert.equal(calls.filter(([name]) => name === 'stop').length, 3);
});

test('the preview clock smooths small audio block corrections and applies seeks immediately', async t => {
  const { store } = await reviewHarness({
    preview: async (_, req) => ({ playing: req.action !== 'stop', positionUs: req.startUs ?? 90_000 }),
  });
  const player = store.transport;
  t.after(() => player.pause());
  let now = 1000;
  t.mock.method(performance, 'now', () => now);
  await player.togglePlay();
  await settle();
  clearTimeout(player.timer);
  now += 100;
  assert.equal(player.getAnimatedTime(), 0.1);
  player.send({ action: 'position' });
  await settle();
  assert.equal(player.currentTimeSeconds, 0.09);
  assert.equal(player.getAnimatedTime(), 0.1, 'a position reply does not move the needle backward');
  now += 45;
  assert.ok(Math.abs(player.getAnimatedTime() - 0.14) < 0.00001);
  now += 45;
  assert.equal(player.getAnimatedTime(), 0.18);
  player.seek(3);
  assert.equal(player.getAnimatedTime(), 3);
  await settle();
  player.confirm(3_030_000);
  now += 100;
  assert.equal(player.getAnimatedTime(), 3.03);
});

test('preview speed follows the selected version, clock and seek without changing the active song', async t => {
  const sent = [];
  const { store, playbackStore } = await reviewHarness({
    preview: async (_, request) => {
      sent.push(request);
      return { playing: request.action !== 'stop', positionUs: request.startUs ?? 0 };
    },
  });
  const player = store.transport;
  t.after(() => player.pause());
  const original = structuredClone(playbackStore);
  let now = 1000;
  t.mock.method(performance, 'now', () => now);
  player.setPlaybackSpeed(0.5);
  await player.togglePlay();
  await settle();
  clearTimeout(player.timer);
  assert.equal(sent[0].speed, 0.5);
  now += 100;
  player.setPlaybackSpeed(2);
  assert.equal(player.getAnimatedTime(), 0.05);
  now += 100;
  assert.equal(player.getAnimatedTime(), 0.25);
  await settle();
  assert.deepEqual(sent[1], { action: 'speed', speed: 2 });
  player.seek(2);
  await settle();
  assert.equal(sent.at(-1).speed, 2);
  assert.equal(sent.at(-1).startUs, 2_000_000);
  const draft = store.draft;
  await store.select(draft, 'version-1');
  await settle();
  assert.equal(sent.at(-1).speed, 1);
  player.setPlaybackSpeed(0.75);
  await store.select(draft, 'version-2');
  await settle();
  assert.equal(sent.at(-1).speed, 2);
  await store.select(store.drafts[0]);
  assert.equal(player.playbackSpeed, 1);
  player.setPlaybackSpeed(1.25);
  await player.togglePlay();
  await settle();
  assert.equal(sent.at(-1).speed, 1.25);
  assert.equal(sent.at(-1).versionId, undefined);
  await store.select(draft, 'version-1');
  assert.equal(player.playbackSpeed, 0.75);
  assert.deepEqual(playbackStore, original);
});

test('preview Loop repeats a natural finish with the same mix and leaves manual jumps alone', async t => {
  const plays = [];
  const { store } = await reviewHarness({
    preview: async (_, req) => {
      if (req.action === 'play') plays.push(req);
      return { playing: req.action === 'play', positionUs: req.startUs ?? 6_999_984 };
    },
  });
  const player = store.transport;
  t.after(() => player.pause());
  assert.equal(player.looping, false);
  await store.openComparison();
  store.updatePart(2, { volume: 0.42 });
  player.setMix(73);
  player.looping = true;
  player.setPlaybackSpeed(1.75);
  player.seek(3);
  await player.togglePlay();
  await settle();
  clearTimeout(player.timer);
  player.send({ action: 'position' });
  await settle();
  assert.equal(player.isPlaying, true);
  assert.deepEqual(plays.map(req => req.startUs), [3_000_000, 0]);
  assert.deepEqual(plays[1].extraVersionIds, ['version-1']);
  assert.equal(plays[1].speed, 1.75);
  assert.deepEqual(plays[1].mix, { midiPercent: 73, levels: [1, 1, 0.42] });
  player.seek(player.durationSeconds, { immediate: true });
  await settle();
  assert.equal(player.currentTimeSeconds, 7);
  assert.equal(player.isPlaying, false);
  assert.equal(plays.length, 2);
  player.seek(0, { immediate: true });
  assert.equal(player.currentTimeSeconds, 0);
  player.looping = false;
  await player.togglePlay();
  await settle();
  clearTimeout(player.timer);
  player.send({ action: 'position' });
  await settle();
  assert.equal(player.isPlaying, false);
  assert.equal(player.currentTimeSeconds, 7);
  assert.equal(plays.length, 3);
});

test('a delayed end-of-preview reply cannot loop after a stop', async t => {
  const end = Promise.withResolvers();
  const calls = [];
  const { store } = await reviewHarness({
    preview: async (_, req) => {
      calls.push(req.action);
      return req.action === 'position' ? end.promise : { playing: req.action === 'play', positionUs: 0 };
    },
  });
  const player = store.transport;
  t.after(() => player.pause());
  player.looping = true;
  await player.togglePlay();
  await settle();
  clearTimeout(player.timer);
  player.send({ action: 'position' });
  await settle();
  const stopped = player.pause();
  end.resolve({ playing: false, positionUs: 7_000_000 });
  await stopped;
  assert.equal(player.isPlaying, false);
  assert.deepEqual(calls, ['play', 'position', 'stop']);
});

test('switching drafts drops an old decoder reply and preserves the new waveform', async t => {
  const pending = Promise.withResolvers();
  const sent = [];
  const { store } = await harness({ preview: (id, request) => {
    sent.push([id, request.action]);
    return request.action === 'play' ? pending.promise : { playing: false, positionUs: 0 };
  } });
  t.after(() => store.transport.pause());
  await store.importAudio(['two.webm']);
  await store.transport.togglePlay();
  await settle();
  await store.select(store.drafts[0]);
  pending.resolve({ playing: true, positionUs: 1800000 });
  await settle();
  assert.deepEqual(sent, [['two', 'play'], ['two', 'stop']]);
  assert.equal(store.transport.isPlaying, false);
  assert.equal(store.transport.currentTimeSeconds, 0);
  assert.equal(store.waveform.id, 'one');
});

function completed(number, names) {
  return {
    id: 'version-' + number, number, status: 'complete', instruments: [],
    parts: names.map((name, i) => ({
      id: 'v' + number + '-' + i, name, controls: { volume: 1, save: true, muted: false, solo: false },
    })),
  };
}

async function reviewHarness(overrides) {
  const app = await harness(overrides);
  app.state.drafts[1].versions.push(completed(1, ['Piano']), completed(2, ['Bass', 'Drums']));
  await app.store.importAudio(['two.webm']);
  return app;
}

test('the player shows Transcribing only for the active recording and version during inference', async () => {
  const { store, uiStore, playbackStore } = await harness();
  uiStore.activeTab = 'converter';
  store.draft = recording('one');
  store.version = { id: 'v1', status: 'pending' };
  const run = { draftId: 'one', versionId: 'v1', stage: 'running', fraction: 0.4 };
  store.operation = run;
  assert.equal(store.playerTranscribing, true);
  for (const change of [
    { draftId: 'two' }, { versionId: 'v2' }, { stage: 'downloading' },
    { stage: 'paused' }, { stage: 'cancelling' }, { fraction: 1 },
  ]) {
    store.operation = { ...run, ...change };
    assert.equal(store.playerTranscribing, false);
  }
  playbackStore.isPlaying = true;
  store.draft = { ...store.draft }; // Refresh playerActive since the mock playback store isn't reactive.
  store.operation = run;
  assert.equal(store.playerTranscribing, false);
});

test('the Original/MIDI mix uses whole percentages for playback and live updates', async t => {
  const requests = [];
  const { store } = await reviewHarness({
    preview: async (_, request) => {
      requests.push(request);
      return { playing: request.action !== 'stop', positionUs: 0 };
    },
  });
  const player = store.transport;
  t.after(() => player.pause());
  player.setMix(55.80010095911157);
  assert.equal(player.midiPercent, 56);
  await player.togglePlay();
  await settle();
  assert.equal(requests[0].mix.midiPercent, 56);
  player.setMix(44.19989904088843);
  store.updatePart(0, { volume: 0.375 });
  await settle();
  assert.deepEqual(requests.filter(r => r.action === 'mix'), [
    { action: 'mix', mix: { midiPercent: 44, levels: [0.375, 1] } },
  ]);
});

test('Transcribe hides silent notes on the roll and timeline without dropping tracks or changing Save', async () => {
  const { store } = await reviewHarness();
  const roll = new presentation.ConverterRoll();
  const active = roll.render(scoreFor(store.draft, store.version), undefined, store.version.id, null);
  const display = (tracks = active) => roll.withMix(tracks, store.mixLevels);
  const visible = tracks => tracks.filter(track => !track.muted).map(track => track.index);
  const initial = display();
  store.updatePart(0, { volume: 0.42 });
  assert.equal(display(), initial, 'nonzero fader changes keep the cached canvas');
  store.updatePart(0, { muted: true });
  const muted = display();
  assert.deepEqual(visible(muted), [1]);
  assert.equal(appendedNotes(initial, muted), null, 'erase the old notes on both cached canvases');
  assert.equal(muted[0].notes, active[0].notes);
  assert.equal(muted[1], initial[1]);
  assert.equal(active[0].muted, false);
  assert.equal(store.review.count, 2);
  store.updatePart(1, { volume: 0 });
  assert.deepEqual(visible(display()), []);
  store.updatePart(1, { volume: 1 });
  store.updatePart(0, { muted: false });
  assert.deepEqual(visible(display()), [0, 1]);
  assert.equal(appendedNotes(muted, display()), null, 'unmute redraws the original notes');
  await store.openComparison();
  const combined = [...active, ...store.comparison.tracks];
  const saved = [...store.comparison.ids];
  store.updatePart(2, { solo: true });
  assert.deepEqual(visible(display(combined)), [2]);
  store.updatePart(0, { solo: true });
  assert.deepEqual(visible(display(combined)), [0, 2]);
  store.updatePart(0, { muted: true });
  assert.deepEqual(visible(display(combined)), [2]);
  assert.deepEqual(store.comparison.ids, saved);
  store.closeComparison();
  assert.deepEqual(visible(display()), [0, 1]);
  assert.equal(display()[0], initial[0]);
});

test('mix, mute, solo and zero volume are independent of the Save selection and Studio', async t => {
  const requests = [];
  const { store, playbackStore, calls } = await reviewHarness({
    preview: async (id, request) => {
      requests.push(request);
      return { playing: request.action !== 'stop', positionUs: request.startUs ?? 0 };
    },
  });
  const studio = structuredClone(playbackStore);
  const player = store.transport;
  t.after(() => player.pause());
  player.seek(3.25);
  await player.togglePlay();
  await settle();
  assert.equal(requests[0].startUs, 3_250_000);
  assert.equal(requests[0].versionId, 'version-2');
  assert.deepEqual(requests[0].mix, { midiPercent: 50, levels: [1, 1] });
  player.setMix(0);
  player.setMix(80);
  player.setMix(100);
  store.updatePart(1, { solo: true });
  assert.deepEqual(player.levels, [0, 1]);
  store.updatePart(0, { volume: 0 });
  store.updatePart(1, { muted: true });
  assert.deepEqual(player.levels, [0, 0]);
  await settle();
  assert.deepEqual(requests.filter(r => r.action === 'mix'), [
    { action: 'mix', mix: { levels: [0, 0], midiPercent: 100 } },
  ]);
  assert.equal(store.review.count, 2);
  await store.save('export');
  const saves = () => calls.filter(([name]) => name === 'save').map(([, r]) => r);
  assert.deepEqual(saves()[0], { action: 'save', draftId: 'two', versionId: 'version-2',
    destination: 'export', partIds: ['v2-0', 'v2-1'], allowSharing: false, title: 'converter.exportMidi' });
  await store.select(store.draft, 'version-1');
  await settle();
  const switched = requests.filter(r => r.action === 'play').at(-1);
  assert.equal(switched.versionId, 'version-1');
  assert.ok(switched.startUs >= 3_250_000 && switched.startUs <= 3_410_000);
  assert.deepEqual(switched.mix.levels, [1]);
  assert.equal(store.review.count, 1);
  store.updatePart(0, { save: false });
  assert.equal(store.review.count, 0);
  await store.save('songs');
  await store.save('export');
  assert.equal(saves().length, 1);
  await store.select(store.draft, 'version-2');
  assert.deepEqual(player.levels, [0, 0]);
  assert.equal(store.review.count, 2);
  store.updatePart(0, { save: false });
  await store.save('songs');
  assert.deepEqual(saves()[1].partIds, ['v2-1']);
  assert.equal(saves()[1].destination, 'songs');
  assert.deepEqual(playbackStore, studio);
});

test('saving waits for the most recent fader edit and a failed write keeps the selection for retry', async () => {
  const write = Promise.withResolvers();
  const order = [];
  const { store, calls } = await reviewHarness({
    review: async (_d, id, controls) => {
      order.push([id, controls[1].volume]);
      if (order.length === 1) await write.promise;
      else if (order.length === 2) throw Error('Disk full');
    },
  });
  store.updatePart(0, { save: false });
  await settle();
  store.updatePart(1, { volume: 0.25 }, true);
  const saving = store.save('export');
  await settle();
  assert.equal(store.review.saving, true);
  assert.equal(order.length, 1);
  write.resolve();
  await saving;
  assert.equal(store.review.saving, false);
  assert.equal(store.review.count, 1);
  assert.equal(store.review.controls[1].volume, 0.25);
  assert.deepEqual(calls.at(-1), ['error', 'converter.saveError', 'Error: Disk full']);
  assert.equal(calls.some(([name]) => name === 'save'), false);
  await store.save('songs');
  assert.deepEqual(order, [['version-2', 1], ['version-2', 0.25], ['version-2', 0.25]]);
  assert.deepEqual(calls.find(([name]) => name === 'save')[1].partIds, ['v2-1']);
});

test('warning and name collision choices preserve the review and retry only the requested selection', async () => {
  const sent = [];
  const { store, uiStore, calls } = await reviewHarness({
    save: async request => {
      sent.push(request);
      if (request.action === 'resolve') return request.keepBoth
        ? { kind: 'saved', path: 'two (2).mid' } : { kind: 'cancelled' };
      if (!request.allowSharing) return { kind: 'channelWarning' };
      return { kind: 'conflict', path: 'two.mid', token: 'pending' };
    },
  });
  const decisions = ['Cancelled', 'Confirmed', 'Cancelled', 'Confirmed', 'Confirmed'];
  uiStore.showActionDialog = async () => decisions.shift();
  store.updatePart(0, { save: false });
  await store.save('export');
  assert.equal(sent.length, 1);
  assert.equal(store.review.count, 1);
  await store.save('export');
  assert.deepEqual(sent[2], { ...sent[0], allowSharing: true });
  assert.deepEqual(sent[3], { action: 'resolve', token: 'pending', keepBoth: false });
  assert.equal(calls.some(([name]) => name === 'notice'), false);
  await store.save('export');
  assert.deepEqual(sent.at(-1), { action: 'resolve', token: 'pending', keepBoth: true });
  assert.equal(calls.at(-1)[1].message, 'two (2).mid');
  assert.equal(store.version.id, 'version-2');
  assert.equal(store.review.count, 1);
});

test('the shared play button exposes a changing action to accessibility clients during Converter review', () => {
  const path = new URL('../src/renderer/lib/components/Playback/MainPlaybackControl.svelte', import.meta.url);
  const source = readFileSync(path, 'utf8');
  const button = elementByClass(source, 'play-main-btn').split('>')[0];
  assert.match(button, /^<button\b/);
  // The global tooltip manager strips title and only copies its initial value
  // into an absent label. The button needs its own reactive accessible name.
  assert.match(button, /aria-label=\{playing \? t\('player.pause'\) : t\('player.play'\)\}/);
});

function loadCheckbox(icons = [], reduced = false) {
  return loadControl('Common/Checkbox.svelte', {
    WrappingText() {}, FluentIcon(_payload, { name, trigger, duration }) { icons.push({ name, trigger, duration }); },
    animationStore: { timing: 0.2 }, prefersReducedMotion: { current: reduced },
  });
}

test('instrument checkboxes keep independent masks and trigger the close animation only when unchecked', () => {
  const icons = [];
  const Checkbox = loadCheckbox(icons);
  const { body } = render(payload => {
    Checkbox(payload, { label: 'Piano', checked: true });
    Checkbox(payload, { label: 'Violin', checked: false });
  });
  const controls = body.match(/<label\b[\s\S]*?<\/label>/g);
  assert.equal(controls.length, 2);
  assert.match(controls[0], /<input[^>]*\bchecked\b/);
  assert.doesNotMatch(controls[1], /<input[^>]*\bchecked\b/);
  assert.deepEqual(icons.map(icon => icon.name), ['WindowClose', 'WindowClose']);
  assert.deepEqual(icons.map(icon => icon.trigger), [undefined, true]);
  assert.ok(Math.abs(icons[1].duration / 4 - 0.15) < 1e-6, 'the X starts drawing when the circle finishes closing');
  const ids = controls.map(control => {
    const [, id] = control.match(/<mask id="([^"]+)"/);
    assert.ok(control.includes(`mask="url(#${id})"`));
    return id;
  });
  assert.notEqual(ids[0], ids[1]);
});

test('checkboxes show the resting close icon immediately with reduced motion', () => {
  const icons = [];
  const { body } = render(loadCheckbox(icons, true), { props: { label: 'Violin', checked: false } });
  assert.match(body, /type="checkbox"/);
  assert.equal(icons[0].duration, 0);
});

const { models: defaultModels } = JSON.parse(readFileSync(new URL('../src-tauri/src/converter/models/muscriptor-manifest.json', import.meta.url), 'utf8'));

function loadModelRequirements(t) {
  return loadControl('Converter/ModelRequirements.svelte', {
    t, models: defaultModels, modelSize: presentation.modelSize, FluentIcon() {},
    SettingReveal: loadControl('Settings/SettingReveal.svelte', {}),
  });
}

function translateWith(locale) {
  return (key, params) => key.split('.').reduce((value, part) => value[part], locale)
    .replace(/\{(\w+)\}/g, (_, name) => params[name]);
}

test('version details summarize manual instruments and distinguish automatic and combined versions', () => {
  const version = { status: 'complete', notes: 2273, device: 'GPU', model: {}, instruments: [] };
  const details = (changes, active, locale = enUS) =>
    presentation.versionDetails({ ...version, ...changes }, active, translateWith(locale));
  assert.equal(details({}), '2273 notes · Auto · GPU');
  assert.equal(details({ instruments: ['piano'] }), '2273 notes · 1 Instrument · GPU');
  const manual = { instruments: ['piano', 'electric_bass', 'violin'], status: 'interrupted' };
  assert.equal(details(manual), 'Interrupted · 3 Instruments · GPU');
  assert.equal(details(manual, enUS.converter.running), 'Transcribing · 3 Instruments · GPU');
  assert.equal(details(manual, undefined, zhCN), '已中断 · 3 种乐器 · GPU');
  assert.equal(details({ model: null, device: '' }), '2273 notes');
});

test('transcription names follow stable numbers and keep the model or combined label separate', () => {
  const version = { ...completed(7, ['Piano']), model: {}, name: 'Medium' };
  const english = translateWith(enUS);
  const chinese = translateWith(zhCN);
  assert.equal(presentation.versionLabel(version, english), 'Transcription 7 · Medium');
  assert.equal(presentation.versionName(version, chinese), '转录 7');
  version.customName = 'Piano take';
  assert.equal(presentation.versionLabel(version, english), 'Piano take · Medium');
  assert.equal(presentation.versionName(version, chinese), 'Piano take');
  assert.equal(presentation.versionLabel({ ...version, model: null }, english), 'Piano take · Combined');
});

function loadPickerOption(FluentIcon) {
  return loadControl('Converter/PickerOption.svelte', {
    t: translateWith(enUS), FluentIcon, OverflowText(renderer, { text }) { renderer.push(text); },
  });
}

test('draft rows show only the discard action and hide it while the draft is in use', () => {
  const icons = [];
  const Option = loadPickerOption((_, { name }) => icons.push(name));
  const props = { label: 'Take.wav', description: '1:45', removeTitle: enUS.converter.discard };
  const active = render(Option, { props }).body;
  assert.doesNotMatch(active, /role="button"/);
  const idle = render(Option, { props: { ...props, onremove() {} } }).body;
  assert.match(idle, /Take\.wav[\s\S]*1:45[\s\S]*aria-label="Discard draft"/);
  assert.deepEqual(icons, ['Delete']);
});

test('the versions menu offers rename on every row and protects the active transcription from deletion', () => {
  const draft = recording('one');
  const version = { ...completed(2, ['Bass']), model: {}, name: 'Medium', customName: 'Bass take', status: 'pending' };
  draft.versions.push(completed(1, ['Piano']), version);
  const rows = [];
  const Menu = loadControl('Converter/VersionMenu.svelte', {
    ...presentation, t: translateWith(enUS), uiStore: {},
    converter: { operation: { versionId: version.id }, operationLabel: 'Transcribing', review: { saving: false } },
    Dropdown(renderer, { options, children, itemSnippet }) {
      children(renderer);
      for (const option of options) {
        rows.push({ label: option.label, icons: [] });
        itemSnippet(renderer, option);
      }
    },
    PickerLabel(_, { value }) { assert.equal(value, 'Bass take'); },
    PickerOption: loadPickerOption((_, { name }) => rows.at(-1).icons.push(name)),
  });
  const { body } = render(Menu, { props: { draft, version, rollWidth: 720 } });
  assert.equal(body.match(/aria-label="Rename transcription"/g)?.length, 2);
  assert.deepEqual(rows, [
    { label: 'Bass take · Medium', icons: ['Edit'] },
    { label: 'Transcription 1 · Combined', icons: ['Edit', 'Delete'] },
  ]);
});

test('renaming a version updates combined track sources without changing the audition or track picks', async () => {
  const { store, state, converter } = await reviewHarness();
  const draft = state.drafts[1];
  converter.renameVersion = async (draftId, versionId, name) => {
    assert.equal(draftId, draft.id);
    draft.versions.find(v => v.id === versionId).customName = name || undefined;
  };
  const Card = loadControl('Converter/TrackCard.svelte', {
    converter: store, t: translateWith(enUS), instrumentName: presentation.instrumentName,
    versionName: presentation.versionName, Button() {}, Slider() {},
  });
  const source = number => render(Card, { props: {
    track: { index: 0, notes: [] }, part: { name: 'Piano', source: number },
  } }).body;
  await store.openComparison();
  store.updatePart(0, { save: false });
  const ids = store.comparison.ids;
  const score = store.result;
  assert.match(source(1), /Transcription 1/);
  await store.renameVersion(draft.id, 'version-1', 'Piano take');
  assert.match(source(1), /Piano take/);
  assert.match(source(9), /Transcription 9/, 'a removed source still has its original number');
  assert.equal(store.version.id, 'version-2');
  await store.renameVersion(draft.id, 'version-2', 'Bass take');
  assert.equal(store.version.customName, 'Bass take');
  await store.renameVersion(draft.id, 'version-1', '');
  assert.match(source(1), /Transcription 1/);
  assert.equal(store.transport.versionId, 'version-2');
  assert.equal(store.result, score);
  assert.equal(store.comparison.expanded, true);
  assert.deepEqual(store.comparison.ids, ids);
});

test('model requirements start collapsed and compare both hardware tiers for each MuScriptor model', () => {
  const estimates = defaultModels.filter(model => model.engine === 'muscriptor.cpp');
  for (const locale of [enUS, zhCN]) {
    const t = translateWith(locale);
    const { body } = render(loadModelRequirements(t));
    const [, panel] = body.match(/aria-controls="([^"]+)" aria-expanded="false"/);
    assert.ok(body.includes(`id="${panel}"`));
    assert.match(body, /\binert\b[\s\S]*<table/);
    assert.ok(body.includes(locale.converter.minimum) && body.includes(locale.converter.recommended));
    const rows = body.match(/<tr\b[^>]*>\s*<th scope="row"[\s\S]*?<\/tr>/g);
    assert.equal(rows.length, estimates.length);
    for (const { name, bytes } of estimates) {
      const row = rows.find(row => row.includes(name));
      assert.ok(row.includes(presentation.modelSize(bytes)));
      assert.equal(row.match(/<td\b/g).length, 2);
    }
    assert.match(body, /16–32 GB/);
    assert.match(body, /8\+ GB/);
  }
});

test('the device notice puts the preference and the only action together in the shared footer', () => {
  const t = key => key.endsWith('DeviceHint') ? key + ' {settings}.' : key;
  const buttons = [];
  function Button(payload, props) {
    buttons.push(props);
    props.children?.(payload);
  }
  const ContentDialog = loadControl('Dialogs/ContentDialog.svelte', {
    t, Button, FluentIcon() {}, CustomScrollViewer(payload, { children }) { children(payload); },
  });
  const Notice = loadControl('Converter/DeviceNotice.svelte', {
    t, onMount() {}, ContentDialog, Button,
    SettingsPathText: loadControl('Text/SettingsPathText.svelte'),
    ModelRequirements: loadModelRequirements(t),
    InlineLink: loadControl('Common/InlineLink.svelte', {}),
    Checkbox: loadCheckbox(),
    converter: { neverShowDeviceNoticeAgain: true },
    settingsStore: { settings: { midiTranscription: { processingDevice: 'auto' } } },
  });
  const { body } = render(Notice);
  assert.match(body, /role="dialog"[\s\S]*converter\.autoDeviceHint/);
  assert.match(body, /converter\.modelRequirements[\s\S]*class="dialog-footer/);
  assert.match(body, /converter\.autoDeviceHint[\s\S]*<button[^>]*>[\s\S]*converter\.settings[\s\S]*<\/button>/);
  assert.match(body, /class="dialog-footer[\s\S]*class="footer-start[\s\S]*type="checkbox"[^>]*checked[\s\S]*converter\.proceed/);
  assert.equal(buttons.length, 1);
  assert.equal(buttons[0].variant, 'accent');
  const ordinary = render(ContentDialog, { props: { footer() {} } }).body;
  assert.match(ordinary, /class="dialog-footer/);
  assert.doesNotMatch(ordinary, /class="footer-start/);
});

test('dialogs with a dismissal in the footer omit the X and keep other header actions', () => {
  const uiStore = {};
  function Button(payload, props) {
    payload.push(props.icon ?? '');
    props.children?.(payload);
  }
  const ContentDialog = loadControl('Dialogs/ContentDialog.svelte', {
    uiStore, t: key => key, Button, FluentIcon() {}, CustomScrollViewer(payload, { children }) { children(payload); },
  });
  const ActionDialog = loadControl('Dialogs/ActionDialog.svelte', { uiStore, Button, ContentDialog });
  const custom = props => render(ContentDialog, { props }).body;
  const action = request => {
    uiStore.dialogData = request;
    return render(ActionDialog).body;
  };
  const footer = payload => payload.push('Dismiss');
  const topRight = payload => payload.push('View release');
  const standard = custom({ footer, topRight });
  assert.match(standard, /View release[\s\S]*Dismiss/);
  assert.doesNotMatch(standard, /WindowClose/);
  assert.match(custom({}), /WindowClose/);
  assert.match(custom({ footerStart: footer }), /WindowClose/);
  assert.match(custom({ footer, hideFooter: true }), /WindowClose/);
  assert.doesNotMatch(custom({ showCloseButton: false }), /WindowClose/);
  const confirmButton = { text: 'Pause and switch' };
  for (const text of ['Cancel', 'No', 'Review tracks', '取消']) {
    const body = action({ confirmButton, cancelButton: { text } });
    assert.ok(body.includes(text) && body.includes(confirmButton.text));
    assert.doesNotMatch(body, /WindowClose/);
  }
  assert.match(action({ confirmButton }), /WindowClose/);
  assert.match(action({ body: 'Notice' }), /WindowClose/);
  assert.match(action({ cancelButton: { text: 'Cancel' }, hideFooter: true }), /WindowClose/);
});

test('Transcribe highlights active notes in Song and MIDI, respecting mute, Solo, rests and pause', async t => {
  const { store } = await reviewHarness();
  const player = store.transport;
  t.after(() => player.pause());
  const Card = loadControl('Converter/TrackCard.svelte', {
    converter: store, t: key => key, instrumentName: presentation.instrumentName,
    Button() {}, Slider() {},
  });
  function lit() {
    return store.mixControls.flatMap((_, index) => {
      const { body } = render(Card, { props: {
        track: { index, notes: [] }, part: { name: 'Piano' }, highlight: 0,
      } });
      return /class="track [^"]*\bplaying\b/.test(body) ? [index] : [];
    });
  }
  const held = (...ids) => player.updateActiveTracks(new Set(ids));
  held(0);
  assert.deepEqual(lit(), [], 'a selected or paused card is not sounding');
  await player.togglePlay();
  await settle();
  held(0, 1);
  assert.deepEqual(lit(), [0, 1]);
  held(1);
  assert.deepEqual(lit(), [1]);
  held();
  assert.deepEqual(lit(), [], 'a rest clears the last note');
  held(0, 1);
  player.setMix(0);
  assert.deepEqual(lit(), [0, 1], 'Song only still follows the detected notes');
  player.setMix(50);
  store.updatePart(0, { muted: true });
  assert.deepEqual(lit(), [1]);
  store.updatePart(0, { muted: false, save: false });
  assert.deepEqual(lit(), [0, 1], 'Save does not affect playback');
  await store.openComparison();
  held(0, 2);
  assert.deepEqual(lit(), [0, 2]);
  store.updatePart(2, { solo: true });
  assert.deepEqual(lit(), [2]);
  player.beginScrub();
  held(2);
  assert.deepEqual(lit(), []);
  player.endScrub();
  held(2);
  assert.deepEqual(lit(), [2]);
  await player.pause();
  assert.deepEqual(lit(), []);
});

test('mute and solo zero the fader and restore previous levels independently, including in Combine', async () => {
  const { store } = await reviewHarness();
  let mute, slider;
  const Card = loadControl('Converter/TrackCard.svelte', {
    converter: store, t: key => key, instrumentName: presentation.instrumentName,
    Button(_, props) {
      if (['converter.mute', 'converter.unmute'].includes(props.ariaLabel)) mute = props;
    },
    Slider(_, props) { slider = props; },
  });
  function check(level, manuallyMuted = level === 0) {
    const { body } = render(Card, { props: { track: { index: 0, notes: [] }, part: store.version.parts[0] } });
    assert.equal(slider.value, level);
    assert.equal(slider.disabled, store.hasSolo && !store.mixControls[0].solo);
    assert.ok(body.includes(level + '%'));
    assert.equal(mute.pressed, manuallyMuted);
    assert.equal(mute.colorMode, level === 0 ? 'danger' : 'default');
    assert.equal(store.transport.levels[0], level / 100);
    assert.equal(store.mixControls[0].save, true);
  }
  store.updatePart(0, { volume: 0.42 });
  check(42);
  store.updatePart(1, { solo: true });
  check(0, false);
  assert.equal(store.mixControls[0].volume, 0.42);
  store.updatePart(1, { solo: false });
  check(42);
  mute.onclick();
  check(0);
  await store.openComparison();
  check(0);
  mute.onclick();
  check(42);
  store.updatePart(2, { solo: true });
  check(0, false);
  store.updatePart(1, { solo: true });
  store.updatePart(2, { solo: false });
  check(0, false);
  store.updatePart(1, { solo: false });
  check(42);
  mute.onclick();
  check(0);
  store.updatePart(2, { solo: true });
  store.updatePart(2, { solo: false });
  check(0);
  slider.oninput(35);
  check(35);
  slider.onchange(0);
  check(0);
  mute.onclick();
  check(100);
  store.closeComparison();
  check(0);
  mute.onclick();
  check(42);
});

test('Transcription anchors MIDI blocks at the output funnel and separates glide from settling', () => {
  const filename = 'Converter/TranscriptionMark.svelte';
  const Mark = loadControl(filename, {});
  const { body } = render(Mark, { props: { paused: false } });
  const output = body.slice(body.indexOf('<g class="midi'));
  assert.match(output, /<g transform="translate\(278 0\)"[^>]*>\s*(?:<!--.*?-->)?\s*<g class="block[^"]*"[^>]*><rect/);

  // Combining translate and transform on one SVG element can render at x=0
  // in Chromium even when its computed position is correct.
  const source = readFileSync(new URL(`../src/renderer/lib/components/${filename}`, import.meta.url), 'utf8');
  const { css } = compile(source, { filename, generate: 'client', css: 'external' });
  assert.match(css.code, /\.block\.[\w-]+\s*\{[^}]*animation-name:\s*[\w-]+-eject,/);
  assert.match(css.code, /\.block\.[\w-]+ rect[^{]*\{[^}]*animation-name:\s*[\w-]+-settle;/);
});

test('the Transcription sidebar opens the correct panel without mounting hidden controls', () => {
  const SidebarPanels = loadControl('Sidebar/SidebarPanels.svelte', { untrack: fn => fn() });
  const rendered = [];
  const converter = { targets: [], version: null };
  const Instruments = loadControl('Converter/Instruments.svelte', {
    SidebarPanels, t: key => key, converter,
    SlidingTabs(_, { tabs, value }) {
      assert.deepEqual(tabs.map(tab => tab.icon), ['Faders', 'Guitar']);
      rendered.push(value);
    },
    TrackReview() { rendered.push('review'); },
    ToggleSwitch() { rendered.push('detection'); },
    Button() {},
  });
  const draw = hasNotes => {
    rendered.length = 0;
    return render(Instruments, { props: { tracks: [], hasNotes } }).body;
  };
  assert.match(draw(false), /class="selector[^"]*" inert/);
  assert.deepEqual(rendered, ['targets', 'detection']);
  assert.match(draw(true), /class="heading[^"]*" inert/);
  assert.deepEqual(rendered, ['tracks', 'review']);

  // A blank render array during an async restore must not switch panels.
  converter.version = { id: 'v1', status: 'complete', notes: 32 };
  assert.match(draw(false), /class="heading[^"]*" inert/);
  assert.deepEqual(rendered, ['tracks', 'review']);
  converter.error = 'Missing score';
  assert.match(draw(false), /class="selector[^"]*" inert/);
  converter.error = '';
  converter.version = { id: 'v2', status: 'interrupted', notes: 7, checkpoint: { progressive: true } };
  assert.match(draw(false), /class="heading[^"]*" inert/);

  converter.version = { id: 'v3', status: 'pending', notes: 0 };
  converter.operation = { live: { revision: 1, notes: 7 } };
  converter.operationMatchesSelection = false;
  assert.match(draw(false), /class="selector[^"]*" inert/);
  converter.operationMatchesSelection = true;
  converter.result = { tracks: [] };
  assert.match(draw(false), /class="heading[^"]*" inert/);
  assert.deepEqual(rendered, ['tracks', 'review']);
  converter.operation.live.notes = 0;
  assert.match(draw(false), /class="selector[^"]*" inert/);
  assert.deepEqual(rendered, ['targets', 'detection']);
});

test('restoring a non-default Studio tab starts at its panel without replaying a slide', () => {
  const SidebarPanels = loadControl('Sidebar/SidebarPanels.svelte', { untrack: fn => fn() });
  const tabs = ['tracks', 'settings', 'markers'].map(id => ({ id }));
  for (const { id: value } of tabs) {
    const mounted = [];
    const { body } = render(SidebarPanels, { props: { tabs, value, children(_, id) { mounted.push(id); } } });
    assert.deepEqual(mounted, [value]);
    assert.equal(body.match(/\binert\b/g)?.length, tabs.length - 1);
  }
});

function loadPlaybackPanel({ store, uiStore, playbackStore, discoveryPreviewStore }, PlayPauseIcon = () => {}) {
  Object.assign(playbackStore, { queue: [], autoplayQueue: [], hasPlayableSong: true, loopMode: 'off' });
  return loadControl('Playback/MainPlaybackControl.svelte', {
    converterStore: store, uiStore, playbackStore, discoveryPreviewStore, animationStore: { isOff: true },
    formatTime, t: key => key, FluentIcon() {}, LoopIcon() {}, Seekbar() {}, PlayPauseIcon,
  });
}

test('only the transcription player waiting on ungenerated MIDI shows the three bars', async () => {
  const harness = await reviewHarness();
  const { store, uiStore, discoveryPreviewStore } = harness;
  const shapes = [];
  const Panel = loadPlaybackPanel(harness, (_renderer, { playing, waiting }) => {
    const action = playing ? 'pause' : 'play';
    shapes.push(waiting ? 'waiting/' + action : action);
  });
  function icons() {
    shapes.length = 0;
    void render(Panel).body;
    return shapes;
  }
  const player = store.transport;
  player.confirm(0);
  assert.deepEqual(icons(), ['play'], 'an idle draft is not generating notes');
  const run = { draftId: store.draft.id, versionId: store.version.id, stage: 'running', fraction: 0.3 };
  store.operation = { ...run, versionId: 'another-version' };
  assert.deepEqual(icons(), ['play']);
  store.operation = run;
  assert.deepEqual(icons(), ['waiting/play']);
  player.setMix(0);
  assert.deepEqual(icons(), ['play'], 'Song can play past the MIDI boundary');
  player.setMix(100);
  await player.togglePlay();
  assert.deepEqual(icons(), ['waiting/pause']);
  uiStore.activeTab = 'studio';
  assert.deepEqual(icons(), ['play', 'waiting/pause']);
  player.beginScrub();
  assert.deepEqual(icons(), ['play', 'play']);
  player.endScrub();
  player.confirm(4_000_000);
  assert.deepEqual(icons(), ['play', 'pause']);
  await player.pause();
  discoveryPreviewStore.isPlaying = true;
  assert.deepEqual(icons(), ['play', 'pause']);
});

test('leaving Transcription shows a mini button only until the preview is paused', async () => {
  const harness = await reviewHarness();
  const { store, uiStore, playbackStore, discoveryPreviewStore } = harness;
  const Panel = loadPlaybackPanel(harness);
  const actions = () => [...render(Panel).body.matchAll(/<button [^>]*class="(?:play-main-btn|preview-bubble-btn)[^>]*aria-label="([^"]+)"/g)]
    .map(match => match[1]);
  store.transport.confirm(0);
  assert.doesNotMatch(render(Panel).body, /<button [^>]*class="play-main-btn[^>]*disabled/);
  uiStore.activeTab = 'studio';
  assert.deepEqual(actions(), ['player.play'], 'an idle draft has no mini button');
  uiStore.activeTab = 'converter';
  await store.transport.togglePlay();
  assert.equal(store.transport.isPlaying, false);
  assert.deepEqual(actions(), ['player.pause']);
  uiStore.activeTab = 'studio';
  assert.deepEqual(actions(), ['player.play', 'converter.pausePreview']);
  assert.doesNotMatch(render(Panel).body, /<button [^>]*class="preview-bubble-btn[^>]*disabled/);
  assert.equal(store.playerActive, true);
  await store.transport.togglePlay();
  assert.deepEqual(actions(), ['player.play'], 'pausing while waiting for MIDI hides the mini button');
  await store.transport.togglePlay();
  store.transport.beginScrub();
  assert.equal(store.playerActive, true, 'dragging keeps the same preview timeline');
  assert.equal(actions().length, 2, 'scrubbing keeps the mini button in place');
  await store.transport.pause();
  assert.equal(store.playerActive, false);
  assert.deepEqual(actions(), ['player.play']);
  playbackStore.isPlaying = true;
  assert.deepEqual(actions(), ['player.pause']);
  playbackStore.isPlaying = false;
  discoveryPreviewStore.isPlaying = true;
  assert.deepEqual(actions(), ['player.play', 'discover.pausePreview']);
  discoveryPreviewStore.isPlaying = false;
  assert.deepEqual(actions(), ['player.play']);
  uiStore.activeTab = 'converter';
  assert.deepEqual(actions(), ['player.play']);
});

function renderTranscriptionStatus(store) {
  const Status = loadControl('Layout/TranscriptionStatus.svelte', {
    converterStore: store,
    t: (key, values) => key.split('.').reduce((part, name) => part[name], enUS)
      .replace(/\{(\w+)\}/g, (_, name) => values[name]),
    prefersReducedMotion: { current: false },
    GradientSweep(renderer, { visible, children, anchor }) {
      assert.equal(anchor, 'right');
      if (visible) children(renderer);
    },
  });
  return render(Status).body;
}

test('the player groups status, progress and elapsed time under the selected source, with Waiting beside the mix', async () => {
  const { store, uiStore, playbackStore, discoveryPreviewStore } = await reviewHarness();
  const player = store.transport;
  player.setMix(100);
  player.confirm(4_320_000);
  store.stream = { versionId: store.version.id };
  const run = { draftId: store.draft.id, versionId: store.version.id, stage: 'running', fraction: 0.673, device: 'GPU', elapsedMs: 22950 };
  store.operation = run;
  const Info = loadControl('Playback/SongInfoControl.svelte', {
    converterStore: store, playbackStore, discoveryPreviewStore,
    versionName: presentation.versionName,
    t: (key, values) => key === 'converter.version' ? translateWith(enUS)(key, values)
      : values ? [key, values.hours, values.minutes, values.seconds].filter(v => v !== undefined).join(' ') : key,
    animationStore: { isOff: true },
    prefersReducedMotion: { current: false },
    GradientSweep(renderer, { visible, children }) { if (visible) children(renderer); },
    FluentIcon(renderer, { name }) { renderer.push(name); },
    OverflowText(renderer, { text }) { renderer.push(text); },
  });
  assert.doesNotMatch(renderTranscriptionStatus(store), /<button/);
  const running = render(Info).body;
  assert.match(running, /Transcription[\s\S]*?converter\.transcribing/);
  const badgeParts = running.split('preview-badge-slot')[1].split('text-sweep-host badge-part');
  assert.equal(badgeParts.length, 4, 'Status, percentage and elapsed time each have their own sweep');
  assert.match(badgeParts[1], /badge-label[^>]*>converter\.transcribing</);
  assert.match(badgeParts[2], /badge-percent[^>]*>67%</);
  assert.match(badgeParts[3], /role="timer"[^>]*>converter\.elapsedSeconds 22</);
  assert.match(running, /Transcription 2 · MIDI[\s\S]*?badge-label[^>]*>converter\.transcribing[\s\S]*?67%[\s\S]*?role="timer"[^>]*>converter\.elapsedSeconds 22</);
  assert.doesNotMatch(running, /preview-status/);
  assert.match(running, /role="progressbar"[^>]*aria-valuenow="67"/);
  const progress = running.match(/--cover-progress:\s*([\d.]+)%/);
  assert.ok(progress && Math.abs(Number(progress[1]) - 67.3) < 0.01);
  store.operation = { ...run, fraction: 0 };
  assert.match(render(Info).body, /role="progressbar"[^>]*aria-valuenow="0"/);
  store.operation = run;
  assert.deepEqual(store.playerStatus, { percent: '67%', label: 'converter.transcribing', elapsedMs: 22950 });
  store.version = { ...store.version, customName: 'Bass take' };
  player.setMix(50);
  const combined = render(Info).body;
  assert.match(combined, /Bass take · converter\.audio \+ MIDI[\s\S]*?badge-percent[^>]*>67%/);
  assert.equal(combined.match(/>67%</g).length, 1);
  player.setMix(100);
  player.currentTimeSeconds = 4.32;
  await player.togglePlay();
  assert.equal(player.waiting, true);
  const waiting = render(Info).body;
  assert.match(waiting, /Bass take · MIDI[\s\S]*?class="waiting[^>]*>· converter\.waitingMidiShort[\s\S]*?badge-label[^>]*>converter\.transcribing[\s\S]*?67%[\s\S]*?converter\.elapsedSeconds 22</);
  for (const stage of ['verifying', 'loading', 'checking', 'uploading', 'pausing', 'paused']) {
    store.operation = { ...run, stage };
    const label = 'converter.' + stage + (stage === 'paused' ? '' : 'Short');
    assert.deepEqual(store.playerStatus, { percent: '67%', label, elapsedMs: 22950 });
    const row = render(Info).body;
    const [details, badge] = row.split('preview-badge-slot');
    assert.match(details, /Bass take · MIDI/);
    assert.ok(!details.includes(label));
    assert.ok(badge.includes(label));
    assert.match(badge, /badge-percent[^>]*>67%[\s\S]*?converter\.elapsedSeconds 22</);
    assert.doesNotMatch(row, /role="timer"|preview-status/);
    if (stage === 'verifying' || stage === 'loading' || stage.startsWith('paus')) assert.match(row, /role="progressbar"[^>]*aria-valuenow="67"/);
    else assert.doesNotMatch(row, /role="progressbar"/);
    assert.doesNotMatch(row, /GPU|readyThrough|waitingMidi|role="status"[^>]*(aria-label|title)=/);
  }
  await player.pause();
  store.operation = { ...run, stage: 'paused', reason: 'focus', unloaded: true };
  assert.equal(store.playerStatus.label, 'converter.paused');
  assert.match(render(Info).body, /role="progressbar"[^>]*aria-valuenow="67"/);
  store.operation = { ...run, stage: 'paused', reason: 'idle', remainingSeconds: 62 };
  assert.equal(store.playerStatus.label, 'converter.paused');
  assert.equal(store.operationLabel, 'converter.resumeIn');
  store.operation = { ...run, fraction: 1 };
  assert.equal(store.playerStatus.label, 'converter.transcribing');
  assert.equal(store.operationLabel, 'converter.finalizing');
  assert.equal(store.playerStatus.percent, '100%');
  const finalizing = render(Info).body;
  assert.match(finalizing, /role="progressbar"[^>]*aria-valuenow="100"/);
  assert.match(finalizing, /class="badge-label[^"]*">converter\.transcribing[\s\S]*?badge-percent[^>]*>100%/);
  assert.doesNotMatch(finalizing, /converter\.transcribed/);
  for (const other of [{ draftId: 'one' }, { versionId: 'version-1' }, { draftId: null }]) {
    store.operation = { ...run, ...other };
    assert.equal(store.playerStatus, null);
    assert.doesNotMatch(render(Info).body, /preview-status|role="timer"|role="progressbar"/);
  }
  store.operation = run;
  uiStore.activeTab = 'studio';
  assert.equal(store.playerStatus, null);
  assert.doesNotMatch(render(Info).body, /role="progressbar"/);
  uiStore.activeTab = 'converter';
  store.operation = null;
  store.stream = null;
  player.confirm();
  assert.equal(store.playerStatus, null);
  assert.doesNotMatch(renderTranscriptionStatus(store), /<button/);
  // Opening an already saved version must not replay the completion animation.
  const done = render(Info).body;
  assert.match(done, /Transcription[\s\S]*?converter\.transcribed/);
  assert.match(done, /class="badge-label[^"]*">converter\.transcribed/);
  assert.doesNotMatch(done, /badge-percent|role="progressbar"|role="timer"|converter\.elapsedSeconds/);
  store.version = { ...store.version, elapsedMs: 3723999 };
  assert.match(render(Info).body, /converter\.transcribed[\s\S]*?converter\.elapsedHours 1 2 03</);
  for (const status of ['failed', 'stopped', 'paused']) {
    store.version = { ...store.version, status };
    assert.doesNotMatch(render(Info).body, /converter\.transcribed|preview-badge interrupted/);
  }
  for (const status of ['interrupted', 'pending']) {
    store.version = { ...store.version, status, elapsedMs: 63250, checkpoint: { fraction: 0.65 } };
    const interrupted = render(Info).body;
    assert.match(interrupted, /Transcription[\s\S]*?converter\.pending/);
    assert.match(interrupted, /class="preview-badge [^"]*interrupted[^"]*"[\s\S]*?badge-label[^>]*>converter\.pending[\s\S]*?badge-percent[^>]*>65%/);
    assert.match(interrupted, /converter\.elapsedMinutes 1 03</);
    assert.doesNotMatch(interrupted, /preview-status|role="timer"|converter\.transcribed/);
  }
  store.version = { ...store.version, status: 'paused' };
  assert.match(render(Info).body, /converter\.paused[\s\S]*?65%[\s\S]*?converter\.elapsedMinutes 1 03</);
  store.operation = { ...run, stage: 'loading', fraction: 0, elapsedMs: undefined };
  assert.match(render(Info).body, /converter\.loadingShort[\s\S]*?65%[\s\S]*?converter\.elapsedMinutes 1 03</);
  store.operation = { ...store.operation, versionId: undefined };
  assert.match(render(Info).body, /converter\.loadingShort[\s\S]*?badge-percent[^>]*>0%[\s\S]*?converter\.elapsedSeconds 0</);
  store.operation = null;
  store.version = { ...store.version, status: 'pending', checkpoint: undefined };
  assert.doesNotMatch(render(Info).body, /badge-percent/);
  store.operation = run;
  assert.doesNotMatch(render(Info).body, /converter\.pending|class="preview-badge [^"]*interrupted/);
  discoveryPreviewStore.isPlaying = true;
  assert.match(render(Info).body, /GlobeSearch[\s\S]*?discover\.previewing/);
  assert.doesNotMatch(render(Info).body, /badge-percent|converter\.elapsed/);
});

test('a waiting preview keeps the saved transcription status visible', async () => {
  const { store } = await reviewHarness();
  const player = store.transport;
  store.version = { ...store.version, status: 'paused', checkpoint: { fraction: 0.65 } };
  assert.equal(store.playerStatus.label, 'converter.paused');
  assert.equal(store.playerStatus.percent, '65%');
  player.confirm(3_000_000);
  player.currentTimeSeconds = 3;
  await player.togglePlay();
  assert.equal(player.waiting, true);
  assert.equal(store.playerStatus.label, 'converter.paused');
  await player.pause();
  assert.equal(store.playerStatus.label, 'converter.paused');
  store.version = { ...store.version, status: 'interrupted' };
  assert.equal(store.playerStatus.label, 'converter.pending');
  store.version = { ...store.version, status: 'complete' };
  player.confirm();
  assert.equal(store.playerStatus, null);
});

test('the title bar follows the active job only away from Transcribe', async () => {
  const { store, uiStore, discoveryPreviewStore } = await reviewHarness();
  const run = { draftId: store.draft.id, versionId: store.version.id, stage: 'running',
    fraction: 0.72, device: 'GPU', elapsedMs: 22950 };
  store.operation = run;
  assert.equal(store.transcriptionStatus, null);
  uiStore.activeTab = 'sheet';
  assert.equal(store.playerStatus, null);
  const title = renderTranscriptionStatus(store);
  assert.match(title, /converter\.transcribing • 72% • 22s/);
  assert.match(title, /class="status-content [^"]*working/);
  assert.match(title, /stroke-dashoffset="28"/);
  assert.match(title, /<span[^>]*>converter\.transcribing<\/span>/);
  for (const stage of ['verifying', 'loading', 'checking', 'uploading', 'pausing', 'paused']) {
    store.operation = { ...run, stage };
    const label = 'converter.' + stage + (stage === 'paused' ? '' : 'Short');
    assert.equal(store.transcriptionStatus.label, label);
    assert.equal(store.transcriptionStatus.working, !stage.startsWith('paus'));
    assert.ok(renderTranscriptionStatus(store).includes(label + ' • 72% • 22s'));
  }
  store.operation = { ...run, stage: 'paused', reason: 'idle', remainingSeconds: 62 };
  assert.equal(store.transcriptionStatus.label, 'converter.paused');
  assert.equal(store.operationLabel, 'converter.resumeIn');
  store.operation = { ...run, fraction: 1 };
  assert.equal(store.operationLabel, 'converter.finalizing');
  assert.match(renderTranscriptionStatus(store), /converter\.transcribing • 100% • 22s/);
  uiStore.activeTab = 'converter';
  assert.doesNotMatch(renderTranscriptionStatus(store), /<button/);
  uiStore.activeTab = 'sheet';
  store.operation = { ...run, draftId: 'one', versionId: 'other', fraction: 0.01, elapsedMs: 3680999 };
  assert.equal(store.operationMatchesSelection, false);
  assert.match(renderTranscriptionStatus(store), /converter\.transcribing • 1% • 1h 1m 20s/);
  discoveryPreviewStore.isPlaying = true;
  assert.match(renderTranscriptionStatus(store), /converter\.transcribing • 1% • 1h 1m 20s/);
  store.operation = { ...run, draftId: null, stage: 'downloading' };
  assert.equal(store.transcriptionStatus, null);
  assert.doesNotMatch(renderTranscriptionStatus(store), /<button/);
});

test('the title and version picker show transcription stages without trailing ellipses', async () => {
  const { store, uiStore } = await reviewHarness();
  uiStore.activeTab = 'sheet';
  assert.equal(enUS.converter.verifyingShort, 'Verifying Model');
  assert.equal(enUS.converter.loadingShort, 'Loading Model');
  for (const stage of ['starting', 'downloading', 'checking', 'uploading', 'verifying', 'loading',
    'running', 'pausing', 'paused', 'cancelling', 'deleting', 'finalizing']) {
    store.operation = { draftId: store.draft.id, stage: stage === 'finalizing' ? 'running' : stage,
      fraction: stage === 'finalizing' ? 1 : 0 };
    const key = store.transcriptionStatus.label.slice('converter.'.length);
    const versionKey = store.operationLabel.slice('converter.'.length);
    for (const locale of [enUS, zhCN]) {
      for (const label of [locale.converter[key], locale.converter[versionKey]]) {
        assert.ok(label);
        assert.doesNotMatch(label, /…|\.{3}/);
      }
    }
  }
});

test('the title bar restores each version’s saved clock and never borrows time for a new run', async () => {
  const { store, uiStore } = await reviewHarness();
  const saved = { ...store.version, model: { model: 'medium' }, elapsedMs: 63250, checkpoint: { fraction: 0.65 } };
  store.version = { ...saved, status: 'paused' };
  uiStore.activeTab = 'studio';
  assert.equal(store.transcriptionStatus, null);
  store.drafts = [{ ...store.draft, versions: [store.version] }];
  const run = { draftId: store.draft.id, versionId: saved.id, stage: 'loading', fraction: 0 };
  store.operation = run;
  assert.match(renderTranscriptionStatus(store), /converter\.loadingShort • 65% • 1m 03s/);
  store.operation = { ...run, versionId: undefined };
  assert.match(renderTranscriptionStatus(store), /converter\.loadingShort • 0% • 0s/);
  store.operation = { ...run, stage: 'running', elapsedMs: 64550, fraction: 0.68 };
  assert.match(renderTranscriptionStatus(store), /converter\.transcribing • 68% • 1m 04s/);
  store.operation = null;
  store.version = { ...saved, status: 'complete', elapsedMs: 65800, checkpoint: undefined };
  assert.equal(store.transcriptionStatus, null);
});

test('clicking the title status opens the active job across drafts and versions', async () => {
  const { store, state, uiStore } = await reviewHarness();
  uiStore.activeTab = 'sheet';
  state.drafts[0].versions.push(completed(3, ['Piano']), completed(4, ['Bass']));
  state.operation = store.operation = { draftId: 'one', versionId: 'version-3', stage: 'running', fraction: 0.4 };
  store.openTranscription();
  assert.equal(uiStore.activeTab, 'converter');
  await store.loading;
  assert.equal(store.draft.id, 'one');
  assert.equal(store.version.id, 'version-3');
  assert.equal(store.operationMatchesSelection, true);
  clearTimeout(store.pollTimer);
  const nav = readFileSync(new URL('../src/renderer/lib/components/Layout/NavigationDrawer.svelte', import.meta.url), 'utf8');
  assert.doesNotMatch(nav, /job-percent|job-progress|\bconverting\b/);
});

test('the bottom player swaps pedal, key and transpose for the responsive Transcription mix', async () => {
  const { store, uiStore, playbackStore } = await reviewHarness();
  Object.assign(playbackStore, { pedals: {}, effectiveTransposeMode: 'Smart', playbackSpeed: 1.25 });
  store.transport.setPlaybackSpeed(0.75);
  let slider;
  const buttons = new Map();
  const icons = [];
  const shared = {
    t: key => key, prefersReducedMotion: { current: false },
    GradientSweep(renderer, { visible, children }) { if (visible) children(renderer); },
    FluentIcon(_renderer, { name }) { icons.push(name); },
    Slider(_renderer, props) { if (props.ariaLabel === 'converter.mix') slider = props; },
  };
  let songIcon;
  const ComparisonMix = loadControl('Converter/ComparisonMix.svelte', {
    ...shared, converterStore: store,
    FluentIcon(renderer, props) { songIcon = props; renderer.push(props.name); },
    Button(renderer, props) { buttons.set(props.ariaLabel, props); props.children(renderer); },
  });
  const Panel = loadControl('Playback/AudioSettingsControl.svelte', {
    ...shared, ComparisonMix, uiStore, playbackStore, converterStore: store, gameStore: {}, PLAYBACK_SPEEDS: [],
    createDropdownState: () => ({ isOpen: false }), generateKeyOptions: () => [],
    getKeyNoteNameWithOctave: () => 'C3', onMount() {}, PedalIcon() {},
  });
  function draw(width) {
    uiStore.windowWidth = width;
    slider = undefined;
    icons.length = 0;
    buttons.clear();
    return render(Panel).body;
  }
  function checkCompactMix(songPressed, midiPressed) {
    const compact = draw(840);
    assert.doesNotMatch(compact, /converter\.(audio|midi)/);
    assert.equal(buttons.get('converter.audio').pressed, songPressed);
    assert.equal(buttons.get('converter.midi').pressed, midiPressed);
    assert.equal(songIcon.filled, songPressed);
    const midiIcon = compact.match(/MusicNote2[\s\S]*?(<svg[^>]*>)([\s\S]*?)<\/svg>/);
    assert.ok(midiIcon, 'Song uses the note on the left and MIDI uses the blocks on the right');
    assert.equal(midiIcon[2].match(/<rect\b/g)?.length, 3);
    assert.match(midiIcon[1], /stroke="currentColor"/);
    assert.match(midiIcon[1], midiPressed ? /fill="currentColor"/ : /fill="none"/);
  }
  const wide = draw(1400);
  assert.match(wide, /player\.speedTooltip \(0\.75x\)/);
  uiStore.activeTab = 'studio';
  assert.match(draw(1400), /player\.speedTooltip \(1\.25x\)/);
  uiStore.activeTab = 'converter';
  assert.match(draw(1400), /player\.speedTooltip \(0\.75x\)/);
  assert.doesNotMatch(wide, /pedal-btn|player.transposeSmart/);
  assert.match(wide, /converter\.audio[\s\S]*?converter\.midi/);
  assert.ok(icons.includes('TopSpeed') && icons.includes('Volume3'));
  assert.equal(slider.disabled, false);
  assert.equal(slider.formatValue(slider.value), '50% / 50%');
  checkCompactMix(false, false);
  buttons.get('converter.audio').onclick();
  assert.equal(store.transport.midiPercent, 0);
  checkCompactMix(true, false);
  buttons.get('converter.midi').onclick();
  assert.equal(store.transport.midiPercent, 100);
  checkCompactMix(false, true);
  slider.oninput(55.8);
  checkCompactMix(false, false);
  draw(1400);
  assert.equal(slider.formatTooltip(slider.value), '44% / 56%');
  store.transport.useVersion(undefined, [], true);
  checkCompactMix(true, false);
  assert.deepEqual([slider.disabled, slider.value], [true, 0]);
  store.transport.useVersion('version-2', [1, 1], false);
  checkCompactMix(false, true);
  assert.deepEqual([slider.disabled, slider.value], [true, 100]);
  assert.equal(store.transport.midiPercent, 56);
  uiStore.activeTab = 'studio';
  assert.match(draw(1400), /pedal-btn/);
  assert.ok(icons.includes('MusicNote1') && icons.includes('TransposeSmart'));
  assert.equal(slider, undefined);
});

test('a missing recording permits MIDI-only listening and linking to an existing song without playback', async t => {
  const played = [];
  const { store, uiStore, calls, playbackStore } = await reviewHarness({
    waveform: async () => ({ peaks: [], linkError: 'Recording moved' }),
    preview: async (_id, request) => { played.push(request); return { positionUs: 0, playing: true }; },
    save: async () => ({ kind: 'duplicate', songId: 'found', title: 'Already here' }),
  });
  t.after(() => store.transport.pause());
  assert.equal(store.transport.originalAvailable, false);
  assert.equal(store.transport.available, true);
  await store.transport.togglePlay();
  await settle();
  assert.equal(played[0].midiOnly, true);
  assert.equal(played[0].mix.midiPercent, 100);
  await store.save('songs');
  const notice = calls.at(-1)[1];
  assert.equal(notice.title, 'converter.alreadyAdded');
  notice.action.onClick();
  assert.equal(uiStore.requestedSongId, 'found');
  assert.equal(uiStore.activeTab, 'songs');
  assert.equal(playbackStore.currentTimeSeconds, 213);
  assert.equal(playbackStore.isPlaying, false);
});

test('an unreadable original waveform or note file leaves the other source usable', async () => {
  const missingWave = await reviewHarness({ waveform: async () => { throw Error('Missing waveform'); } });
  const { store, calls } = missingWave;
  assert.match(store.error, /Missing waveform/);
  assert.equal(store.transport.originalAvailable, false);
  assert.equal(store.transport.versionId, 'version-2');
  assert.equal(store.transport.available, true);
  await store.save('export');
  assert.equal(calls.at(-1)[1].title, 'converter.exported');

  const missingNotes = await reviewHarness({ result: async () => { throw Error('Missing notes'); } });
  assert.match(missingNotes.store.error, /Missing notes/);
  assert.equal(missingNotes.store.transport.available, true);
  assert.equal(missingNotes.store.transport.originalAvailable, true);
  assert.equal(missingNotes.store.transport.versionId, undefined);
  await missingNotes.store.save('songs');
  assert.equal(missingNotes.calls.some(([name]) => name === 'save'), false);
});

test('refreshing a saved score keeps the sidebar populated only for the same version', async () => {
  const { store, converter } = await reviewHarness();
  const previous = store.result;
  const refresh = store.select(store.draft, store.version.id);
  assert.equal(store.result, previous);
  await refresh;
  assert.notEqual(store.result, previous);
  const switching = store.select(store.draft, 'version-1');
  assert.equal(store.result, null);
  await switching;
  assert.equal(store.result.version, 'version-1');
  converter.result = async () => { throw Error('Missing notes'); };
  await store.select(store.draft, 'version-1');
  assert.equal(store.result, null);
});

test('a completed run cannot steal a version selected while its final snapshot was loading', async () => {
  const { store, state, converter, choice } = await reviewHarness();
  choice.installed = { model: choice.entry };
  const fetching = Promise.withResolvers();
  const data = Promise.withResolvers();
  converter.snapshot = () => { fetching.resolve(); return data.promise; };
  const job = store.run('convert', choice);
  await fetching.promise;
  await store.select(store.draft, 'version-1');
  state.drafts[1].versions.push(completed(3, ['Newer']));
  data.resolve(structuredClone(state));
  await job;
  assert.equal(store.draft.versions.length, 3);
  assert.equal(store.version.number, 1);
  assert.equal(store.result.version, 'version-1');
  assert.equal(store.operation, null);
});

async function combinePreview(result) {
  return (await harness({ result })).store.comparison;
}

const controlsFor = version => version.parts.map(part => part.controls);

function scoreFor(draft, version) {
  return {
    durationUs: draft.durationUs,
    tracks: version.parts.map((part, i) => ({ name: part.name, notes: [note((version.number + i) * 100_000)] })),
  };
}

test('the review footer keeps Edit unavailable and routes Export and Save to their destinations', () => {
  const buttons = [], saves = [];
  const version = completed(1, ['Piano']);
  const converter = {
    version, draft: { versions: [version] }, parts: version.parts, review: { count: 1 },
    comparison: { expanded: false }, save: destination => saves.push(destination),
  };
  const Review = loadControl('Converter/TrackReview.svelte', {
    converter, t: translateWith(enUS), onDestroy() {}, CustomScrollViewer() {},
    Button(renderer, props) { buttons.push(props); props.children(renderer); },
  });
  const { body } = render(Review, { props: { tracks: [{ index: 0 }] } });
  assert.match(body.replace(/<[^>]*>/g, ' ').trim(), /\bEdit\s+Export\s+Save$/);
  assert.deepEqual(buttons.map(({ icon, title, disabled }) => [icon, title, !!disabled]), [
    ['Edit', 'Send to MIDI editor\nWork in Progress', true],
    ['ArrowExportUp', 'Export MIDI', false],
    ['Save', 'Save to Songs', false],
  ]);
  assert.equal(buttons[0].onclick, undefined);
  buttons[1].onclick();
  buttons[2].onclick();
  assert.deepEqual(saves, ['export', 'songs']);
});

test('the Combine shortcut follows the active tracks and returns after Cancel', async () => {
  const { store } = await reviewHarness();
  const tracks = new presentation.ConverterRoll().render(store.result, undefined, store.version.id, null);
  let shortcut, header, inList;
  const Review = loadControl('Converter/TrackReview.svelte', {
    converter: store, t: translateWith(enUS), versionLabel: presentation.versionLabel,
    onDestroy() {}, animationStore: { isOff: true },
    CustomScrollViewer(renderer, { children }) {
      inList = true;
      children(renderer);
      inList = false;
    },
    TrackCard(renderer, { part }) { renderer.push(part.name); },
    StemsIcon(renderer) { renderer.push('Stems'); },
    Button(renderer, props) {
      if (inList) shortcut = props;
      if (props.ariaExpanded !== undefined) header = props;
      props.children(renderer);
    },
  });
  const draw = () => {
    shortcut = header = undefined;
    return render(Review, { props: { tracks } }).body;
  };
  assert.match(draw(), /Bass[\s\S]*Drums[\s\S]*Stems[\s\S]*Combine with other transcriptions/);
  assert.equal(header.title, 'Combine with other transcriptions');
  assert.equal(shortcut.disabled, false);
  shortcut.onclick();
  assert.equal(store.comparison.expanded, true);
  await settle();
  const expanded = draw();
  assert.doesNotMatch(expanded, /Combine with other transcriptions/);
  assert.match(expanded, /Piano/);
  assert.equal(header.title, 'Cancel');
  header.onclick();
  assert.match(draw(), /Combine with other transcriptions/);

  store.review.saving = true;
  draw();
  assert.equal(shortcut.disabled, true);
  store.review.saving = false;
  store.draft = { ...store.draft, versions: [store.version] };
  assert.doesNotMatch(draw(), /Combine with other transcriptions/);
});

test('Combine adds only other finished tracks to the roll and keeps choices in draft order', async () => {
  const draft = recording('one');
  const current = completed(2, ['Piano', 'Drums']);
  draft.versions.push(completed(1, ['Piano']), current, completed(3, []),
    { ...completed(4, ['Strings']), status: 'paused' }, completed(5, ['Piano']));
  draft.versions[0].parts[0].controls.save = false;
  current.parts[1].controls.save = false;
  const original = structuredClone(draft);
  const calls = [];
  const preview = await combinePreview(async (id, version) => {
    calls.push([id, version]);
    return scoreFor(draft, draft.versions.find(v => v.id === version));
  });
  const loading = preview.open(draft, current, controlsFor);
  assert.equal(preview.expanded, true);
  await loading;
  assert.deepEqual(calls.sort(), [['one', 'version-1'], ['one', 'version-5']]);
  const active = new presentation.ConverterRoll().render(scoreFor(draft, current), '#123456', current.id, null);
  const tracks = [...active, ...preview.tracks];
  assert.deepEqual(tracks.map(track => track.index), [0, 1, 2, 3]);
  assert.deepEqual(preview.tracks.map(track => track.notes[0].startMs).sort((a, b) => a - b), [100, 500]);
  assert.equal(new Set(tracks.map(track => track.color)).size, tracks.length);
  assert.equal(new Set(tracks.map(track => track.notes[0].id)).size, tracks.length);
  for (const track of tracks) assert.equal(track.notes[0].trackIndex, track.index);

  assert.deepEqual(preview.ids, ['v2-0', 'v5-0']);
  assert.equal(preview.canCreate, true);
  preview.update(2, { save: false });
  preview.update(1, { save: true });
  assert.equal(preview.canCreate, false);
  preview.update(3, { save: true });
  assert.deepEqual(preview.ids, ['v1-0', 'v2-0', 'v2-1']);
  assert.equal(preview.canCreate, true);
  preview.update(3, { save: false });
  assert.equal(preview.canCreate, false);
  assert.deepEqual(draft, original);
});

test('Combine reveals each version with usable controls while later versions are pending', async () => {
  const { store, converter } = await reviewHarness();
  const draft = store.draft;
  const newest = completed(3, ['Strings']);
  draft.versions[0].parts[0].controls.save = false;
  draft.versions.push(newest);
  const oldest = Promise.withResolvers();
  converter.result = (_, id) => id === newest.id ? scoreFor(draft, newest) : oldest.promise;
  const { comparison, transport } = store;
  const opening = store.openComparison();
  await settle();
  assert.equal(comparison.loading, true);
  assert.deepEqual(comparison.groups.map(g => g.version.id), ['version-3']);
  assert.deepEqual(comparison.tracks.map(track => track.index), [2]);
  assert.equal(comparison.controls.length, 3);
  assert.deepEqual(store.mixLevels, [1, 1, 1]);
  assert.deepEqual(transport.extraVersionIds, []);

  assert.deepEqual(comparison.ids, ['v2-0', 'v2-1', 'v3-0']);
  store.updatePart(1, { save: false });
  store.updatePart(2, { solo: true, volume: 0.35 });
  assert.deepEqual(transport.extraVersionIds, ['version-3']);
  assert.deepEqual(transport.levels, [0, 0, 0.35]);
  assert.deepEqual(comparison.ids, ['v2-0', 'v3-0']);
  assert.equal(comparison.canCreate, true);

  oldest.resolve(scoreFor(draft, draft.versions[0]));
  await opening;
  assert.equal(comparison.loading, false);
  assert.deepEqual(comparison.tracks.map(track => track.index), [2, 3]);
  assert.deepEqual(transport.extraVersionIds, ['version-3', 'version-1']);
  assert.deepEqual(transport.levels, [0, 0, 0.35, 0]);
  assert.deepEqual(comparison.ids, ['v2-0', 'v3-0']);
  assert.equal(comparison.canCreate, true);
  store.closeComparison();
  assert.deepEqual(transport.levels, [1, 1]);
  assert.deepEqual(transport.extraVersionIds, []);
});

test('closing Combine clears picks and late notes cannot leak into a reopened draft', async () => {
  const draft = recording('one');
  draft.versions.push(completed(1, ['Piano']), completed(2, ['Bass']));
  const next = recording('two');
  next.versions.push(completed(3, ['Piano']), completed(4, ['Bass']));
  const pending = Promise.withResolvers();
  const preview = await combinePreview(id => id === draft.id ? pending.promise : scoreFor(next, next.versions[1]));
  const loading = preview.open(draft, draft.versions[0], controlsFor);
  preview.update(0, { save: false });
  preview.close();
  assert.equal(preview.expanded, false);
  assert.deepEqual(preview.ids, []);
  await preview.open(next, next.versions[0], controlsFor);
  assert.deepEqual(preview.ids, ['v3-0', 'v4-0']);
  preview.update(0, { save: false });
  pending.resolve(scoreFor(draft, draft.versions[1]));
  await loading;
  assert.deepEqual(preview.tracks.map(track => track.notes[0].startMs), [400]);
  assert.deepEqual(preview.ids, ['v4-0']);
  preview.close();
  assert.deepEqual(preview.tracks, []);
});

test('Combine excludes unreadable and mismatched versions without losing valid tracks', async () => {
  const draft = recording('one');
  draft.versions.push(...[1, 2, 3, 4].map(n => completed(n, ['Piano'])));
  const preview = await combinePreview(async (_, id) => {
    if (id === 'version-2') throw Error('Missing result');
    const score = scoreFor(draft, draft.versions.find(v => v.id === id));
    if (id === 'version-3') score.durationUs++;
    return score;
  });
  await preview.open(draft, draft.versions[0], controlsFor);
  assert.deepEqual(preview.tracks.map(track => track.notes[0].startMs), [400]);
  assert.deepEqual(preview.extraVersionIds, ['version-4']);
  assert.equal(preview.controls.length, 2);
  assert.deepEqual(preview.ids, ['v1-0', 'v4-0']);
  preview.update(1, { save: false });
  assert.deepEqual(preview.ids, ['v1-0']);
  assert.equal(preview.canCreate, false);
  preview.update(1, { save: true });
  assert.equal(preview.canCreate, true);
});

test('Combine previews every version on one clock and restores the original mix on Cancel', async t => {
  const requests = [];
  const { store, calls } = await reviewHarness({
    preview: async (_, req) => {
      requests.push(req);
      return { playing: req.action !== 'stop', positionUs: req.startUs ?? 0 };
    },
  });
  const player = store.transport;
  t.after(() => player.pause());
  const source = structuredClone(store.review.controls);
  player.seek(2);
  await player.togglePlay();
  await settle();
  await store.openComparison();
  await settle();
  const changed = requests.filter(req => req.action === 'play').at(-1);
  assert.equal(changed.versionId, 'version-2');
  assert.deepEqual(changed.extraVersionIds, ['version-1']);
  assert.ok(changed.startUs >= 2_000_000);
  assert.deepEqual(changed.mix.levels, [1, 1, 1]);
  assert.deepEqual(store.comparison.ids, ['v1-0', 'v2-0', 'v2-1']);
  assert.equal(store.comparison.canCreate, true);
  store.updatePart(2, { solo: true, volume: 0.42 });
  await settle();
  assert.deepEqual(requests.at(-1).mix.levels, [0, 0, 0.42]);
  store.updatePart(2, { muted: true });
  store.updatePart(1, { save: false });
  await settle();
  assert.deepEqual(requests.at(-1).mix.levels, [0, 0, 0]);
  assert.deepEqual(store.comparison.ids, ['v1-0', 'v2-0']);
  assert.equal(store.comparison.canCreate, true);
  assert.deepEqual(store.review.controls, source);
  assert.ok(!calls.some(([kind]) => kind === 'review'));
  store.closeComparison();
  await settle();
  const restored = requests.filter(req => req.action === 'play').at(-1);
  assert.equal(restored.extraVersionIds, undefined);
  assert.equal(restored.versionId, 'version-2');
  assert.deepEqual(restored.mix.levels, [1, 1]);
  assert.ok(restored.startUs >= changed.startUs);
  assert.equal(store.comparison.expanded, false);
  assert.equal(store.review.count, 2);
});

test('Combine opens with the latest Save picks on every version and Cancel discards only temporary edits', async () => {
  const { store } = await reviewHarness();
  store.updatePart(0, { save: false });
  await store.select(store.draft, 'version-1');
  store.updatePart(0, { save: false });
  await store.openComparison();
  assert.deepEqual(store.comparison.ids, ['v2-1']);
  assert.equal(store.comparison.canCreate, false);
  store.updatePart(0, { save: true });
  store.updatePart(2, { save: false });
  store.closeComparison();
  assert.equal(store.review.count, 0);
  await store.openComparison();
  assert.deepEqual(store.comparison.ids, ['v2-1']);
});

test('switching versions while Combine is loading cannot replace the new mixer or notes', async () => {
  const { store, converter, state } = await reviewHarness();
  const late = Promise.withResolvers();
  const result = converter.result;
  converter.result = () => late.promise;
  const opening = store.openComparison();
  converter.result = result;
  await store.select(store.draft, 'version-1');
  late.resolve(scoreFor(state.drafts[1], state.drafts[1].versions[0]));
  await opening;
  assert.equal(store.comparison.expanded, false);
  assert.deepEqual(store.transport.extraVersionIds, []);
  assert.deepEqual(store.transport.levels, [1]);
  assert.equal(store.transport.versionId, 'version-1');
});

test('combining opens a fresh review without running the model or changing the source choices', async () => {
  const { store, state, converter, calls } = await reviewHarness();
  store.updatePart(0, { save: false });
  store.transport.seek(2.7);
  converter.combine = async (id, parts) => {
    assert.equal(id, 'two');
    assert.deepEqual(parts, ['v1-0', 'v2-0', 'v2-1']);
    assert.equal(calls.at(-1)[0], 'review');
    state.drafts[1].versions.push(completed(3, ['Piano', 'Bass', 'Drums']));
    return 'version-3';
  };
  await store.openComparison();
  for (const i of [2, 0, 1]) store.updatePart(i, { save: true });
  assert.equal(store.comparison.canCreate, true);
  await store.combine('two', store.comparison.ids);
  assert.equal(store.comparison.expanded, false);
  assert.deepEqual(store.transport.extraVersionIds, []);
  assert.equal(store.version.number, 3);
  assert.equal(store.review.count, 3);
  assert.equal(store.transport.currentTimeSeconds, 2.7);
  assert.equal(calls.some(([name]) => name === 'run'), false);
  await store.select(store.draft, 'version-2');
  assert.equal(store.review.count, 1);
  assert.equal(store.review.controls[0].save, false);
});

test('the Song and MIDI toggles switch between split and single waveforms without a blank view', () => {
  for (const source of ['original', 'midi']) {
    const other = source === 'original' ? 'midi' : 'original';
    assert.equal(toggleWaveform('both', source), other);
    assert.equal(toggleWaveform(other, source), 'both');
    assert.equal(toggleWaveform(source, source), other);
  }
});

test('scrolling preserves waveform contrast across bar boundaries and fractional display scales', () => {
  for (const ratio of [1, 1.25, 1.5, 1.75, 2, 2.5]) {
    // Follow the same stroke through several path rebuilds at subpixel intervals.
    const stroke = 10 * BAR_WIDTH + 1;
    let previous = stroke * ratio;
    for (let frame = 0; frame <= 256; frame++) {
      const scroll = frame / 16;
      const { offset, shift } = waveformPosition(scroll, ratio);
      assert.equal(offset % BAR_WIDTH, 0);
      assert.ok(shift <= 0 && shift > -BAR_WIDTH);
      const position = (stroke - offset + shift) * ratio;
      assert.ok(Math.abs(position - (stroke - scroll) * ratio) <= 0.500001);
      const movement = previous - position;
      assert.ok(Math.abs(movement) < 1e-6 || Math.abs(movement - 1) < 1e-6);
      previous = position;
    }
  }
});

test('waveform peaks use source seconds for both split and single displays', () => {
  const song = peakBars(1_000_000, 10_000, 30, 100, 3,
    i => i === 30 ? [-0.25, 0.75] : undefined);
  const midi = peakBars(1_000_000, 10_000, 30, 100, 3,
    i => i === 30 ? [-1, 0.5] : undefined);
  assert.equal(peakPath(song, midi, WAVE_BLEND.both), 'M1 9.5V57');
  assert.equal(peakPath(song, midi, WAVE_BLEND.original), 'M1 9.5V37.5');
  assert.equal(peakPath(song, midi, WAVE_BLEND.midi), 'M1 16V57');
  assert.equal(peakPath([], midi, WAVE_BLEND.original), '');
  assert.equal(peakPath(song, [], WAVE_BLEND.midi), '');
  // A toggle moves the endpoints of a single connected bar without squeezing either half.
  assert.equal(peakPath(song, midi, { song: 0.5, midi: 0, both: 0.5 }), 'M1 9.5V47.25');
  assert.equal(peakPath(song, midi, { song: 0, midi: 0.5, both: 0.5 }), 'M1 12.75V57');
  assert.equal(peakPath(song, midi, { song: 0.5, midi: 0.5, both: 0 }), 'M1 12.75V47.25');
});

test('missing MIDI tiles leave the correct time columns empty and never move Song peaks', () => {
  const song = peakBars(1_000_000, 10_000, 30, 100, 6, i => i === 30 ? [-0.25, 0.75] : undefined);
  const midi = peakBars(1_000_000, 10_000, 30, 100, 6, i => i === 33 ? [-1, 0.5] : undefined);
  assert.equal(peakPath(song, midi, WAVE_BLEND.both), 'M1 9.5V30M4 30V57');
  assert.equal(peakPath(song, midi, WAVE_BLEND.midi), 'M4 16V57');
  assert.equal(peakPath(song, midi, WAVE_BLEND.original), 'M1 9.5V37.5');
  const silence = peakBars(1_000_000, 10_000, 30, 100, 3, i => i === 30 ? [0, 0] : undefined);
  assert.equal(peakPath(silence, silence, WAVE_BLEND.both), 'M1 28V32');
  assert.equal(peakPath(silence, silence, WAVE_BLEND.original), 'M1 29V31');
});

test('MIDI mix changes ease in split and MIDI views and reverse from the displayed height', () => {
  const bars = peak => peakBars(30_000, 10_000, 0, 100, 3, () => peak);
  const song = bars([-0.5, 0.5]);
  const loud = bars([-1, 0.5]);
  const quiet = bars([0, 0]);
  assert.equal(easePeakChanges(loud, quiet, 0, 100, 200), true);
  assert.equal(peakPath(song, quiet, WAVE_BLEND.both, 100, 200), 'M1 16V57');
  assert.equal(peakPath(song, quiet, WAVE_BLEND.both, 200, 200), 'M1 16V35.13');
  assert.equal(peakPath(song, quiet, WAVE_BLEND.midi, 200, 200), 'M1 27.38V34.25');
  assert.equal(peakPath(song, quiet, WAVE_BLEND.both, 300, 200), 'M1 16V32');
  assert.equal(peakPath(song, quiet, WAVE_BLEND.midi, 150, 0), 'M1 29V31');
  const restored = bars([-1, 0.5]);
  assert.ok(easePeakChanges(quiet, restored, 0, 200, 200));
  for (const view of [WAVE_BLEND.both, WAVE_BLEND.midi]) {
    assert.equal(peakPath(song, restored, view, 200, 200), peakPath(song, quiet, view, 200, 200));
    assert.equal(peakPath(song, restored, view, 400, 200), peakPath(song, loud, view));
  }
  assert.equal(easePeakChanges(loud, bars([0, 0]), 0, 100, 0), false);
});

test('a pan or adjacent MIDI tile keeps the original easing clock and skips new columns', () => {
  const bars = (offset, value) => peakBars(90_000, 10_000, offset, 100, 3, () => [-value, value]);
  const faded = bars(0, 0);
  assert.ok(easePeakChanges(bars(0, 1), faded, 0, 100, 200));
  const panned = bars(3, 0);
  assert.equal(easePeakChanges(faded, panned, 1, 150, 200), false);
  assert.equal(peakPath([], panned, WAVE_BLEND.both, 200, 200), 'M1 30V35.13M4 30V32');
  assert.equal(peakPath([], panned, WAVE_BLEND.both, 300, 200), 'M1 30V32M4 30V32');
  assert.equal(easePeakChanges([], bars(0, 1), 0, 100, 200), false);
});

test('new waveform bins grow from the center independently without resampling or moving previous bars', () => {
  const reveal = { at: 100, firstMs: 30, lastMs: 60 };
  let reads = 0;
  const song = peakBars(60_000, 10_000, 0, 100, 6, () => [-0.5, 0.5]);
  const midi = peakBars(60_000, 10_000, 0, 100, 6, () => {
    reads++;
    return [-1, 0.5];
  }, bin => bin >= 3 ? reveal : undefined);
  assert.equal(peakPath(song, midi, WAVE_BLEND.both, 100, 200), 'M1 16V57M4 16V30');
  assert.equal(peakPath(song, midi, WAVE_BLEND.both, 200, 200), 'M1 16V57M4 16V53.63');
  assert.equal(peakPath(song, midi, WAVE_BLEND.midi, 200, 200), 'M1 16V57M4 17.75V53.63');
  assert.equal(peakPath(song, midi, WAVE_BLEND.both, 300, 200), 'M1 16V57M4 16V57');
  assert.equal(reads, 6);
});

test('the waveform and incoming notes sweep from left to right on the same source clock', () => {
  const notes = [360, 300, 330].map(startMs => ({ startMs }));
  const reveal = markIncoming(notes, 500);
  const song = peakBars(390_000, 10_000, 30, 100, 9, () => [-1, 1]);
  const midi = peakBars(390_000, 10_000, 30, 100, 9, () => [-1, 1], () => reveal);
  assert.equal(peakPath(song, midi, WAVE_BLEND.both, 550, 200), 'M1 3V45.61M4 3V30M7 3V30');
  for (const now of [600, 660, 700, 800, revealEnd(reveal, 200)]) {
    const path = peakPath(song, midi, WAVE_BLEND.both, now, 200);
    const heights = [...path.matchAll(/V([\d.]+)/g)].map(m => Number(m[1]) - 30);
    for (const note of notes) {
      const i = (note.startMs - 300) / 30;
      assert.ok(Math.abs(heights[i] - 27 * noteGrowth(note, now, 200)) < 0.006);
    }
  }
  assert.equal(peakPath([], midi, WAVE_BLEND.midi, 500, 0), 'M1 3V57M4 3V57M7 3V57');
});

test('returning to Transcription displays the retained score immediately and grows only new notes', () => {
  const old = { animate: true, affected: [] };
  const roll = new presentation.ConverterRoll(old);
  const score = { tracks: [{ notes: [note(0)], program: 1 }] };
  const initial = roll.render(score, undefined, 'v1', old);
  assert.equal(roll.reveal, undefined);
  assert.equal(noteGrowth(initial[0].notes[0], performance.now(), 250), 1);
  score.tracks[0].notes.push(note(500_000));
  const next = roll.render(score, undefined, 'v1', { animate: true, affected: [] });
  assert.ok(roll.reveal);
  assert.equal(noteGrowth(next[0].notes[0], roll.reveal.at, 250), 1);
  assert.equal(noteGrowth(next[0].notes[1], roll.reveal.at, 250), 0);
});

test('cached and restored waveform bins stay at full height while the next partial tile grows', () => {
  const waves = new WaveformReveals();
  const first = new Map([[0, new Array(800)]]);
  const partial = new Map([[1, new Array(200)]]);
  const view = { firstMs: 0, lastMs: 15000, at: 100 };
  assert.ok(waves.update(new Map(), first, view, 200));
  assert.equal(waves.update(new Map(), first, { ...view, at: 900 }, 200), undefined);
  assert.equal(waves.at(5), undefined);
  waves.reset(1000, 9_000_000);
  assert.equal(waves.update(new Map(), first, { ...view, at: 1100 }, 200, true), undefined);
  assert.ok(waves.update(first, partial, { ...view, at: 1200 }, 200));
  assert.equal(waves.at(899), undefined);
  assert.equal(waves.at(900).firstMs, 9000);
});

test('an incoming note batch shares its first frame across MIDI tiles, including trailing silence', () => {
  const waves = new WaveformReveals();
  const notes = [6000, 7500, 9000].map(startMs => ({ startMs }));
  const timing = markIncoming(notes, 500);
  waves.pair(timing, { firstMs: 6000, lastMs: 9600, at: 500 }, new Map());
  const previous = new Map([[0, new Array(600)]]);
  const partial = new Map([[0, new Array(800)]]);
  const complete = new Map([...partial, [1, new Array(160)]]);
  const view = { firstMs: 0, lastMs: 9600, at: 540 };
  waves.update(previous, partial, view, 200);
  assert.equal(noteGrowth(notes[0], 550, 200), 0);
  assert.equal(noteGrowth(notes[0], 1260, 200), 0);
  waves.update(partial, complete, { ...view, at: 1290 }, 200);
  assert.equal(waves.at(599), undefined);
  assert.equal(waves.at(600), timing);
  assert.equal(waves.at(959), timing);
  assert.equal(waves.at(960), undefined);
  assert.equal(timing.at, 1290);
  assert.equal(noteGrowth(notes[0], 1290, 200), 0);
  assert.equal(noteGrowth(notes[0], 1390, 200), 0.875);
  assert.ok(noteGrowth(notes[2], 1420, 200) > 0, 'the silent tail belongs to both sweeps');
  const bars = peakBars(9_600_000, 10_000, 600, 100, 360, () => [-1, 1], i => waves.at(i));
  const path = peakPath([], bars, WAVE_BLEND.midi, 1440, 200).split('M');
  for (const [i, note] of notes.entries()) {
    const h = Number(path[i * 50 + 1].split('V')[1]) - 30;
    assert.ok(Math.abs(h / 27 - noteGrowth(note, 1440, 200)) < 0.001);
  }
});

test('successive note batches keep independent sweeps when a live tile is extended or remixed', () => {
  const waves = new WaveformReveals();
  const first = markIncoming([{ startMs: 0 }], 100);
  const second = markIncoming([{ startMs: 1000 }], 180);
  const partial = new Map([[0, new Array(100)]]);
  const longer = new Map([[0, new Array(200)]]);
  waves.pair(first, { firstMs: 0, lastMs: 1000, at: 100 }, new Map());
  waves.update(new Map(), partial, { firstMs: 0, lastMs: 1000, at: 150 }, 200);
  waves.pair(second, { firstMs: 1000, lastMs: 2000, at: 180 }, partial);
  waves.update(partial, longer, { firstMs: 0, lastMs: 2000, at: 220 }, 200);
  waves.update(longer, new Map([[0, new Array(200)]]), { firstMs: 0, lastMs: 2000, at: 280 }, 200);
  assert.equal(waves.at(99), first);
  assert.equal(first.at, 150);
  assert.equal(waves.at(100), second);
  assert.equal(second.at, 220);
  waves.reset(300);
  assert.equal(waves.at(100), undefined);
});

test('stalled or abandoned waveform requests cannot keep the piano roll hidden', () => {
  const waves = new WaveformReveals();
  const note = { startMs: 0 };
  waves.pair(markIncoming([note], 100), { at: 100, firstMs: 0, lastMs: 1000 }, new Map());
  assert.equal(noteGrowth(note, 1300, 200), 1);
  const next = { startMs: 1000 };
  waves.pair(markIncoming([next], 1400), { at: 1400, firstMs: 1000, lastMs: 2000 }, new Map());
  waves.visible(2, 4, 1420);
  assert.equal(noteGrowth(next, 1520, 200), 0.875);
});

test('MIDI peaks arriving after the note animation still grow from left to right', () => {
  const waves = new WaveformReveals();
  const note = { startMs: 0 };
  const timing = markIncoming([note], 100);
  const span = { at: 100, firstMs: 0, lastMs: 1000 };
  waves.pair(timing, span, new Map());
  assert.equal(noteGrowth(note, 3000, 200), 1);
  waves.update(new Map(), new Map([[0, new Array(100)]]), { ...span, at: 3000 }, 200);
  const peaks = peakBars(1_000_000, 10_000, 0, 6, 6, () => [-1, 1], i => waves.at(i));
  assert.equal(peakPath([], peaks, WAVE_BLEND.midi, 3050, 200), 'M1 14.39V45.61');
  assert.equal(peakPath([], peaks, WAVE_BLEND.midi, 3340, 200), 'M1 3V57M4 3V57');
  assert.equal(noteGrowth(note, 3050, 200), 1);
});

test('a sweep covers only newly visible source time and keeps its position through scrolling and zoom', () => {
  const reveal = visibleReveal(0, 120_000, 300, 100, 300, 500);
  assert.deepEqual(reveal, { at: 500, firstMs: 3000, lastMs: 6000 });
  assert.equal(visibleReveal(7000, 8000, 300, 100, 300, 500), undefined);
  assert.equal(visibleReveal(0, 1000, 300, 100, 300, 500), undefined);
  assert.deepEqual(visibleReveal(4000, 5100, 300, 100, 300, 500), { at: 500, firstMs: 4000, lastMs: 5100 });
  const path = (x, zoom) => peakPath(peakBars(120_000_000, 10_000, x, zoom, 3, () => [-1, 1], () => reveal),
    [], WAVE_BLEND.original, 620, 200).split('M')[1];
  assert.equal(path(450, 100), path(900, 200));
});

test('full-scale waveforms leave headroom and retain the difference between nearby peaks', () => {
  const bars = peakBars(90_000, 10_000, 0, 100, 9, i =>
    i < 3 ? [-0.99, 0.99] : i < 6 ? [-1, 1] : [-1.4, 1.2]);
  for (const blend of Object.values(WAVE_BLEND)) {
    assert.equal(peakPath(bars, bars, blend), 'M1 3.26V56.74M4 3V57M7 3V57');
  }
});

test('MIDI waveform reuse survives a seek and remount and rechecks just the affected chunks', async () => {
  const cache = new MidiPeakCache();
  const calls = [];
  const hits = [];
  const show = (tiles, cached) => { if (cached) hits.push([...tiles.keys()]); };
  let view = new WaveformTiles(show, assert.fail);
  const score = { tracks: [
    { program: 1, notes: [note(0)] },
    { program: 2, notes: [note(19_000_000)] },
  ] };
  const source = { draft: 'draft', version: 'v1', extras: [] };
  const levels = [1, 1];
  let tracks = new presentation.ConverterRoll().render(score, undefined, 'v1', null);
  const load = () => view.source(async i => {
    calls.push(i);
    return [[-0.2, 0.2]];
  }, { cache, key: i => midiTileKey(source, i, 41_000_000, tracks, score.tracks, levels) });
  view.visible(0, 0);
  load();
  await settle();
  view.visible(2, 2);
  await settle();
  view.visible(0, 0);
  await settle();
  view.source();
  view = new WaveformTiles(show, assert.fail);
  view.visible(0, 2);
  load();
  await settle();
  assert.deepEqual(calls, [0, 2, 1]);
  assert.deepEqual(hits, [[0], [0, 2]], 'the remount publishes both cached sections together');
  levels[1] = 0.25;
  load();
  await settle();
  assert.deepEqual(calls.splice(0), [0, 2, 1, 2]);
  score.tracks[0].notes.push(note(7_600_000, 7_900_000));
  tracks = new presentation.ConverterRoll().render(score, undefined, 'v1', null);
  view.advance(41_000_000, [], true);
  await settle();
  assert.deepEqual(calls.splice(0), [0, 1], 'late attack and its release');
  const extra = { tracks: [{ program: 3, notes: [note(12_000_000)] }] };
  tracks.push(...new presentation.ConverterRoll().render(extra, undefined, 'combined', null, 2));
  source.extras.push('combined');
  levels.push(1);
  load();
  await settle();
  assert.deepEqual(calls.splice(0), [1], 'Combine adds sound to only the middle tile');
  source.extras.pop();
  levels.pop();
  tracks.pop();
  load();
  await settle();
  assert.deepEqual(calls, [], 'closing Combine reuses the prior mix');
});

test('returning to Transcribe restores cached bars immediately even while the first tile is rendering', async () => {
  const cache = new MidiPeakCache();
  const reuse = { cache, key: tile => String(tile) };
  const first = Promise.withResolvers();
  const last = Promise.withResolvers();
  const calls = [];
  const render = tile => { calls.push(tile); return tile === 0 ? first.promise : last.promise; };
  cache.put('1', [[-0.2, 0.2]]);
  cache.put('2', [[-0.3, 0.3]]);

  const previous = new WaveformTiles(() => {}, assert.fail);
  previous.visible(0, 0);
  previous.source(render, reuse);
  previous.source();

  let visible;
  const current = new WaveformTiles(tiles => visible = tiles, assert.fail);
  current.visible(0, 3, true);
  current.source(render, reuse);
  assert.deepEqual([...visible.keys()], [1, 2], 'a slow first section must not hold up the available bars');
  current.advance(32_000_000, [], true);
  first.resolve([[-0.1, 0.1]]);
  await settle();
  assert.deepEqual(calls, [0, 3], 'the remount and unchanged score recheck can share one render');
  assert.deepEqual([...visible.keys()], [1, 2], 'keep the cached bars while filling both gaps');
  last.resolve([[-0.4, 0.4]]);
  await settle();
  assert.deepEqual(visible.get(0), [[-0.1, 0.1]]);
  assert.equal(visible.size, 4);
});

test('background progress keeps the matching part of the last MIDI section until the longer one is ready', async () => {
  const source = { draft: 'draft', version: 'v1', extras: [] };
  for (const late of [false, true]) {
    const cache = new MidiPeakCache();
    const score = { tracks: [{ program: 1, notes: [note(16_100_000)] }] };
    const roll = new presentation.ConverterRoll();
    let tracks = roll.render(score, undefined, 'v1', null);
    const key = (tile, end = 40_000_000) => midiTileKey(source, tile, end, tracks, score.tracks, [1]);
    const restoredUs = 20_000_000;
    cache.put(key(2, restoredUs), Array(400).fill([-0.1, 0.1]));
    score.tracks[0].notes.push(note(late ? 19_000_000 : 21_000_000));
    tracks = roll.render(score, undefined, 'v1', null);

    const frames = [];
    const view = new WaveformTiles((tiles, cached) => frames.push([tiles.size, tiles.get(2)?.length, cached]), assert.fail);
    view.advance(40_000_000, [], true);
    view.visible(2, 4, true);
    view.source(async () => Array(800).fill([-0.2, 0.2]), { cache, key, restoredUs });
    assert.deepEqual(frames, late ? [] : [[1, 400, true]], 'late notes invalidate the old portion');
    await settle();
    assert.deepEqual(frames.at(-1), [3, 800, false]);
    assert.equal(frames.length, late ? 1 : 2);
  }
});

test('a MIDI render that finishes off page is reusable and a failed one can be retried', async () => {
  const cache = new MidiPeakCache();
  const reuse = { cache, key: tile => String(tile) };
  const first = Promise.withResolvers();
  const errors = [];
  const previous = new WaveformTiles(() => {}, error => errors.push(error));
  previous.visible(0, 0);
  previous.source(() => first.promise, reuse);
  previous.source();
  first.resolve([[-0.1, 0.1]]);
  await settle();

  let visible;
  const current = new WaveformTiles(tiles => visible = tiles, error => errors.push(error));
  current.visible(0, 1);
  current.source(async () => { throw Error('render interrupted'); }, reuse);
  assert.deepEqual(visible.get(0), [[-0.1, 0.1]]);
  await settle();
  assert.deepEqual(errors.map(error => error.message), ['render interrupted']);
  current.source(async () => [[-0.2, 0.2]], reuse);
  await settle();
  assert.deepEqual(visible.get(1), [[-0.2, 0.2]]);
});

test('opening a saved score reveals its first uncached viewport together and reuses it synchronously', async () => {
  const reuse = { cache: new MidiPeakCache(), key: String };
  const frames = [];
  const view = new WaveformTiles((tiles, cached) => {
    if (tiles.size) frames.push({ tiles: [...tiles.keys()], cached });
  }, assert.fail);
  const first = Promise.withResolvers();
  const last = Promise.withResolvers();
  const calls = [];
  view.visible(0, 2, true);
  const render = async tile => {
    calls.push(tile);
    return tile === 0 ? first.promise : tile === 1 ? [[-0.2, 0.2]] : last.promise;
  };
  view.source(render, reuse);
  view.advance(24_000_000, [], true);
  view.source(render, reuse);
  view.source(render, reuse);
  first.resolve([[-0.1, 0.1]]);
  await settle();
  assert.deepEqual(calls, [0, 1, 2]);
  assert.deepEqual(frames, []);
  last.resolve([[-0.3, 0.3]]);
  await settle();
  assert.deepEqual(frames, [{ tiles: [0, 1, 2], cached: false }]);
  view.source();
  view.source(assert.fail, reuse);
  assert.deepEqual(frames[1], { tiles: [0, 1, 2], cached: true });
});

test('replacing a mix or reloading its SoundFonts during a render discards the obsolete peaks', async () => {
  for (const change of ['mix', 'bank']) {
    const cache = new MidiPeakCache();
    const pending = Promise.withResolvers();
    const frames = [];
    const view = new WaveformTiles(tiles => frames.push(tiles.get(0)), assert.fail);
    view.visible(0, 0, true);
    view.source(() => pending.promise, { cache, key: () => 'original' });
    view.source(async () => [[-0.5, 0.5]], {
      cache: change === 'bank' ? new MidiPeakCache() : cache,
      key: () => change === 'mix' ? 'updated' : 'original',
    });
    pending.resolve([[-1, 1]]);
    await settle();
    assert.deepEqual(frames, [[[-0.5, 0.5]]], change);
  }
});

test('the MIDI peaks cache evicts the least recently used tile at its limit', () => {
  const cache = new MidiPeakCache();
  for (let i = 0; i < 128; i++) cache.put(String(i), [[-i, i]]);
  assert.ok(cache.get('0'));
  cache.put('128', [[-1, 1]]);
  assert.equal(cache.get('1'), undefined);
  assert.ok(cache.get('0'));
  assert.ok(cache.get('128'));
});

test('refreshing MIDI levels keeps the last visible tile until its replacement is ready', async () => {
  let shown;
  const cache = new WaveformTiles(tiles => shown = tiles, assert.fail);
  cache.visible(0, 1);
  cache.source(async () => [[-1, 1]]);
  await settle();
  const next = Promise.withResolvers();
  cache.source(async i => i ? next.promise : [[-0.5, 0.5]]);
  await settle();
  assert.deepEqual([...shown.values()], [[[-0.5, 0.5]], [[-1, 1]]]);
  next.resolve([[-0.4, 0.4]]);
  await settle();
  assert.deepEqual(shown.get(1), [[-0.4, 0.4]]);
});

test('rapid seeks and version switches skip stale renders and discard distant waveform tiles', async () => {
  const old = Promise.withResolvers();
  const calls = [];
  const errors = [];
  let visible;
  const cache = new WaveformTiles(tiles => visible = tiles, error => errors.push(error));
  cache.visible(0, 3);
  cache.source(i => { calls.push(['old', i]); return old.promise; });
  cache.visible(12, 13);
  cache.source(async i => { calls.push(['new', i]); return [[-i, i]]; });
  old.reject(Error('Previous version removed'));
  await settle();
  assert.deepEqual(errors, []);
  assert.deepEqual(calls, [['old', 0], ['new', 12], ['new', 13]]);
  assert.deepEqual([...visible.keys()], [12, 13]);
  cache.visible(2, 2);
  await settle();
  assert.deepEqual([...visible.keys()], [2]);
  cache.source();
  assert.equal(visible.size, 0);
});

function note(startUs, endUs = startUs + 250_000) {
  return { startUs, endUs, pitch: 60, velocity: null };
}

function batch(after, throughUs, notes, ...parts) {
  return {
    draftId: 'two', versionId: 'version-3', after, revision: after + 1, throughUs, notes,
    tracks: parts.map(([index, ...notes]) => ({
      name: ['Piano', 'Strings'][index], program: 60 - index, index, notes,
    })),
  };
}

async function runningHarness(t, updates, overrides = {}) {
  const reads = [];
  const app = await harness({
    notes: async (draftId, versionId, after) => {
      reads.push([draftId, versionId, after]);
      return structuredClone(updates.find(update => update.after === after) ?? null);
    },
    progress: async () => structuredClone(app.state.operation),
    ...overrides,
  });
  const { state, store } = app;
  state.drafts[1].versions.push(
    { ...completed(2, ['Piano']), name: 'Medium' },
    { ...completed(3, []), name: 'Large', status: 'pending' },
  );
  const first = updates[0];
  state.operation = {
    modelId: 'large', draftId: 'two', versionId: 'version-3', fraction: 0.5, stage: 'running',
    live: first && { revision: first.revision, throughUs: first.throughUs, notes: first.notes },
  };
  await store.importAudio(['two.webm']);
  t.after(() => {
    store.transport.pause();
    clearTimeout(store.pollTimer);
  });
  return { ...app, reads };
}

test('a cursor accepts silent and late batches exactly once and rejects stale replies atomically', () => {
  const stream = new liveNotes.LiveNotes('two', 'version-3', 7_000_000);
  const first = batch(0, 2_000_000, 1, [0, note(250_000)]);
  assert.equal(stream.accept({ ...first, versionId: 'wrong' }, true), null);
  assert.equal(stream.accept({ ...first, draftId: 'wrong' }, true), null);
  assert.equal(stream.accept({ ...first, notes: 3 }, true), null);
  assert.equal(stream.accept(batch(0, 2_000_000, 2, [0, note(0)], [2, note(1)]), true), null);
  assert.deepEqual(stream.result.tracks, []);
  assert.deepEqual(stream.accept(first, false), { animate: false, affected: [] });
  assert.equal(stream.accept(first, true), null);
  assert.equal(stream.accept(batch(1, 1_000_000, 1), true), null);
  assert.equal(stream.accept(batch(1, 7_000_001, 1), true), null);
  assert.ok(stream.accept(batch(1, 4_000_000, 1), true));
  const final = batch(2, 7_000_000, 3, [0, note(1_500_000)], [1, note(6_000_000)]);
  assert.deepEqual(stream.accept(final, true), { animate: true, affected: [[1_500_000, 1_750_000]] });
  assert.equal(stream.revision, 3);
  assert.deepEqual(stream.result.tracks.map(t => t.notes.length), [2, 1]);
  assert.deepEqual(stream.finish(stream.result, true), { animate: true, affected: [] });
});

test('100% is still a preview, last notes and preview-only controls survive the final snapshot', async t => {
  const updates = [batch(0, 2_000_000, 1, [0, note(0)]), batch(1, 5_000_000, 2, [1, note(4_000_000)])];
  const { store, calls, converter, state, reads } = await runningHarness(t, updates);
  store.updatePart(0, { volume: 0.35, solo: true });
  assert.equal(store.transport.unseenGain, 0);
  store.updatePart(0, { save: false });
  store.operation.fraction = 1;
  await store.readNotes(true);
  await store.save('songs');
  await store.save('export');
  assert.deepEqual(store.parts.map(p => p.name), ['Piano', 'Strings']);
  assert.deepEqual(store.transport.levels, [0.35, 0]);
  const roll = new presentation.ConverterRoll();
  const tracks = roll.render(store.result, undefined, store.version.id, store.change);
  assert.deepEqual(roll.withMix(tracks, store.mixLevels).map(track => track.muted), [false, true],
    'an instrument discovered during Solo starts hidden');
  assert.equal(store.transport.confirmedSeconds, 5);
  assert.equal(store.review.count, 2);
  assert.deepEqual(calls.map(c => c[0]), ['import']);
  assert.deepEqual(reads.map(r => r[2]), [0, 1]);
  const final = structuredClone(store.result);
  final.tracks[0].notes.push(note(1_000_000), note(6_900_000, 7_000_000));
  state.drafts[1].versions[1] = completed(3, ['Piano', 'Strings']);
  state.operation = null;
  converter.result = async () => final;
  await store.reload({ animate: true });
  assert.deepEqual(store.change, { animate: true, affected: [[1_000_000, 1_250_000]] });
  assert.equal(store.stream, null);
  assert.equal(store.transport.confirmedSeconds, null);
  assert.equal(store.transport.unseenGain, undefined);
  assert.equal(store.version.status, 'complete');
  assert.deepEqual(store.transport.levels, [0.35, 0]);
  assert.deepEqual(store.result.tracks.map(t => t.notes.length), [3, 1]);
  await store.save('export');
  assert.deepEqual(calls.find(([action]) => action === 'save')[1].partIds, ['v3-0', 'v3-1']);
});

test('Play holds both sources at confirmed silence and resumes at the next batch without looping', async t => {
  const requests = [];
  const { store } = await runningHarness(t, [batch(0, 2_000_000, 0), batch(1, 5_000_000, 0)], {
    preview: async (id, req) => {
      requests.push(req);
      return req.action === 'position'
        ? { playing: false, positionUs: 1_999_982 }
        : { playing: req.action === 'play', positionUs: req.startUs ?? 0 };
    },
  });
  const player = store.transport;
  player.looping = true;
  await player.togglePlay();
  await settle();
  clearTimeout(player.timer);
  player.send({ action: 'position' });
  await settle();
  assert.equal(player.isPlaying, false);
  assert.equal(player.currentTimeSeconds, 2);
  assert.equal(player.waiting, true);
  assert.equal(player.playRequested, true);
  player.confirm(2_000_000);
  assert.equal(requests.filter(r => r.action === 'play').length, 1);
  await store.readNotes(true);
  await settle();
  assert.equal(player.waiting, false);
  assert.equal(player.playRequested, true);
  assert.equal(player.isPlaying, true);
  assert.deepEqual(requests.filter(r => r.action === 'play').map(r => r.startUs), [0, 2_000_000]);
});

test('Play can wait for the first MIDI batch, and Pause cancels a pending start', async t => {
  const requests = [];
  const { store } = await runningHarness(t, [
    batch(0, 0, 0), batch(1, 2_000_000, 1, [0, note(0)]), batch(2, 4_000_000, 2, [1, note(3_000_000)]),
  ], { preview: async (_, request) => {
    requests.push(request);
    return { playing: request.action === 'play', positionUs: request.startUs ?? 0 };
  } });
  const player = store.transport;
  await player.togglePlay();
  assert.equal(player.playRequested, true);
  assert.equal(player.isPlaying, false);
  assert.equal(player.getAnimatedTime(), 0);
  assert.deepEqual(requests, []);
  await player.togglePlay();
  assert.equal(player.playRequested, false);
  await store.readNotes(true);
  await settle();
  assert.deepEqual(requests, []);
  player.seek(2.5);
  await player.togglePlay();
  player.confirm(2_500_000);
  player.setPlaybackSpeed(0.75);
  assert.equal(player.playRequested, true);
  assert.equal(player.isPlaying, false);
  assert.deepEqual(requests, []);
  await store.readNotes(true);
  await settle();
  assert.equal(player.isPlaying, true);
  assert.deepEqual(requests.map(req => req.startUs), [2_500_000]);
  assert.equal(requests[0].speed, 0.75);
  assert.deepEqual(requests[0].mix.levels, [1, 1]);
});

test('a new batch arriving before the final cursor reply continues exactly once from the previous boundary', async t => {
  const end = Promise.withResolvers();
  const starts = [];
  const { store } = await runningHarness(t, [batch(0, 2_000_000, 0), batch(1, 5_000_000, 0)], {
    preview: async (_, req) => {
      if (req.action === 'position') return end.promise;
      if (req.action === 'play') starts.push(req.startUs);
      return { playing: req.action === 'play', positionUs: req.startUs ?? 0 };
    },
  });
  const player = store.transport;
  await player.togglePlay();
  await settle();
  clearTimeout(player.timer);
  player.send({ action: 'position' });
  await settle();
  await store.readNotes(true);
  assert.deepEqual(starts, [0]);
  end.resolve({ playing: false, positionUs: 1_999_982 });
  await settle();
  assert.equal(player.isPlaying, true);
  assert.deepEqual(starts, [0, 2_000_000]);
});

test('a newly discovered part does not restart a playing queue at the old MIDI boundary', async t => {
  const { store, calls } = await runningHarness(t, [
    batch(0, 2_000_000, 1, [0, note(0)]),
    batch(1, 5_000_000, 2, [1, note(2_400_000)]),
  ]);
  const player = store.transport;
  let now = 1000;
  t.mock.method(performance, 'now', () => now);
  player.seek(1.95);
  await player.togglePlay();
  await settle();
  now += 60;
  assert.equal(player.getAnimatedTime(), 2);
  await store.readNotes(true);
  await settle();
  assert.equal(player.isPlaying, true);
  assert.equal(player.confirmedSeconds, 5);
  assert.deepEqual(calls.map(([action]) => action), ['import', 'play', 'mix']);
});

test('waiting for the final batch preserves the position and honors a manual stop or draft change', async t => {
  const { store, state, calls } = await runningHarness(t, [batch(0, 3_000_000, 1, [0, note(0)])]);
  const player = store.transport;
  player.seek(3);
  await player.togglePlay();
  assert.equal(player.playRequested, true);
  assert.equal(player.waiting, true);
  state.drafts[1].versions[1] = completed(3, ['Piano']);
  state.operation = null;
  await store.reload({ animate: true });
  await settle();
  assert.equal(player.confirmedSeconds, null);
  assert.equal(player.isPlaying, true);
  assert.deepEqual(calls.at(-1), ['play', 'two', 3_000_000]);
  player.confirm(4_000_000);
  player.seek(4);
  assert.equal(player.playRequested, true);
  player.seek(7, { immediate: true });
  player.confirm(7_000_000);
  assert.equal(player.playRequested, false);
  player.confirm(0);
  await player.togglePlay();
  assert.equal(player.playRequested, true);
  await store.select(store.drafts[0]);
  player.confirm(7_000_000);
  assert.equal(player.playRequested, false);
  assert.equal(calls.filter(([action]) => action === 'play').length, 1);
});

test('Medium and a live Large share a clock before and past the boundary with repeated mix changes', async t => {
  const requests = [];
  const { store } = await runningHarness(t, [batch(0, 3_000_000, 1, [0, note(0, 5_000_000)])], {
    preview: async (_, req) => {
      requests.push(req);
      return { playing: req.action !== 'stop', positionUs: req.startUs ?? 0 };
    },
  });
  const player = store.transport;
  await store.select(store.draft, 'version-2');
  player.seek(1.25);
  await player.togglePlay();
  await settle();
  await store.select(store.draft, 'version-3');
  await settle();
  assert.equal(player.isPlaying, true);
  assert.ok(player.currentTimeSeconds >= 1.25 && player.currentTimeSeconds < 1.5);
  assert.equal(requests.filter(r => r.action === 'play').at(-1).versionId, 'version-3');
  await store.select(store.draft, 'version-2');
  player.seek(4.25);
  await settle();
  await store.select(store.draft, 'version-3');
  await settle();
  assert.equal(requests.at(-1).action, 'stop');
  assert.equal(player.waiting, true);
  assert.ok(player.currentTimeSeconds >= 4.25 && player.currentTimeSeconds < 4.5);
  player.setMix(0);
  await settle();
  assert.equal(player.isPlaying, true);
  assert.equal(requests.at(-1).mix.midiPercent, 0);
  player.setMix(1);
  player.setMix(100);
  await settle();
  assert.equal(player.waiting, true);
  assert.equal(player.isPlaying, false);
  assert.equal(player.playRequested, true);
  assert.equal(requests.at(-1).action, 'stop');
  player.seek(1);
  assert.equal(player.isPlaying, true);
  player.seek(6);
  assert.equal(player.isPlaying, false);
  assert.equal(player.playRequested, true);
  assert.equal(player.currentTimeSeconds, 6);
  await player.togglePlay();
  player.confirm(7_000_000);
  assert.equal(player.playRequested, false);
  assert.equal(player.isPlaying, false);
});

test('a late note reply never changes a version selected during the request', async t => {
  const { store, converter } = await runningHarness(t, [batch(0, 3_000_000, 1, [0, note(0)])]);
  const late = Promise.withResolvers();
  converter.notes = () => late.promise;
  const reading = store.readNotes(true);
  await store.select(store.draft, 'version-2');
  late.resolve(batch(1, 6_000_000, 2, [1, note(5_900_000)]));
  await reading;
  assert.equal(store.result.version, 'version-2');
  assert.equal(store.transport.versionId, 'version-2');
  assert.equal(store.transport.confirmedSeconds, null);
  assert.equal(store.stream, null);
});

test('a live sidebar keeps its cards and mix while a refreshed snapshot is in flight', async t => {
  const { store, converter } = await runningHarness(t, [batch(0, 2_000_000, 1, [0, note(0)])]);
  const before = store.result;
  const controls = store.review.controls;
  const reading = Promise.withResolvers();
  const snapshot = Promise.withResolvers();
  converter.notes = () => { reading.resolve(); return snapshot.promise; };
  const refresh = store.select(store.draft, store.version.id);
  await reading.promise;
  assert.equal(store.result, before);
  assert.equal(store.review.controls, controls);
  snapshot.resolve(batch(0, 4_000_000, 2, [0, note(0)], [1, note(3_000_000)]));
  await refresh;
  assert.equal(store.result.tracks.length, 2);
  assert.equal(store.review.controls.length, 2);
});

test('hidden Converter polls summaries only and restores one current snapshot without replaying growth', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const updates = [batch(0, 2_000_000, 1, [0, note(0)])];
  const { store, state, reads } = await runningHarness(t, updates);
  const leave = store.enter();
  t.after(leave);
  await settle();
  const count = reads.length;
  store.setBackgrounded(true);
  updates[0] = { ...batch(0, 6_000_000, 2, [0, note(0), note(4_000_000)]), revision: 4 };
  state.operation.live = { revision: 4, throughUs: 6_000_000, notes: 2 };
  t.mock.timers.tick(800);
  await settle();
  assert.equal(store.operation.live.revision, 4);
  assert.equal(store.transport.confirmedSeconds, 6);
  assert.equal(reads.length, count);
  store.setBackgrounded(false);
  await settle();
  assert.deepEqual(reads.slice(count), [['two', 'version-3', 0]]);
  assert.equal(store.change.animate, false);
  assert.equal(store.stream.revision, 4);
  assert.equal(store.result.tracks[0].notes.length, 2);
});

test('the mini player resumes from off-page progress and the final snapshot without fetching notes', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const { store, state, reads, calls, uiStore } = await runningHarness(t, [batch(0, 2_000_000, 1, [0, note(0)])]);
  const leave = store.enter();
  await settle();
  uiStore.activeTab = 'songs';
  leave();
  const count = reads.length;
  const player = store.transport;
  player.seek(2);
  await player.togglePlay();
  assert.equal(player.isPlaying, false);
  assert.equal(store.playerActive, true);
  state.operation.live = { revision: 2, throughUs: 4_000_000, notes: 2 };
  t.mock.timers.tick(800);
  await settle();
  assert.equal(player.isPlaying, true);
  player.seek(4);
  assert.equal(player.waiting, true);
  state.drafts[1].versions[1] = completed(3, ['Piano', 'Strings']);
  state.operation = null;
  t.mock.timers.tick(800);
  await settle();
  assert.equal(player.isPlaying, true);
  assert.deepEqual(calls.filter(([action]) => action === 'play'), [['play', 'two', 2_000_000], ['play', 'two', 4_000_000]]);
  assert.equal(player.unseenGain, 1);
  assert.equal(reads.length, count);
});

test('a final-only provider keeps original playback usable and publishes no provisional score', async t => {
  const { store, state, reads } = await runningHarness(t, []);
  assert.equal(store.version.status, 'pending');
  assert.equal(store.result, null);
  assert.equal(store.transport.originalAvailable, true);
  assert.equal(store.transport.versionId, undefined);
  state.operation.fraction = 1;
  await store.reload();
  assert.equal(store.result, null);
  state.operation = null;
  state.drafts[1].versions[1] = completed(3, ['Piano']);
  await store.reload();
  assert.equal(store.result.version, 'version-3');
  assert.equal(store.transport.confirmedSeconds, null);
  assert.deepEqual(reads, []);
});

test('a live waveform reuses complete tiles, discards stale partial replies and repaints late notes', async () => {
  const calls = [];
  let visible;
  const slow = Promise.withResolvers();
  const cache = new WaveformTiles(tiles => visible = tiles, assert.fail);
  cache.advance(18_000_000, []);
  cache.visible(0, 2);
  cache.source(async i => {
    calls.push(i);
    return calls.length === 3 ? slow.promise : [[-i, i]];
  });
  await settle();
  cache.advance(20_000_000, []);
  slow.resolve([[0, 0]]);
  await settle();
  assert.deepEqual(calls, [0, 1, 2, 2]);
  assert.deepEqual(visible.get(2), [[-2, 2]]);
  cache.advance(25_000_000, [[2_000_000, 3_000_000]]);
  cache.visible(0, 3);
  await settle();
  assert.deepEqual(calls.slice(4), [0, 2, 3]);
});

test('a slow version read stops the previous queue and respects a pause while loading', async t => {
  const { store, converter, calls } = await reviewHarness();
  t.after(() => store.transport.pause());
  store.transport.seek(1.25);
  await store.transport.togglePlay();
  await settle();
  const delayed = Promise.withResolvers();
  converter.result = () => delayed.promise;
  const selection = store.select(store.draft, 'version-1');
  await settle();
  const frozen = store.transport.currentTimeSeconds;
  assert.equal(calls.at(-1)[0], 'stop');
  assert.equal(store.transport.getAnimatedTime(), frozen);
  await store.transport.togglePlay();
  delayed.resolve({ durationUs: 7_000_000, tracks: [{ name: 'Piano', notes: [] }] });
  await selection;
  await settle();
  assert.equal(store.transport.currentTimeSeconds, frozen);
  assert.equal(store.transport.isPlaying, false);
  assert.deepEqual(calls.map(c => c[0]), ['import', 'play', 'stop']);
});

test('a run that finishes entirely off page restores the newest version without requesting extra notes', async t => {
  const submitted = Promise.withResolvers();
  const { store, state, converter, choice, calls } = await reviewHarness();
  choice.installed = { model: choice.entry };
  const leave = store.enter();
  await settle();
  await store.select(store.draft, 'version-1');
  converter.execute = () => submitted.promise;
  const job = store.run('convert', choice);
  leave();
  state.drafts[1].versions.push(completed(3, ['Piano']));
  submitted.resolve();
  await job;
  assert.equal(store.version.id, 'version-1');
  assert.equal(store.operation, null);
  assert.ok(calls.some(c => c[0] === 'success'));
  t.after(store.enter());
  await settle();
  assert.equal(store.version.id, 'version-3');
  assert.equal(store.result.version, 'version-3');
  assert.equal(store.change, null);
  assert.equal(store.transport.isPlaying, false);
});

test('a completed job keeps its pending view until the saved review is available', async () => {
  const { store, converter, state, choice } = await reviewHarness();
  choice.installed = { model: choice.entry };
  const loaded = Promise.withResolvers();
  const result = Promise.withResolvers();
  converter.execute = async () => state.drafts[1].versions.push(completed(3, ['Piano']));
  converter.result = async () => { loaded.resolve(); return result.promise; };
  const job = store.run('convert', choice);
  await loaded.promise;
  assert.ok(store.operation);
  assert.equal(store.result, null);
  result.resolve({ durationUs: 7_000_000, tracks: [{ name: 'Piano', program: 0, notes: [note(1)] }] });
  await job;
  assert.equal(store.operation, null);
  assert.equal(store.result.tracks.length, 1);
  assert.equal(store.version.id, 'version-3');
});
test('returning before the first progress poll follows the active version from the snapshot', async t => {
  const submitted = Promise.withResolvers();
  const { store, state, converter, choice } = await reviewHarness();
  choice.installed = { model: choice.entry };
  const leave = store.enter();
  await settle();
  converter.execute = () => submitted.promise;
  converter.progress = async () => state.operation;
  const job = store.run('convert', choice);
  leave();
  state.drafts[1].versions.push({ ...completed(3, []), status: 'pending' });
  state.operation = {
    draftId: 'two', versionId: 'version-3', stage: 'running', fraction: 0.2,
    live: { revision: 1, throughUs: 2_000_000, notes: 1 },
  };
  let reads = 0;
  converter.notes = async () => {
    reads++;
    return batch(0, 2_000_000, 1, [0, note(0)]);
  };
  t.after(store.enter());
  await settle();
  assert.equal(store.version.id, 'version-3');
  assert.equal(store.stream.revision, 1);
  assert.equal(store.change.animate, false);
  assert.equal(reads, 1);
  await store.select(store.draft, 'version-2');
  state.operation = null;
  state.drafts[1].versions[2] = completed(3, ['Piano']);
  submitted.resolve();
  await job;
  assert.equal(store.version.id, 'version-2');
  assert.equal(store.stream, null);
});

test('a paused version can release its worker for an update and continue with its saved model', async () => {
  const { store, state, converter, choice, calls, uiStore } = await reviewHarness();
  const old = 'b'.repeat(64);
  const version = {
    ...completed(3, []), status: 'paused', instruments: ['piano'], model: { model: 'medium', sha256: old, revision: 'v1' },
    checkpoint: { canPause: true, canResume: true, progressive: true, sequence: 1, throughUs: 2_000_000, fraction: 0.4 },
  };
  const draft = state.drafts[1];
  draft.versions.push(version);
  draft.versions[1].parts[0].controls.save = false;
  converter.result = async (_draft, id) => ({ version: id, tracks: [{ name: 'Piano', notes: [note(0)] }] });
  await store.select(draft, version.id);
  assert.equal(store.transport.confirmedSeconds, 2);
  await store.save('export');
  assert.equal(calls.some(([name]) => name === 'save'), false);
  store.operation = { attempt: 'a', stage: 'paused', reason: 'manual', canPause: true, canResume: true,
    versionId: version.id, draftId: draft.id, modelId: 'medium', fraction: 0.4 };
  uiStore.showActionDialog = () => assert.fail('a paused update needs no stop confirmation');
  converter.control = async (id, cmd) => calls.push([cmd.kind, id]);
  await store.run('download', choice);
  assert.deepEqual(calls.filter(c => ['park', 'run'].includes(c[0])).map(c => c[0]), ['park', 'run']);
  assert.equal(calls.some(c => c[0] === 'success'), false);
  assert.equal(store.version.id, version.id);
  choice.installed = { model: choice.entry };
  converter.execute = async request => {
    calls.push(['continue', request]);
    throw Error('Missing pinned model');
  };
  await store.run('convert', choice, version);
  const request = calls.find(c => c[0] === 'continue')[1];
  assert.equal(request.sha256, old);
  assert.equal(request.versionId, version.id);
  assert.deepEqual(request.instruments, ['piano']);
  assert.equal(store.version.status, 'paused');
  assert.equal(store.result.version, version.id);
  assert.match(store.error, /Missing pinned model/);
  assert.equal(store.draft.versions[1].parts[0].controls.save, false);
});

test('Cancel is download-only and a stale Stop confirmation cannot affect a replacement attempt', async () => {
  const { store, uiStore, converter } = await reviewHarness();
  const actions = [];
  converter.cancel = async attempt => actions.push(['cancel', attempt]);
  converter.control = async (attempt, action) => actions.push([action.kind, attempt]);
  store.operation = { stage: 'downloading', draftId: 'two', attempt: 'one' };
  await store.cancel();
  store.operation = { ...store.operation, stage: 'running', versionId: 'version-3' };
  await store.cancel();
  const decision = Promise.withResolvers();
  uiStore.showActionDialog = () => decision.promise;
  const stopping = store.control('stop');
  store.operation = { ...store.operation, attempt: 'two' };
  decision.resolve('Confirmed');
  await stopping;
  assert.deepEqual(actions, [['cancel', 'one']]);
  uiStore.showActionDialog = async () => 'Cancelled';
  await store.control('stop');
  assert.deepEqual(actions, [['cancel', 'one']]);
  uiStore.showActionDialog = async () => 'Confirmed';
  await store.control('stop');
  assert.deepEqual(actions.at(-1), ['stop', 'two']);
});

test('switching drafts parks exactly one active version and starts the selected draft', async () => {
  const { store, state, calls, choice, converter, uiStore } = await reviewHarness();
  choice.installed = { model: choice.entry };
  state.drafts[0].versions.push({ ...completed(1, []), id: 'first', status: 'pending' });
  store.operation = { attempt: 'a', stage: 'running', canPause: true, canResume: true,
    versionId: 'first', draftId: 'one', modelId: 'medium', fraction: 0.2 };
  uiStore.showActionDialog = async dialog => {
    assert.equal(dialog.body, 'converter.switchPause');
    assert.equal(dialog.cancelButton.text, 'dialogs.cancel');
    return 'Confirmed';
  };
  converter.control = async (attempt, cmd) => {
    assert.equal(cmd.kind, 'park');
    state.drafts[0].versions[0].status = 'paused';
    calls.push(['park', attempt]);
  };
  await store.run('convert', choice);
  const commands = calls.filter(c => c[0] === 'park' || c[0] === 'run');
  assert.deepEqual(commands.map(c => c[0]), ['park', 'run']);
  assert.equal(commands[1][1].draftId, 'two');
  assert.equal(store.draft.id, 'two');
  assert.equal(store.drafts[0].versions[0].status, 'paused');
});

test('only an exact catalog match offers a model download for a saved version', async () => {
  const { store, state, choice, calls } = await reviewHarness();
  const entry = { ...choice.entry, id: 'small', revision: 'v1', sha256: 'c'.repeat(64) };
  const small = { entry, localCandidate: false, installed: null };
  state.models.choices.push(small);
  const paused = { ...completed(3, []), status: 'paused', name: 'Small',
    model: { source: 'default', model: 'small', revision: 'v1', sha256: entry.sha256 },
    checkpoint: { canPause: true, canResume: true, progressive: true, sequence: 0, throughUs: 0, fraction: 0 } };
  state.drafts[1].versions.push(paused);
  await store.importAudio(['two.webm']);
  await store.select(store.draft, paused.id);
  assert.equal(store.selectedModel, 'medium');
  assert.equal(store.recoveryDownload.entry.id, 'small');
  await store.run('downloadAndConvert', store.recoveryDownload, paused);
  const request = calls.find(c => c[0] === 'run')[1];
  assert.equal(request.versionId, paused.id);
  assert.equal(request.action, 'downloadAndConvert');
  assert.equal(request.modelId, 'small');
  assert.equal(request.sha256, entry.sha256);
  assert.equal(store.selectedModel, 'medium');
  for (const patch of [{ revision: 'new' }, { source: 'other' }, { sha256: 'a'.repeat(64) }]) {
    store.version = { ...paused, model: { ...paused.model, ...patch } };
    assert.equal(store.recoveryDownload, undefined);
  }
});

function localModel(id, capabilities = {}) {
  return {
    entry: {
      id: 'local:fixture:example:' + id, name: id, bytes: 0, revision: 'r1', sha256: id.repeat(4),
      capabilities: { cancel: true, progressive: true, pause: true, resume: true, instrumentTargeting: true, ...capabilities },
    },
    local: {
      name: 'Demo', source: 'local:fixture', endpoint: 'http://127.0.0.1:8765',
      instruments: ['flute', 'piano'], available: true, requiresApproval: false, count: 2, version: '1.0.0',
    },
    inUse: false,
  };
}

test('failed catalog checks retry on the next visit without polling or starting a job', async () => {
  const attempts = [];
  const { store, calls } = await harness({
    refresh: async manual => {
      attempts.push(manual);
      if (attempts.length === 1) throw Error('HTTP 404');
    },
  });
  const leave = store.enter();
  await settle();
  assert.deepEqual(attempts, [false]);
  assert.equal(store.refreshing, false);
  assert.equal(store.selectedModel, 'medium');
  leave();
  const exit = store.enter();
  await settle();
  await store.refresh(true);
  exit();
  assert.deepEqual(attempts, [false, false, true]);
  assert.deepEqual(calls, []);
});

test('local discovery runs on each visit independently of catalog refresh and never starts a job', async () => {
  const { store, state, converter, calls } = await harness();
  const live = localModel('live');
  const final = localModel('final', { instrumentTargeting: false, progressive: false, pause: false, resume: false });
  final.local.instruments = [];
  const scans = [];
  converter.addon = async action => {
    scans.push(action);
    if (action.kind === 'add') state.models.choices.push(live, final);
    return { selected: action.kind === 'add' ? live.entry.id : null, warnings: [] };
  };
  const leave = store.enter();
  await settle();
  await store.changeModel({ kind: 'add', path: 'C:/owned/manifest.json' });
  assert.equal(store.selectedModel, live.entry.id);
  assert.deepEqual(store.targets, ['flute', 'piano']);
  store.instruments = ['flute'];
  store.manualTargets = true;
  store.chooseModel(final.entry.id);
  assert.deepEqual([...store.instruments], []);
  assert.equal(store.manualTargets, false);
  assert.deepEqual(store.targets, []);
  leave();
  live.local.available = false;
  const exit = store.enter();
  await settle();
  assert.equal(store.selectedModel, final.entry.id, 'unrelated unavailable service leaves selection alone');
  final.local.available = false;
  await store.refresh(true);
  await settle();
  assert.equal(store.selectedModel, final.entry.id);
  await store.run('convert', store.selected);
  await store.run('downloadAndConvert', store.selected);
  assert.deepEqual(scans.map(x => x.kind), ['scan', 'add', 'scan', 'scan']);
  assert.ok(calls.every(([name]) => name === 'refresh'));
  exit();
});

test('linked providers never request downloads, can target their own instruments and use the same review', async t => {
  const { store, state, calls, converter } = await harness();
  const model = localModel('demo');
  state.models.choices.push(model);
  converter.hardware = async () => ({ instruments: [], warning: 'No bundled worker' });
  t.after(store.enter());
  await settle();
  store.chooseModel(model.entry.id);
  store.manualTargets = true;
  store.instruments = ['flute'];
  converter.execute = async request => {
    calls.push(['convert', request]);
    state.drafts[0].versions.push({
      ...completed(1, ['Flute']), model: { source: model.local.source, model: model.entry.id,
        revision: model.entry.revision, sha256: model.entry.sha256 },
    });
  };
  await store.run('downloadAndConvert', store.selected);
  assert.equal(calls.some(c => c[0] === 'convert'), false);
  await store.run('convert', store.selected);
  const request = calls.find(c => c[0] === 'convert')[1];
  assert.equal(calls.some(([kind]) => kind === 'notice'), false);
  assert.equal(request.modelId, model.entry.id);
  assert.equal(request.sha256, model.entry.sha256);
  assert.deepEqual(request.instruments, ['flute']);
  assert.equal(store.version.status, 'complete');
  assert.equal(store.result.tracks.length, 1);
  assert.equal(store.review.controls[0].save, true);
  assert.equal(store.recoveryModel.entry.id, model.entry.id);
  assert.equal(store.recoveryDownload, undefined);
});

test('Continue refuses a missing local revision even if the same model ID comes back', async t => {
  const { store, state, calls } = await harness();
  const model = localModel('changed');
  state.models.choices.push(model);
  const interrupted = { ...completed(1, []), status: 'interrupted',
    model: { source: model.local.source, model: model.entry.id, revision: 'old', sha256: 'old' },
    checkpoint: { canPause: true, canResume: true, progressive: true, sequence: 0, throughUs: 0, fraction: 0 },
  };
  state.drafts[0].versions = [interrupted];
  t.after(store.enter());
  await settle();
  assert.equal(store.recoveryModel, undefined);
  await store.run('convert', store.selected, interrupted);
  await store.run('convert', model, interrupted);
  assert.equal(calls.some(c => c[0] === 'run'), false);
});

test('refresh keeps valid provider targets and never submits a removed instrument', async t => {
  const { store, state, calls } = await harness();
  const live = localModel('live');
  state.models.choices.push(live);
  t.after(store.enter());
  await settle();
  store.chooseModel(live.entry.id);
  store.manualTargets = true;
  store.instruments = ['flute', 'piano'];
  live.local.instruments = ['piano'];
  await store.refresh(true);
  assert.deepEqual([...store.instruments], ['piano']);
  live.local.instruments = ['flute'];
  await store.refresh(true);
  assert.equal(store.needsTarget, true);
  await store.run('convert', store.selected);
  assert.ok(calls.every(([name]) => name === 'refresh'));
  live.entry.capabilities.instrumentTargeting = false;
  live.local.instruments = [];
  await store.refresh(true);
  assert.equal(store.manualTargets, false);
  assert.equal(store.needsTarget, false);
  assert.deepEqual([...store.instruments], []);
});

test('model disappearance never falls back to a different provider until a deliberate removal', async t => {
  const { store, state, converter } = await harness();
  const live = localModel('link');
  state.models.choices.push(live);
  t.after(store.enter());
  await settle();
  store.chooseModel(live.entry.id);
  state.models.choices.pop();
  await store.refresh(true);
  assert.equal(store.selectedModel, live.entry.id);
  assert.equal(store.selected, undefined);
  state.models.choices.push(live);
  await store.refresh(true);
  assert.equal(store.selected.local.available, true);
  store.manualTargets = true;
  store.instruments = ['flute'];
  converter.addon = async action => {
    if (action.kind === 'remove') state.models.choices.pop();
    return { selected: null, warnings: [] };
  };
  await store.changeModel({ kind: 'remove', source: live.local.source });
  assert.equal(store.selectedModel, 'medium');
  assert.equal(store.manualTargets, false);
  assert.deepEqual([...store.instruments], []);
});

function hostedModel() {
  const local = localModel('hosted');
  const { entry, local: details } = local;
  entry.id = 'published:fixture:hosted';
  return { entry, inUse: false, published: { ...details, source: 'published:fixture',
    endpoint: 'https://studio.example/engine', privacy: 'Private', retention: 'Deleted in an hour' } };
}

async function hostedHarness(t) {
  const h = await harness();
  const { state, store, converter, calls, uiStore } = h;
  const model = hostedModel();
  state.models.choices.push(model);
  state.models.sources = [{ name: 'Studio', source: model.published.source }];
  converter.remote = async action => calls.push(['remote', action]);
  converter.uploadOffer = async req => {
    calls.push(['offer', req.draftId]);
    return { draftId: req.draftId, recording: store.draft.name, model: model.entry.name,
      provider: model.published.name, endpoint: model.published.endpoint, retention: model.published.retention,
      privacy: model.published.privacy, token: 'one-use-offer' };
  };
  uiStore.showActionDialog = async d => { calls.push(['dialog',d]); return 'Cancelled'; };
  t.after(store.enter());
  await settle();
  store.chooseModel(model.entry.id);
  return { ...h, model };
}

test('hosted discovery and a cancelled prompt never submit audio, approval is per new conversion', async t => {
  const { store, model, calls, uiStore } = await hostedHarness(t);
  assert.equal(calls.some(([k]) => k === 'offer' || k === 'run'), false);
  await store.run('downloadAndConvert', model);
  assert.equal(calls.some(([k]) => k === 'offer'), false);
  await store.run('convert', model);
  const dialog = calls.find(([k]) => k === 'dialog')[1];
  assert.deepEqual(dialog.uploadOffer, { recording:'one.webm', model:'hosted', provider:'Demo',
    endpoint:'https://studio.example/engine', privacy:'Private', retention:'Deleted in an hour' });
  assert.equal(dialog.confirmButton.text, 'converter.uploadConvert');
  assert.equal(calls.some(([k]) => k === 'run'), false);
  assert.equal(calls.find(([k]) => k === 'remote')[1].kind, 'revoke');
  uiStore.showActionDialog = async () => 'Confirmed';
  await store.run('convert', model);
  const sent = calls.filter(([k]) => k === 'run');
  assert.equal(sent.length, 1);
  assert.equal(sent[0][1].upload, 'one-use-offer');
  assert.equal(calls.some(([kind]) => kind === 'notice'), false);
  assert.equal(sent[0][1].action, 'convert');
  assert.equal(calls.filter(([k]) => k === 'offer').length, 2);
});

test('changing the destination, draft or instrument selection dismisses stale upload approval', async t => {
  const { store, model, calls, uiStore, state } = await hostedHarness(t);
  for (const change of [
    () => { store.instruments = ['piano']; },
    async () => store.select(store.drafts[1]),
    async () => {model.published.endpoint = 'https://replacement.example'; model.entry.sha256 = 'changed';
      await store.refresh(true);},
  ]) {
    uiStore.showActionDialog = async () => { await change(); return 'Confirmed'; };
    const current = store.selected;
    await store.run('convert', current);
  }
  assert.equal(state.drafts[0].versions.length, 0);
  assert.equal(calls.filter(([k]) => k === 'offer').length, 3);
  assert.equal(calls.filter(([k]) => k === 'remote').length, 3);
  assert.equal(calls.some(([k]) => k === 'run'), false);
});

test('status, review and Continue use the original hosted job with no file or upload offer', async t => {
  const { store, model, state, calls, converter } = await hostedHarness(t);
  const v = { ...completed(1, ['Piano']), status: 'unknown',
    model: { model: model.entry.id, source: model.published.source, revision:'r1', sha256: model.entry.sha256 },
    checkpoint: { canResume: true, canPause: true, sequence: 0, fraction: 0 },
    remote: { endpoint:model.published.endpoint, provider:model.published.name, capabilities: model.entry.capabilities,
      uploaded:true, stop:null, sequence:0, jobId:'server-id' } };
  state.drafts[0].versions = [v];
  // Leave the open recording so the next selection rechecks its link.
  await store.select(state.drafts[1]);
  converter.waveform = async () => ({ peaks:[], linkError:'Recording moved' });
  await store.select(state.drafts[0], v.id);
  assert.equal(store.error, 'Recording moved');
  await store.checkRemote({ kind:'check', draftId:store.draft.id, versionId:v.id });
  assert.equal(store.error, 'Recording moved');
  assert.equal(store.transport.originalAvailable, false);
  await store.run('convert', store.recoveryModel, store.version);
  assert.equal(calls.some(([k]) => k === 'run'), false);
  state.models.choices.pop();
  v.status = 'paused';
  await store.refresh(true);
  await settle();
  assert.equal(store.recoveryModel.published.endpoint, 'https://studio.example/engine');
  await store.run('convert', store.recoveryModel, store.version);
  const sent = calls.find(([k]) => k === 'run')[1];
  assert.equal(sent.versionId, v.id);
  assert.equal(sent.upload, undefined);
  assert.equal(calls.some(([k]) => k === 'offer' || k === 'dialog'), false);
});

test('model settings order the dropdown by full ID without opening a draft or preparing a worker', async () => {
  const work = [];
  const { store, state, choice, prefs } = await harness({
    waveform: async () => work.push('waveform'),
    prepare: async () => work.push('prepare'),
    remote: async () => work.push('remote'),
    addon: async action => { work.push(action.kind); return { warnings: [] }; },
  });
  const ids = ['medium', 'small', 'published:a:keys', 'dettato', 'published:b:keys'];
  for (const id of ids.slice(1)) state.models.choices.push({ ...choice, entry: { ...choice.entry, id } });
  prefs.modelOrder = ['published:b:keys', 'missing', 'dettato'];
  prefs.hiddenModels = ['published:a:keys'];
  await store.loadModelSettings();
  const keys = list => list.map(item => item.entry.id);
  assert.deepEqual(keys(store.orderedModels), ['published:b:keys', 'dettato', 'medium', 'small', 'published:a:keys']);
  assert.deepEqual(keys(store.visibleModels), ['published:b:keys', 'dettato', 'medium', 'small']);
  assert.deepEqual(keys(store.catalog.choices), ids);
  assert.equal(store.draft, null);
  assert.deepEqual(work, ['scan']);
  prefs.modelOrder = ['small', 'dettato'];
  assert.deepEqual(keys(store.visibleModels), ['small', 'dettato', 'medium', 'published:b:keys']);
  await store.setModelVisible('medium', false);
  assert.equal(store.selectedModel, 'small');
  assert.deepEqual(work, ['scan']);
  assert.deepEqual([...prefs.hiddenModels], ['published:a:keys', 'medium']);
  store.version = { model: { source: 'default', model: 'medium', sha256: choice.entry.sha256 } };
  assert.equal(store.recoveryModel.entry.id, 'medium');
  assert.equal(store.recoveryDownload.entry.id, 'medium');
});

test('the app catalog chooses dettato on first load without downloading or overriding later choices', async () => {
  const { store, state, choice, calls, prefs } = await harness();
  state.models.defaultModel = 'dettato';
  state.models.choices.push({ ...choice, entry: { ...choice.entry, id: 'dettato', name: 'dettato' } });
  prefs.modelOrder = ['medium', 'dettato'];
  await store.loadModelSettings();
  assert.equal(store.selectedModel, 'dettato');
  assert.deepEqual(store.visibleModels.map(item => item.entry.id), ['medium', 'dettato']);
  store.chooseModel('medium');
  await store.loadModelSettings();
  assert.equal(store.selectedModel, 'medium');
  assert.ok(!calls.some(([kind]) => kind === 'run' || kind === 'info'));

  const other = await harness();
  other.state.models = state.models;
  other.prefs.hiddenModels = ['dettato'];
  await other.store.loadModelSettings();
  assert.equal(other.store.selectedModel, 'medium');
});

test('manual selection is quiet, linked selections announce the model and hidden links offer Settings', async () => {
  const { store, state, choice, calls, uiStore } = await harness();
  state.models.choices.push({ ...choice, entry: { ...choice.entry, id: 'dettato', name: 'dettato' } });
  await store.loadModelSettings();
  const selections = () => calls.filter(([kind, , message]) => kind === 'info' && message === 'converter.modelSelected');
  store.chooseModel('dettato');
  assert.equal(store.selectedModel, 'dettato');
  assert.equal(selections().length, 0);
  const link = { kind: 'selectModel', model: 'medium' };
  assert.equal(store.selectLinkedModel(link), true);
  assert.equal(store.selectedModel, 'medium');
  assert.equal(selections().length, 1);
  await store.setModelVisible('medium', false);
  assert.equal(store.selectedModel, 'dettato');
  await store.setModelVisible('dettato', false);
  assert.equal(store.selectedModel, '');
  assert.equal(store.selected, undefined);
  assert.equal(store.selectLinkedModel(link), true);
  assert.equal(store.selectedModel, '');
  assert.equal(selections().length, 1);
  const [, notice] = calls.find(([kind]) => kind === 'notice');
  assert.equal(notice.message, 'converter.modelHidden');
  notice.action.onClick();
  assert.equal(uiStore.activeTab, 'settings');
  assert.equal(uiStore.requestedSettingsSection, 'section-transcription-models');
  await store.setModelVisible('dettato', true);
  assert.equal(store.selectedModel, 'dettato');
  assert.equal(selections().length, 1);
});

test('model links match both the approved catalog URL and its model ID without running a job', async t => {
  const { store, state, converter, choice, calls } = await harness();
  const url = 'https://studio.example/manifest.json';
  state.models.sources = [
    { source: 'published:other', url: 'https://other.example/manifest.json', defaultModel: 'piano' },
    { source: 'published:studio', url, defaultModel: 'piano' },
  ];
  for (const id of ['published:other:piano', 'published:studio:piano', 'published:studio:flute', 'dettato']) {
    const source = id.slice(0, id.lastIndexOf(':'));
    state.models.choices.push({
      ...choice, entry: { ...choice.entry, id, name: id },
      published: id.includes(':') ? { source } : undefined,
    });
  }
  t.after(store.enter());
  await settle();
  const actions = [];
  converter.addon = async action => { actions.push(action); return { warnings: [], selected: null }; };
  const link = { kind: 'addModel', url, model: null };
  assert.equal(store.selectLinkedModel({ ...link, url: url + '.other', model: 'piano' }), false);
  assert.equal(store.selectLinkedModel({ ...link, model: 'dettato' }), false);
  assert.equal(store.selectedModel, 'medium');
  assert.equal(store.selectLinkedModel(link), true);
  assert.equal(store.selectedModel, 'published:studio:piano');
  assert.equal(store.selectLinkedModel({ ...link, model: 'flute' }), true);
  assert.equal(store.selectedModel, 'published:studio:flute');
  assert.equal(store.selectLinkedModel({ kind: 'selectModel', model: 'dettato' }), true);
  assert.equal(store.selectedModel, 'dettato');
  await settle();
  assert.deepEqual(actions, []);
  assert.equal(calls.some(([kind]) => ['run', 'offer'].includes(kind)), false);
});

function renderAddModel(modelLink, changeModel) {
  const buttons = [], outcomes = [];
  const uiStore = {
    dialogData: { modelLink, _resolve: result => outcomes.push(result) },
    closeDialog() { this.dialogData = null; },
  };
  const controls = {
    uiStore, FluentIcon() {},
    Button(_payload, props) { buttons.push(props); },
    t: (key, vars) => {
      const [group, name] = key.split('.');
      return enUS[group][name].replace('{id}', vars?.id ?? '');
    },
  };
  uiStore.dialogData.title = enUS.converter.addCustom;
  const AddModel = loadControl('Dialogs/AddModelDialog.svelte', {
    ...controls, converter: { changingModels: false, changeModel },
    SlidingTabs: loadControl('Common/SlidingTabs.svelte', controls),
    ContentDialog: loadControl('Dialogs/ContentDialog.svelte', {
      ...controls, CustomScrollViewer(payload, props) { props.children(payload); },
    }),
  });
  const html = render(AddModel, { props: { dialog: uiStore.dialogData } }).body;
  return { html, buttons, outcomes, uiStore };
}

test('Add Custom shows the full linked catalog and waits for confirmation before subscribing once', async () => {
  const link = { kind: 'addModel', url: 'https://studio.example/catalog/manifest.json', model: 'piano' };
  const requests = [];
  const reply = Promise.withResolvers();
  const review = renderAddModel(link, request => { requests.push(request); return reply.promise; });
  assert.ok(review.html.includes(link.url));
  assert.ok(review.html.includes(enUS.converter.linkedModel.replace('{id}', link.model)));
  assert.ok(review.html.includes(enUS.converter.reviewSource));
  assert.doesNotMatch(review.html, /<input|provider-address/);
  assert.deepEqual(review.buttons.map(b => b.icon), [undefined, 'Add']);
  assert.doesNotMatch(review.html, /role="tablist"/);
  assert.deepEqual(requests, []);
  const confirming = review.buttons[1].onclick();
  assert.deepEqual(requests, [{ kind: 'subscribe', address: link.url, model: link.model }]);
  assert.deepEqual(review.outcomes, []);
  reply.resolve(true);
  await confirming;
  assert.deepEqual(review.outcomes, ['Confirmed']);
  assert.equal(review.uiStore.dialogData, null);
});

test('confirming a catalog without a model uses its default and cannot close a newer dialog', async () => {
  const link = { kind: 'addModel', url: 'https://studio.example/manifest.json', model: null };
  const requests = [];
  const reply = Promise.withResolvers();
  const review = renderAddModel(link, request => { requests.push(request); return reply.promise; });
  const confirming = review.buttons[1].onclick();
  assert.deepEqual(requests, [{ kind: 'subscribe', address: link.url, model: undefined }]);
  const next = { modelLink: { ...link, model: 'flute' } };
  review.uiStore.dialogData = next;
  reply.resolve(true);
  await confirming;
  assert.deepEqual(review.outcomes, []);
  assert.equal(review.uiStore.dialogData, next);
});

test('canceling a model link leaves no subscription and manual Add Custom keeps all input methods', async () => {
  const link = { kind: 'addModel', url: 'https://studio.example/manifest.json', model: null };
  const requests = [];
  const unexpected = request => requests.push(request);
  const review = renderAddModel(link, unexpected);
  review.uiStore.closeDialog();
  await review.buttons[1].onclick();
  review.uiStore.dialogData = { modelLink: { ...link, url: 'https://other.example/manifest.json' } };
  await review.buttons[1].onclick();
  assert.deepEqual(review.outcomes, []);
  const manual = renderAddModel(undefined, unexpected);
  assert.deepEqual(manual.buttons.map(b => b.variant), ['secondary', 'accent']);
  assert.equal(manual.buttons[1].icon, 'Add');
  assert.equal(manual.buttons[1].disabled, true);
  assert.match(manual.html, /role="tablist"/);
  assert.equal((manual.html.match(/role="tab"/g) ?? []).length, 3);
  assert.match(manual.html, /Published add-on.*Local model.*Local API/);
  assert.match(manual.html, /role="tabpanel"[^>]+aria-labelledby="add-model-published"/);
  assert.doesNotMatch(manual.html, /id="provider-address"/);
  assert.match(manual.html, /id="published-source"/);
  assert.equal(manual.html.includes(link.url), false);
  assert.deepEqual(requests, []);
});

test('a source retry keeps the selected model and only asks for that catalog', async t => {
  const { store, model, converter, calls } = await hostedHarness(t);
  store.chooseModel('medium');
  const actions = [];
  converter.addon = async action => {
    actions.push(action);
    return { warnings: ['Catalog inaccessible'], selected: null };
  };
  const retry = { kind: 'refreshPublished', manual: true, source: model.published.source };
  assert.equal(await store.changeModel(retry), true);
  assert.deepEqual(actions, [retry]);
  await assert.rejects(store.changeModel({ kind: 'subscribe', address: 'https://studio.example/broken.json' }),
    /Catalog inaccessible/);
  assert.equal(store.selectedModel, 'medium');
  assert.equal(store.changingModels, false);
  assert.equal(calls.some(([k]) => ['offer', 'run'].includes(k)), false);
});

test('a hidden Converter visit reconnects approved sources without loading a score or starting a job', async t => {
  const { store, model, converter, calls, state } = await hostedHarness(t);
  const saved = globalThis.document;
  globalThis.document = { hidden:true, addEventListener() {}, removeEventListener() {} };
  t.after(() => { if (saved === undefined) delete globalThis.document; else globalThis.document = saved; });
  const actions = [];
  converter.addon = async action => {
    actions.push(action);
    return { warnings: [], selected: null };
  };
  state.models.sources = [{ source:model.published.source, name:'Studio' }];
  converter.result = async () => { throw Error('Unexpected score load'); };
  t.after(store.enter());
  await settle();
  assert.equal(store.backgrounded, true);
  assert.deepEqual(actions.filter(a => a.kind === 'refreshPublished'), [{ kind:'refreshPublished', manual:false }]);
  assert.equal(calls.some(([k]) => ['offer', 'run'].includes(k)), false);
});

test('a protected preflight can be cancelled before creating or uploading a job', async t => {
  const { store, converter, calls } = await hostedHarness(t);
  converter.cancel = async id => calls.push(['cancelRequest', id]);
  store.operation = { attempt:'waiting', stage:'paused', versionId:null };
  await store.cancel();
  store.operation = { attempt:'started', stage:'paused', versionId:'existing' };
  await store.cancel();
  store.operation = null;
  assert.deepEqual(calls.filter(([k]) => k === 'cancelRequest'), [['cancelRequest', 'waiting']]);
  assert.equal(calls.some(([k]) => ['offer', 'run'].includes(k)), false);
});
