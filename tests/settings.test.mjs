import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { compileModule } from 'svelte/compiler';
import { DEFAULT_APP_SETTINGS, accentSettings, createDefaultSettings } from '../src/shared/defaults/settings.ts';
import * as autoCorrect from '../src/shared/defaults/autoCorrect.ts';
import { getCatalogRefreshOptions, getUpdateCheckFrequencyOptions } from '../src/renderer/lib/components/Settings/settingsOptions.ts';
import { getAutoCorrectTicks, getDefaultAutoCorrectThreshold, resolveAutoCorrectThreshold } from '../src/shared/defaults/autoCorrect.ts';

const layouts = (...counts) => Object.fromEntries(counts.map((count, i) => [i, { keys: Array(count).fill('A') }]));

test('auto correct ticks use unique sorted layout key counts, including custom layouts', () => {
  assert.deepEqual(getAutoCorrectTicks(layouts(37, 21, 15, 21, 32, 0, 88)), [0, 15, 21, 32, 37, 88]);
  assert.deepEqual(getAutoCorrectTicks({}), [0]);
});

test('default uses the largest layout strictly below the configurable cutoff', () => {
  const ticks = getAutoCorrectTicks(layouts(15, 21, 32, 36, 37, 88));
  assert.equal(getDefaultAutoCorrectThreshold(ticks), 32);
  assert.equal(getDefaultAutoCorrectThreshold(ticks, 32), 21);
  assert.equal(getDefaultAutoCorrectThreshold(ticks, 36, 15), 15);
  assert.equal(getDefaultAutoCorrectThreshold(ticks, 36, 25), 32);
  assert.equal(getDefaultAutoCorrectThreshold([0, 37]), 0);
  assert.equal(DEFAULT_APP_SETTINGS.autoCorrectThreshold, 24);
});

test('missing and legacy values migrate while Off and saved layout choices survive revisits', () => {
  const ticks = [0, 15, 21, 32, 37, 88];
  assert.equal(resolveAutoCorrectThreshold(undefined, ticks), 32);
  assert.equal(resolveAutoCorrectThreshold(4, ticks), 32);
  assert.equal(resolveAutoCorrectThreshold(NaN, ticks), 32);
  for (const value of ticks) assert.equal(resolveAutoCorrectThreshold(value, ticks), value);
  assert.equal(resolveAutoCorrectThreshold(35, ticks), 32);
  assert.equal(resolveAutoCorrectThreshold(61, ticks), 37);
  assert.equal(resolveAutoCorrectThreshold(4, [0, 4, 21]), 4);
});

let harnessId = 0;
async function harness(initial = {}) {
  let saved = structuredClone({ onboardingCompleted: true, ...initial });
  let keyboardLayouts = layouts(15, 21, 32, 36, 37, 88);
  const noop = () => {};
  const folderCalls = [];
  const errors = [];
  const successes = [];
  const telemetryCalls = [];
  const themeCalls = [];
  const api = {
    settings: {
      getDataDirectory: async () => '',
      getStorageUsage: async () => ({ appDataBytes: 11, webViewCacheBytes: 0, onlineMidiBytes: 23, discoverCacheBytes: 37, totalBytes: 71 }),
      clearDiscoverCache: async () => 37,
      clearWebViewCache: async () => {},
      getSettings: async () => structuredClone(saved),
      updateSettings: async value => { saved = { ...saved, ...JSON.parse(JSON.stringify(value)) }; return true; },
      updateSongDefaults: async () => true,
      updateGlobalHotkeys: async () => true,
      resetSettings: async () => {
        // The native reset keeps the existing setup flag in state.json.
        saved = { onboardingCompleted: saved.onboardingCompleted };
        return true;
      },
    },
    games: { getKeyboardLayouts: async () => keyboardLayouts },
    songs: {
      watchFolder: async path => { folderCalls.push(['watch', path]); return true; },
      scanFolder: async path => { folderCalls.push(['scan', path]); return []; },
    },
  };
  const mocks = {
    '$shared/defaults/settings': { DEFAULT_APP_SETTINGS, accentSettings, createDefaultSettings },
    '$shared/defaults/autoCorrect': autoCorrect,
    '../backend/index.js': { api },
    '../backend/preferences.js': { saveUiPreferences: ui => api.settings.updateSettings({ ui }) },
    '../ui/notificationCenter.svelte': { notificationCenter: { info: noop, success: (...args) => successes.push(args), error: (...args) => errors.push(args) } },
    './themeStore.svelte.js': { themeStore: { setAccentColor: value => themeCalls.push(['accent', value]), setTheme: value => themeCalls.push(['theme', value]) } },
    './updateStore.svelte.js': { updateStore: { configureTimer: noop } },
    '../infrastructure/logger.js': { logger: { setVerbosity: noop, setDebugMode: noop } },
    '../infrastructure/telemetry.js': { telemetry: { setEnabled: async enabled => { telemetryCalls.push(enabled); return true; } } },
    '../i18n': { t: key => key },
  };
  const source = stripTypeScriptTypes(readFileSync(new URL('../src/renderer/lib/state/settingsStore.svelte.ts', import.meta.url), 'utf8'));
  const key = `__settingsHarness${++harnessId}`;
  globalThis[key] = mocks;
  const compiled = compileModule(source.replace(/^import \{([^}]+)\} from '([^']+)';/gm,
    (_, names, path) => `const {${names}} = globalThis.${key}[${JSON.stringify(path)}];`),
  { filename: 'settingsStore.svelte.js', generate: 'client' }).js.code
    .replace("'svelte/internal/client'", JSON.stringify(import.meta.resolve('svelte/internal/client')));
  const { settingsStore: store } = await import(`data:text/javascript;base64,${Buffer.from(compiled).toString('base64')}`);
  delete globalThis[key];
  return { store, api, folderCalls, errors, successes, telemetryCalls, themeCalls, saved: () => saved, setLayouts: counts => { keyboardLayouts = layouts(...counts); } };
}

test('the local AI reminder can be disabled, restored on restart and enabled again', async () => {
  const h = await harness();
  await h.store.init();
  assert.equal(h.store.settings.alerts.localTranscription, true);
  assert.equal(await h.store.setAlert('localTranscription', false), true);
  const restored = await harness(h.saved());
  await restored.store.init();
  assert.equal(restored.store.settings.alerts.localTranscription, false);
  assert.equal(await restored.store.setAlert('localTranscription', true), true);
  assert.deepEqual(restored.saved().alerts, DEFAULT_APP_SETTINGS.alerts);
});

test('macOS permission reminders default on and persist independently of other settings', async () => {
  const h = await harness({ alerts: { macosAccessibility: false } });
  assert.deepEqual(h.store.settings.alerts, {
    localTranscription: true, macosAccessibility: true, macosAccessibilityLost: true, macosScreenRecording: true,
  });
  await h.store.init();
  assert.deepEqual(h.store.settings.alerts, {
    localTranscription: true, macosAccessibility: false, macosAccessibilityLost: true, macosScreenRecording: true,
  });
  const writes = [];
  const save = h.api.settings.updateSettings;
  h.api.settings.updateSettings = async patch => { writes.push(patch); return save(patch); };
  h.api.settings.updateSongDefaults = () => assert.fail('Permission reminders must not resync playback');
  const pending = h.store.setAlert('macosScreenRecording', false);
  assert.equal(h.store.settings.alerts.macosScreenRecording, false);
  assert.equal(await pending, true);
  assert.equal(await h.store.setAlert('macosAccessibilityLost', false), true);
  assert.equal(await h.store.setAlert('macosAccessibility', true), true);
  assert.deepEqual(writes, [
    { alerts: { localTranscription: true, macosAccessibility: false, macosAccessibilityLost: true, macosScreenRecording: false } },
    { alerts: { localTranscription: true, macosAccessibility: false, macosAccessibilityLost: false, macosScreenRecording: false } },
    { alerts: { localTranscription: true, macosAccessibility: true, macosAccessibilityLost: false, macosScreenRecording: false } },
  ]);
  const restored = await harness(h.saved());
  await restored.store.init();
  assert.deepEqual(restored.store.settings.alerts, {
    localTranscription: true, macosAccessibility: true, macosAccessibilityLost: false, macosScreenRecording: false,
  });
  assert.equal(await restored.store.resetAllDefaults(), true);
  assert.deepEqual(restored.store.settings.alerts, DEFAULT_APP_SETTINGS.alerts);
});

test('a failed macOS reminder write restores the toggle and reports the failure', async () => {
  const h = await harness();
  h.api.settings.updateSettings = async () => false;
  assert.equal(await h.store.setAlert('macosAccessibility', false), false);
  assert.equal(h.store.settings.alerts.macosAccessibility, true);
  assert.equal(h.errors.length, 1);
});

test('switching presets and restarting keeps the custom swatch available for recall', async () => {
  const h = await harness();
  const writes = [];
  const save = h.api.settings.updateSettings;
  h.api.settings.updateSettings = async patch => { writes.push(patch); return save(patch); };
  h.api.settings.updateSongDefaults = () => assert.fail('Accent changes must not resync playback');
  const custom = { accentColor: '#3B0A7C', customAccentColor: '#3B0A7C', useCustomAccentColor: true };
  const blue = { ...custom, accentColor: '#0078D4', useCustomAccentColor: false };
  h.store.applyAccent(custom);
  h.store.applyAccent(blue);
  await settle();
  assert.deepEqual(writes, [{ ui: custom }, { ui: blue }]);
  assert.equal(h.store.settings.ui.locale, DEFAULT_APP_SETTINGS.ui.locale);
  assert.deepEqual(h.themeCalls, [['accent', '#3B0A7C'], ['accent', '#0078D4']]);
  const restored = await harness(h.saved());
  await restored.store.init();
  assert.equal(restored.store.settings.ui.customAccentColor, '#3B0A7C');
  assert.equal(restored.store.settings.ui.useCustomAccentColor, false);
  assert.deepEqual(restored.themeCalls[0], ['accent', '#0078D4']);
  restored.store.applyAccent(custom);
  assert.deepEqual(restored.themeCalls.at(-1), ['accent', '#3B0A7C']);
  assert.equal(restored.saved().ui.useCustomAccentColor, true);
});

test('reset restores preferences while retaining the live session, game and onboarding state', async () => {
  const session = { onboardingCompleted: true, activeGameId: 'game', selectedInstrumentIds: { game: 'instrument' },
    selectedLayoutIds: { 'game/instrument': 'layout' }, ui: { lastViewedPage: 'studio', playback: { positionSeconds: 19 } } };
  const h = await harness({ ...session, theme: 'Light', autoCorrectThreshold: 32 });
  await h.store.init();
  const writes = [];
  h.api.settings.resetSettings = async () => true;
  h.api.settings.getSettings = async () => structuredClone(session);
  h.api.settings.updateSettings = async patch => { writes.push(patch); return true; };
  assert.equal(await h.store.resetAllDefaults(), true);
  assert.equal(h.store.settings.theme, DEFAULT_APP_SETTINGS.theme);
  for (const [key, expected] of Object.entries(session)) {
    assert.deepEqual(JSON.parse(JSON.stringify(h.store.settings[key])), expected);
    assert.ok(writes.every(write => !(key in write)));
  }
});

test('a failed reset never overwrites persisted preferences with defaults', async () => {
  const h = await harness({ theme: 'Light', autoCorrectThreshold: 32 });
  await h.store.init();
  h.api.settings.resetSettings = async () => { throw new Error('write failed'); };
  assert.equal(await h.store.resetAllDefaults(), false);
  assert.equal(h.store.settings.theme, 'Light');
  assert.equal(h.saved().theme, 'Light');
  assert.ok(h.errors.length);
});

test('smooth scrolling defaults on, survives a restart when disabled, and resets independently of animation speed', async () => {
  const h = await harness({ ui: { animationTiming: 0.3 } });
  await h.store.init();
  assert.equal(h.store.settings.smoothScrolling, true);
  h.store.update('smoothScrolling', false);
  await settle();
  const reloaded = await harness(h.saved());
  await reloaded.store.init();
  assert.equal(reloaded.store.settings.smoothScrolling, false);
  assert.equal(reloaded.store.settings.ui.animationTiming, 0.3);
  await reloaded.store.resetAllDefaults();
  assert.equal(reloaded.saved().smoothScrolling, true);
});

test('reduced piano roll effects are opt-in, persist independently of animation speed, and reset', async () => {
  const h = await harness({ ui: { animationTiming: 0.3 } });
  await h.store.init();
  assert.equal(h.store.settings.reducePianoRollEffects, false);
  h.store.update('reducePianoRollEffects', true);
  await settle();
  const reloaded = await harness(h.saved());
  await reloaded.store.init();
  assert.equal(reloaded.store.settings.reducePianoRollEffects, true);
  assert.equal(reloaded.store.settings.ui.animationTiming, 0.3);
  reloaded.store.resetAllDefaults();
  await settle();
  assert.equal(reloaded.saved().reducePianoRollEffects, false);
});

test('tray preferences default, persist, reload and reset independently', async () => {
  const h = await harness();
  await h.store.init();
  assert.equal(h.store.settings.minimizeToTray, false);
  assert.equal(h.store.settings.closeToTray, false);
  h.store.update('minimizeToTray', true);
  h.store.update('closeToTray', true);
  await settle();
  const reloaded = await harness(h.saved());
  await reloaded.store.init();
  assert.equal(reloaded.store.settings.minimizeToTray, true);
  assert.equal(reloaded.store.settings.closeToTray, true);
  reloaded.store.resetAllDefaults();
  await settle();
  assert.equal(reloaded.saved().minimizeToTray, false);
  assert.equal(reloaded.saved().closeToTray, false);
});

test('ordinary preference saves cannot overwrite native MIDI device selection with a stale snapshot', async () => {
  const h = await harness({ midiInputPortId: 'native-selected-device' });
  await h.store.init();
  const writes = [];
  h.api.settings.updateSettings = async patch => { writes.push(patch); return true; };
  h.store.settings.midiInputPortId = null;
  h.store.update('theme', 'Light');
  await settle();
  assert.ok(writes.length > 0);
  assert.ok(writes.every(patch => !Object.hasOwn(patch, 'midiInputPortId')));
});

test('volume normalization defaults on, persists when disabled, and resets to on', async () => {
  const h = await harness();
  await h.store.init();
  assert.equal(h.store.settings.volumeNormalization, true);
  h.store.update('volumeNormalization', false);
  await settle();
  const reloaded = await harness(h.saved());
  await reloaded.store.init();
  assert.equal(reloaded.store.settings.volumeNormalization, false);
  reloaded.store.resetAllDefaults();
  await settle();
  assert.equal(reloaded.saved().volumeNormalization, true);
});

test('doNotRepeatPlayedSongs defaults on, persists when disabled, notifies listeners, and resets to on', async () => {
  const h = await harness();
  await h.store.init();
  const notifications = [];
  h.store.onDoNotRepeatPlayedSongsChanged = value => notifications.push(value);
  assert.equal(h.store.settings.doNotRepeatPlayedSongs, true);
  h.store.update('doNotRepeatPlayedSongs', false);
  await settle();
  assert.deepEqual(notifications, [false]);
  const reloaded = await harness(h.saved());
  await reloaded.store.init();
  assert.equal(reloaded.store.settings.doNotRepeatPlayedSongs, false);
  reloaded.store.resetAllDefaults();
  await settle();
  assert.equal(reloaded.saved().doNotRepeatPlayedSongs, true);
});

test('song, note, hotkey and full resets restore the shared defaults without mutating them', async () => {
  const h = await harness({ defaultHoldNotes: false, defaultMergeNotes: true,
    fetchSongDetailsFromSources: false, resolveSongDetailsFromFilename: false,
    defaultTranspose: 'Down', defaultSpeed: 2, defaultMergeToleranceMs: 300 });
  await h.store.init();
  for (const key of ['fetchSongDetailsFromSources', 'resolveSongDetailsFromFilename']) {
    assert.equal(DEFAULT_APP_SETTINGS[key], true);
    assert.equal(h.store.settings[key], false);
  }
  const nativeDefaults = [];
  h.api.settings.updateSongDefaults = async value => { nativeDefaults.push(value); return true; };
  h.store.resetSongDefaults();
  h.store.resetNotesDefaults();
  await settle();
  for (const key of ['defaultBaseKeyOffset', 'defaultKeyOffset', 'autoDetectBaseKey', 'defaultTranspose',
    'fetchSongDetailsFromSources', 'resolveSongDetailsFromFilename',
    'defaultSpeed', 'defaultHoldNotes', 'defaultMergeNotes', 'defaultMergeToleranceMs', 'defaultTapThresholdMs']) {
    assert.equal(h.store.settings[key], DEFAULT_APP_SETTINGS[key], key);
    assert.equal(h.saved()[key], DEFAULT_APP_SETTINGS[key], `saved ${key}`);
    assert.equal(nativeDefaults.at(-1)[key], DEFAULT_APP_SETTINGS[key], `native ${key}`);
  }
  const original = structuredClone(DEFAULT_APP_SETTINGS);
  h.store.resetHotkeys();
  h.store.settings.hotkeys[0].key = 'F8';
  assert.deepEqual(DEFAULT_APP_SETTINGS, original, 'Editing reset hotkeys must not change the shared defaults');
  h.store.resetAllDefaults();
  await settle();
  assert.deepEqual(JSON.parse(JSON.stringify(h.store.settings.ui)), original.ui);
  h.store.settings.ui.studio.zoomX = 250;
  assert.deepEqual(DEFAULT_APP_SETTINGS, original, 'Reset settings must own their nested objects');
  assert.deepEqual(h.themeCalls.slice(-2), [['theme', original.theme], ['accent', original.ui.accentColor]]);
});

test('reset controls follow changed defaults rather than copying fallback literals', async (t) => {
  const original = structuredClone(DEFAULT_APP_SETTINGS);
  t.after(() => Object.assign(DEFAULT_APP_SETTINGS, original));
  Object.assign(DEFAULT_APP_SETTINGS, { defaultTranspose: 'Up', defaultSpeed: 0.8,
    defaultHoldNotes: true, defaultMergeNotes: false, defaultMergeToleranceMs: 135,
    defaultTapThresholdMs: 55, repressGapMs: 37, theme: 'Light', ui: { ...original.ui, accentColor: '#112233' } });
  const h = await harness();
  await h.store.init();
  h.store.settings.defaultSpeed = 3;
  h.store.settings.defaultHoldNotes = false;
  h.store.settings.defaultMergeNotes = true;
  h.store.resetSongDefaults();
  h.store.resetNotesDefaults();
  await settle();
  assert.equal(h.saved().defaultTranspose, 'Up');
  assert.equal(h.saved().defaultSpeed, 0.8);
  assert.equal(h.saved().defaultMergeToleranceMs, 135);
  assert.equal(h.saved().defaultTapThresholdMs, 55);
  h.store.resetAllDefaults();
  await settle();
  assert.equal(h.saved().repressGapMs, 37);
  assert.deepEqual(h.themeCalls.slice(-2), [['theme', 'Light'], ['accent', '#112233']]);
});

test('settings initialization migrates and saves the old default, and reload preserves a chosen value', async () => {
  for (const initial of [{}, { autoCorrectThreshold: 4 }]) {
    const h = await harness(initial);
    await h.store.init();
    assert.equal(h.store.settings.autoCorrectThreshold, 32);
    assert.equal(h.saved().autoCorrectThreshold, 32);
    h.store.update('autoCorrectThreshold', 21);
    await h.store.init();
    assert.equal(h.store.settings.autoCorrectThreshold, 21);
    h.store.update('autoCorrectThreshold', 0);
    await h.store.init();
    assert.equal(h.store.settings.autoCorrectThreshold, 0);
  }
});

test('layout refresh updates slider stops and reset uses the current layout default', async () => {
  const h = await harness({ autoCorrectThreshold: 32 });
  await h.store.init();
  h.setLayouts([15, 21, 25, 36, 61]);
  await h.store.refreshAutoCorrectLayouts(h.store.settings.autoCorrectThreshold);
  assert.deepEqual([...h.store.autoCorrectThresholdTicks], [0, 15, 21, 25, 36, 61]);
  assert.equal(h.store.settings.autoCorrectThreshold, 25);
  assert.equal(h.saved().autoCorrectThreshold, 25);
  h.store.update('autoCorrectThreshold', 61);
  h.store.resetAllDefaults();
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(h.store.settings.autoCorrectThreshold, 25);
  assert.equal(h.saved().autoCorrectThreshold, 25);
});

const settle = () => new Promise(resolve => setImmediate(resolve));

test('re-press gap defaults to 20ms and survives save, reload, and overlap mode switches', async () => {
  const h = await harness();
  await h.store.init();
  assert.equal(h.store.settings.repressGapMs, 20);
  h.store.update('repressGapMs', 65);
  await settle();
  assert.equal(h.saved().repressGapMs, 65);
  h.store.update('overlapBehavior', 'hold');
  await settle();
  await h.store.init();
  assert.equal(h.store.settings.repressGapMs, 65);
  h.store.update('overlapBehavior', 'retrigger');
  await settle();
  assert.equal(h.store.settings.repressGapMs, 65);
  h.store.resetSongDefaults();
  assert.equal(h.store.settings.repressGapMs, 65);
  h.store.resetAllDefaults();
  await settle();
  assert.equal(h.store.settings.repressGapMs, 20);
  assert.equal(h.saved().repressGapMs, 20);
});

test('re-press gap stores whole milliseconds within 0..1000 and handles invalid input', async () => {
  const h = await harness();
  await h.store.init();
  for (const [input, expected] of [[0, 0], [-10, 0], [65.7, 66], [2000, 1000], [NaN, 20], [Infinity, 20]]) {
    h.store.update('repressGapMs', input);
    await settle();
    assert.equal(h.store.settings.repressGapMs, expected);
    assert.equal(h.saved().repressGapMs, expected);
  }
});

test('rapid gap edits and mode switches serialize only their latest pending values', async () => {
  const h = await harness();
  await h.store.init();
  const writes = [], finish = [];
  let defaultsUpdates = 0;
  h.api.settings.updateSettings = patch => {
    writes.push(patch);
    return new Promise(resolve => finish.push(resolve));
  };
  h.api.settings.updateSongDefaults = async () => { defaultsUpdates++; return true; };
  h.store.update('repressGapMs', 25);
  for (let value = 26; value <= 100; value++) h.store.update('repressGapMs', value);
  h.store.update('overlapBehavior', 'hold');
  assert.deepEqual(writes, [{ repressGapMs: 25 }]);
  finish.shift()(true);
  await settle();
  assert.deepEqual(writes, [{ repressGapMs: 25 }, { repressGapMs: 100, overlapBehavior: 'hold' }]);
  finish.shift()(true);
  await settle();
  assert.equal(defaultsUpdates, 0);
});

test('overlap cards stay capped and the re-press field can wrap below them', () => {
  const picker = readFileSync(new URL('../src/renderer/lib/components/Settings/OverlapBehaviorPicker.svelte', import.meta.url), 'utf8');
  assert.match(picker, /\.options\s*\{[^}]*minmax\(0, 320px\)/);
  assert.match(picker, /\.overlap-setting\s*\{[^}]*flex-wrap:\s*wrap/);
  assert.match(picker, /<GradientSweep\b[^>]*flex:\s*1 1 320px/);
});

test('overlap behavior defaults to retrigger, preserves saved choices, and resets with player settings', async () => {
  const h = await harness();
  await h.store.init();
  assert.equal(h.store.settings.overlapBehavior, 'retrigger');
  h.store.update('overlapBehavior', 'hold');
  await settle();
  assert.equal(h.saved().overlapBehavior, 'hold');
  await h.store.init();
  assert.equal(h.store.settings.overlapBehavior, 'hold');
  h.store.resetSongDefaults();
  assert.equal(h.store.settings.overlapBehavior, 'hold');
  h.store.resetAllDefaults();
  await settle();
  assert.equal(h.store.settings.overlapBehavior, 'retrigger');
  assert.equal(h.saved().overlapBehavior, 'retrigger');
});

test('rapid overlap switches keep only the latest pending choice and avoid unrelated native work', async () => {
  const h = await harness({ overlapBehavior: 'hold' });
  await h.store.init();
  const writes = [];
  const finish = [];
  let defaultsUpdates = 0;
  h.api.settings.updateSettings = patch => {
    writes.push(patch);
    return new Promise(resolve => finish.push(resolve));
  };
  h.api.settings.updateSongDefaults = async () => { defaultsUpdates++; return true; };
  h.store.update('overlapBehavior', 'retrigger');
  for (let i = 0; i < 501; i++) {
    h.store.update('overlapBehavior', i % 2 === 0 ? 'hold' : 'retrigger');
  }
  assert.equal(h.store.settings.overlapBehavior, 'hold');
  assert.deepEqual(writes, [{ overlapBehavior: 'retrigger' }]);
  finish.shift()(true);
  await settle();
  assert.deepEqual(writes, [{ overlapBehavior: 'retrigger' }, { overlapBehavior: 'hold' }]);
  finish.shift()(true);
  await settle();
  h.store.update('overlapBehavior', 'hold');
  await settle();
  assert.equal(writes.length, 2);
  assert.equal(defaultsUpdates, 0);
});

test('overlap write failures still flush the latest switch and allow future saves', async () => {
  const h = await harness({ overlapBehavior: 'hold' });
  await h.store.init();
  const writes = [];
  let rejectWrite;
  h.api.settings.updateSettings = patch => {
    writes.push(patch);
    return writes.length === 1 ? new Promise((_, reject) => { rejectWrite = reject; }) : Promise.resolve(true);
  };
  h.store.update('overlapBehavior', 'retrigger');
  h.store.update('overlapBehavior', 'hold');
  const originalError = console.error;
  try {
    console.error = () => {};
    rejectWrite(new Error('temporary write failure'));
    await settle();
  } finally {
    console.error = originalError;
  }
  assert.deepEqual(writes, [{ overlapBehavior: 'retrigger' }, { overlapBehavior: 'hold' }]);
  h.store.update('overlapBehavior', 'retrigger');
  await settle();
  assert.deepEqual(writes.at(-1), { overlapBehavior: 'retrigger' });
});

test('reset discards pending overlap switches before saving defaults', async () => {
  const h = await harness({ overlapBehavior: 'hold' });
  await h.store.init();
  const writes = [];
  let finishWrite;
  h.api.settings.updateSettings = patch => {
    writes.push(patch);
    return writes.length === 1 ? new Promise(resolve => { finishWrite = resolve; }) : Promise.resolve(true);
  };
  h.store.update('overlapBehavior', 'retrigger');
  h.store.update('overlapBehavior', 'hold');
  h.store.update('overlapBehavior', 'retrigger');
  h.store.update('repressGapMs', 80);
  h.store.resetAllDefaults();
  await settle();
  finishWrite(true);
  await settle();
  assert.equal(writes.length, 2);
  assert.equal(writes.at(-1).overlapBehavior, 'retrigger');
  assert.equal(h.store.settings.overlapBehavior, 'retrigger');
  assert.equal(writes.at(-1).repressGapMs, 20);
});

test('startup watches the saved MIDI folder before scanning changes made while the app was closed', async () => {
  const h = await harness({ midiFolder: 'C:/Music', autoScanMidiFolder: true });
  let scanOptions;
  const scan = h.api.songs.scanFolder;
  h.api.songs.scanFolder = (path, options) => {
    scanOptions = options;
    return scan(path);
  };
  await h.store.init();
  await h.store.midiFolderReady;
  assert.deepEqual(h.folderCalls, [['watch', 'C:/Music'], ['scan', 'C:/Music']]);
  assert.deepEqual(scanOptions, { includeSongs: false });
  const disabled = await harness({ midiFolder: 'C:/Music', autoScanMidiFolder: false });
  await disabled.store.init();
  await disabled.store.midiFolderReady;
  assert.deepEqual(disabled.folderCalls, [['watch', null]]);
});

test('startup reads preferences and the data directory while the platform query is pending', async () => {
  const h = await harness({ midiFolder: 'C:/Music', autoScanMidiFolder: true });
  const platform = Promise.withResolvers();
  const calls = [];
  h.api.system = { getSnapshot: () => platform.promise };
  const read = h.api.settings.getSettings;
  h.api.settings.getSettings = () => { calls.push('settings'); return read(); };
  h.api.settings.getDataDirectory = async () => { calls.push('directory'); return 'C:/Data'; };
  const loading = h.store.init();
  await settle();
  assert.deepEqual(calls.sort(), ['directory', 'settings']);
  assert.deepEqual(h.folderCalls, []);
  platform.resolve({ environment: { desktopSession: 'windows' } });
  await loading;
  await h.store.midiFolderReady;
  assert.equal(h.store.dataLocationPath, 'C:/Data');
  assert.equal(h.store.isWindows, true);
  assert.deepEqual(h.folderCalls, [['watch', 'C:/Music'], ['scan', 'C:/Music']]);
});

test('settings are ready while the startup folder scan is pending', async () => {
  const h = await harness({ midiFolder: 'C:/Music', autoScanMidiFolder: true });
  const scan = Promise.withResolvers();
  h.api.songs.scanFolder = () => scan.promise;
  await h.store.init();
  let done = false;
  const ready = h.store.midiFolderReady.then(() => { done = true; });
  await settle();
  assert.deepEqual(h.folderCalls, [['watch', 'C:/Music']]);
  assert.equal(done, false);
  scan.resolve([]);
  await ready;
  assert.equal(done, true);
});

test('folder changes, toggles, clearing, and reset keep the watcher in sync', async () => {
  const h = await harness({ midiFolder: 'C:/Music' });
  await h.store.init();
  await h.store.midiFolderReady;
  h.folderCalls.length = 0;
  h.store.update('autoScanMidiFolder', false);
  await settle();
  assert.deepEqual(h.folderCalls, [['watch', null]]);
  h.folderCalls.length = 0;
  h.store.update('midiFolder', 'D:/Songs');
  await settle();
  assert.deepEqual(h.folderCalls, [['watch', null]]);
  h.folderCalls.length = 0;
  h.store.updateMultiple({ midiFolder: 'E:/MIDIs', autoScanMidiFolder: true });
  await settle();
  assert.deepEqual(h.folderCalls, [['watch', 'E:/MIDIs'], ['scan', 'E:/MIDIs']]);
  h.folderCalls.length = 0;
  h.store.update('midiFolder', '');
  await settle();
  assert.deepEqual(h.folderCalls, [['watch', null]]);
  h.folderCalls.length = 0;
  h.store.update('midiFolder', 'C:/Music');
  h.store.resetAllDefaults();
  await settle();
  assert.deepEqual(h.folderCalls.at(-1), ['watch', null]);
});

test('rapid folder switches serialize watch and scan operations', async () => {
  const h = await harness();
  let finishScan;
  h.api.songs.scanFolder = path => {
    h.folderCalls.push(['scan', path]);
    return new Promise(resolve => { finishScan = resolve; });
  };
  h.store.update('midiFolder', 'C:/First');
  await settle();
  h.store.update('midiFolder', 'D:/Second');
  h.store.update('autoScanMidiFolder', false);
  await settle();
  assert.deepEqual(h.folderCalls, [['watch', 'C:/First'], ['scan', 'C:/First']]);
  finishScan([]);
  await settle();
  assert.deepEqual(h.folderCalls.at(-1), ['scan', 'D:/Second']);
  finishScan([]);
  await settle();
  assert.deepEqual(h.folderCalls.at(-1), ['watch', null]);
});

test('watch failures report an error and do not prevent switching to a valid folder', async () => {
  const h = await harness();
  const watch = h.api.songs.watchFolder;
  h.api.songs.watchFolder = async path => {
    if (path === 'missing') throw new Error('Folder is missing');
    return watch(path);
  };
  h.store.update('midiFolder', 'missing');
  const originalError = console.error;
  try {
    console.error = () => {};
    await settle();
  } finally {
    console.error = originalError;
  }
  assert.match(h.errors[0][1], /Folder is missing/);
  h.store.update('midiFolder', 'C:/Music');
  await settle();
  assert.deepEqual(h.folderCalls, [['watch', 'C:/Music'], ['scan', 'C:/Music']]);
});


test('storage ignores stale scans and keeps previous measurements on a refresh failure', async () => {
  const h = await harness();
  let finish;
  h.api.settings.getStorageUsage = () => new Promise(resolve => { finish = resolve; });
  const stale = h.store.refreshStorage();
  h.api.settings.getStorageUsage = async () => ({ appDataBytes: 19, webViewCacheBytes: 0, onlineMidiBytes: 0, discoverCacheBytes: 0, totalBytes: 19 });
  await h.store.refreshStorage();
  finish({ appDataBytes: 99, webViewCacheBytes: 0, onlineMidiBytes: 0, discoverCacheBytes: 0, totalBytes: 99 });
  await stale;
  assert.equal(h.store.storageUsage.totalBytes, 19);
  h.api.settings.getStorageUsage = async () => { throw new Error('Storage offline'); };
  await h.store.refreshStorage();
  assert.equal(h.store.storageUsage.totalBytes, 19);
  assert.match(h.store.storageError, /Storage offline/);
  assert.equal(h.store.storageLoading, false);
});

test('Clear Cache starts both cleanups once and waits for both before refreshing usage', async () => {
  const h = await harness();
  const webview = Promise.withResolvers();
  const discover = Promise.withResolvers();
  const calls = [];
  h.api.settings.clearWebViewCache = () => { calls.push('webview'); return webview.promise; };
  h.api.settings.clearDiscoverCache = () => { calls.push('discover'); return discover.promise; };
  h.api.settings.getStorageUsage = async () => { calls.push('refresh'); return { totalBytes: 34 }; };
  const clearing = h.store.clearCache();
  discover.resolve(2 * 1024 * 1024);
  await settle();
  await h.store.clearCache();
  assert.deepEqual(calls, ['webview', 'discover']);
  assert.deepEqual(h.successes, []);
  assert.equal(h.store.isClearingCache, true);
  webview.resolve();
  await clearing;
  assert.deepEqual(calls, ['webview', 'discover', 'refresh']);
  assert.deepEqual(h.successes, [['settings.toastTitleCache', 'settings.toastCacheCleared']]);
  assert.equal(h.store.storageUsage.totalBytes, 34);
  assert.equal(h.store.isClearingCache, false);
});

test('Clear Cache still clears WebView when Discover has no files', async () => {
  const h = await harness();
  h.store.storageUsage = { discoverCacheBytes: 0, webViewCacheBytes: 0 };
  let cleared = false;
  h.api.settings.clearWebViewCache = async () => { cleared = true; };
  h.api.settings.clearDiscoverCache = async () => 0;
  await h.store.clearCache();
  assert.ok(cleared);
  assert.deepEqual(h.successes, [['settings.toastTitleCache', 'settings.webViewCacheCleared']]);
});

test('Clear Cache reports failed caches and refreshes usage even after partial cleanup', async () => {
  for (const failure of ['webview', 'discover', 'both']) {
    const h = await harness();
    const discover = Promise.withResolvers();
    h.api.settings.clearWebViewCache = async () => {
      if (failure !== 'discover') throw Error('Browser busy');
    };
    h.api.settings.clearDiscoverCache = () => discover.promise;
    const clearing = h.store.clearCache();
    await settle();
    assert.equal(h.store.isClearingCache, true);
    assert.equal(h.store.storageUsage, null);
    if (failure === 'webview') discover.resolve(37);
    else discover.reject(Error('File is in use'));
    await clearing;
    assert.deepEqual(h.successes, []);
    assert.equal(h.errors.length, 1);
    const message = h.errors[0][1];
    assert.equal(/webViewCacheSize.*Browser busy/.test(message), failure !== 'discover');
    assert.equal(/discoverCacheSize.*File is in use/.test(message), failure !== 'webview');
    assert.equal(h.store.isClearingCache, false);
    assert.equal(h.store.storageLoading, false);
    assert.equal(h.store.storageUsage.totalBytes, 71);
  }
});

test('unfinished onboarding defers runtime work, even with a saved folder', async () => {
  const h = await harness({ onboardingCompleted: false, midiFolder: 'C:/Music', autoScanMidiFolder: true });
  const hotkeys = [];
  h.api.settings.updateGlobalHotkeys = async enabled => { hotkeys.push(enabled); return true; };
  h.api.games.getKeyboardLayouts = async () => assert.fail('Game configurations are deferred until Finish');
  h.api.settings.updateSongDefaults = async () => assert.fail('The player is deferred until Finish');
  await h.store.init();
  assert.deepEqual(h.folderCalls, []);
  assert.deepEqual(hotkeys, [], 'The player does not exist yet during setup');
  assert.deepEqual(h.telemetryCalls, [], 'No Sentry initialization during setup');
  assert.equal(h.saved().autoCorrectThreshold, undefined, 'Do not write or migrate runtime settings during setup');
  assert.equal(h.saved().onboardingCompleted, false);
});

test('Finish awaits saved preferences and native song defaults before importing, then records All Songs', async () => {
  const h = await harness({ onboardingCompleted: false });
  await h.store.init();
  const calls = [];
  let finishDefaults;
  let finishPreferences;
  h.api.settings.updateSettings = async patch => {
    calls.push(['settings', JSON.parse(JSON.stringify(patch))]);
    if (!patch.onboardingCompleted) await new Promise(resolve => { finishPreferences = resolve; });
    return true;
  };
  h.api.settings.updateSongDefaults = defaults => {
    calls.push(['defaults', defaults]);
    return new Promise(resolve => { finishDefaults = resolve; });
  };
  h.api.songs.watchFolder = async path => { calls.push(['watch', path]); return true; };
  h.api.songs.scanFolder = async path => {
    calls.push(['scan', path]);
    return [
      { filePath: 'C:\\MIDIs\\One.mid' },
      { filePath: 'c:/midis/subfolder/Two.midi' },
      { filePath: 'C:/MIDIs-other/Unrelated.mid' },
    ];
  };
  const accent = { accentColor: '#0078D4', customAccentColor: '#102030', useCustomAccentColor: false };
  const finishing = h.store.finishOnboarding(
    { midiFolder: 'C:/MIDIs/', defaultHoldNotes: true, defaultSpeed: 0.75, theme: 'System', ui: { ...accent, libraryWidth: 52 } },
    { locale: 'zh-CN', animationTiming: 0.1 },
  );
  await settle();
  assert.deepEqual(calls.map(call => call[0]), ['watch', 'settings']);
  finishPreferences();
  await settle();
  assert.deepEqual(calls.map(call => call[0]), ['watch', 'settings', 'defaults']);
  assert.equal(calls[2][1].defaultHoldNotes, true);
  assert.equal(calls[2][1].defaultSpeed, 0.75);
  assert.equal(calls[1][1].theme, 'System');
  assert.equal('accentColor' in calls[1][1], false);
  assert.equal(h.store.settings.onboardingCompleted, false);
  finishDefaults(true);
  assert.equal(await finishing, 2, 'Count only songs in the selected folder, including subfolders');
  assert.deepEqual(calls.slice(3), [
    ['scan', 'C:/MIDIs/'], ['watch', 'C:/MIDIs/'],
    ['settings', { onboardingCompleted: true, telemetryOptIn: false, ui: { ...accent, locale: 'zh-CN', animationTiming: 0.1, lastViewedPage: 'songs', selectedPlaylistId: 'songs' } }],
  ]);
  assert.equal(h.store.settings.onboardingCompleted, true);
});

test('Finish imports once with monitoring disabled, and supports setup without a folder', async () => {
  const h = await harness({ onboardingCompleted: false });
  await h.store.init();
  await h.store.finishOnboarding({ midiFolder: 'C:/Music', autoScanMidiFolder: false });
  assert.deepEqual(h.folderCalls, [['watch', null], ['scan', 'C:/Music']]);
  assert.equal(h.saved().onboardingCompleted, true);
  const empty = await harness({ onboardingCompleted: false });
  await empty.store.init();
  assert.equal(await empty.store.finishOnboarding({ midiFolder: '' }), 0);
  assert.deepEqual(empty.folderCalls, [['watch', null]]);
  await empty.store.init();
  assert.equal(empty.store.settings.onboardingCompleted, true);
  assert.equal(await empty.store.resetAllDefaults(), true);
  assert.equal(empty.store.settings.onboardingCompleted, true);
  assert.equal(empty.saved().onboardingCompleted, true, 'Ordinary settings reset does not restart onboarding');
});

test('Finish applies each migration choice before scanning, while ordinary default updates leave songs alone', async () => {
  for (const songSettings of [false, true]) {
    for (const noteSettings of [false, true]) {
      const h = await harness({ onboardingCompleted: false });
      await h.store.init();
      const calls = [];
      h.api.settings.updateSongDefaults = async (defaults, application) => {
        calls.push(['defaults', defaults.defaultHoldNotes, application]);
        return true;
      };
      h.api.songs.scanFolder = async () => { calls.push(['scan']); return []; };
      await h.store.finishOnboarding({ defaultHoldNotes: true, midiFolder: 'C:/Music' }, {}, { songSettings, noteSettings });
      assert.deepEqual(calls, [['defaults', true, { songSettings, noteSettings }], ['scan']]);
      calls.length = 0;
      await h.store.syncSongDefaults();
      assert.deepEqual(calls, [['defaults', true, undefined]]);
    }
  }
});

test('failed preference/default saves cannot scan; failed imports can be retried without completing setup', async () => {
  for (const failure of ['preferences', 'defaults', 'scan', 'watch', 'completion']) {
    const h = await harness({ onboardingCompleted: false });
    await h.store.init();
    const update = h.api.settings.updateSettings;
    const defaults = h.api.settings.updateSongDefaults;
    const scan = h.api.songs.scanFolder;
    const watch = h.api.songs.watchFolder;
    if (failure === 'preferences') h.api.settings.updateSettings = async () => false;
    if (failure === 'defaults') h.api.settings.updateSongDefaults = async () => false;
    if (failure === 'scan') h.api.songs.scanFolder = async () => { throw new Error('Cannot read folder'); };
    if (failure === 'watch') h.api.songs.watchFolder = async path => { if (path) throw new Error('Cannot watch folder'); return watch(path); };
    if (failure === 'completion') h.api.settings.updateSettings = async patch => patch.onboardingCompleted ? false : update(patch);
    await assert.rejects(h.store.finishOnboarding({ midiFolder: 'C:/Music' }));
    assert.equal(h.store.settings.onboardingCompleted, false);
    assert.notEqual(h.saved().onboardingCompleted, true);
    if (failure === 'preferences' || failure === 'defaults') assert.deepEqual(h.folderCalls, [['watch', null]]);
    else assert.deepEqual(h.folderCalls.at(-1), ['watch', null]);
    h.api.settings.updateSettings = update;
    h.api.settings.updateSongDefaults = defaults;
    h.api.songs.scanFolder = scan;
    h.api.songs.watchFolder = watch;
    await h.store.finishOnboarding({ midiFolder: 'C:/Music' });
    assert.equal(h.store.settings.onboardingCompleted, true);
  }
});

test('telemetry stays off throughout unfinished setup and commits the draft choice only on success', async () => {
  for (const optedIn of [true, false]) {
    const h = await harness({ onboardingCompleted: false, telemetryOptIn: true });
    await h.store.init();
    assert.deepEqual(h.telemetryCalls, [], 'Setup must not initialize telemetry, even with an interrupted saved opt-in');
    let finishScan;
    h.api.songs.scanFolder = () => new Promise(resolve => { finishScan = resolve; });
    const finishing = h.store.finishOnboarding({ midiFolder: 'C:/Music', telemetryOptIn: optedIn });
    await settle();
    assert.equal(h.saved().telemetryOptIn, false);
    assert.deepEqual(h.telemetryCalls, []);
    finishScan([]);
    await finishing;
    assert.equal(h.saved().telemetryOptIn, optedIn);
    assert.equal(h.saved().onboardingCompleted, true);
    assert.deepEqual(h.telemetryCalls, [optedIn]);
  }
});

test('a failed onboarding scan never activates the selected telemetry opt-in', async () => {
  const h = await harness({ onboardingCompleted: false });
  await h.store.init();
  h.api.songs.scanFolder = async () => { throw new Error('Folder unavailable'); };
  await assert.rejects(h.store.finishOnboarding({ midiFolder: 'C:/Music', telemetryOptIn: true }));
  assert.deepEqual(h.telemetryCalls, []);
  assert.equal(h.saved().telemetryOptIn, false);
  assert.equal(h.saved().onboardingCompleted, false);
});

test('in-app hotkeys save, clear and reset without registering focused bindings with the OS', async () => {
  const h = await harness({ hotkeysEnabled: false });
  await h.store.init();
  const { settings } = h.store;
  const calls = [];
  h.api.settings.updateGlobalHotkeys = async (enabled, bindings) => { calls.push([enabled, bindings]); return true; };
  const globals = JSON.parse(JSON.stringify(settings.hotkeys));
  const play = settings.inAppHotkeys.find(binding => binding.action === 'PlayPause');
  assert.equal(play.key, 'Space');
  assert.ok(settings.inAppHotkeysEnabled && !settings.hotkeysEnabled);
  assert.equal(settings.inAppHotkeys.filter(binding => binding.key).length, 1);
  h.store.updateHotkey('inAppHotkeys', { ...play, key: 'KeyP', shift: true });
  assert.equal(h.saved().inAppHotkeys[0].key, 'KeyP');
  assert.deepEqual(h.saved().hotkeys, globals);
  h.store.clearHotkey('inAppHotkeys', settings.inAppHotkeys[0]);
  assert.equal(h.saved().inAppHotkeys[0].key, '');
  assert.equal(h.saved().inAppHotkeys[0].shift, false);
  h.store.updateHotkey('sheetHotkeys', { ...settings.sheetHotkeys[0], key: 'KeyI' });
  h.store.clearHotkey('pianoRollHotkeys', settings.pianoRollHotkeys[0]);
  assert.equal(h.saved().sheetHotkeys[0].key, 'KeyI');
  assert.equal(h.saved().pianoRollHotkeys[0].key, '');
  assert.deepEqual(h.saved().hotkeys, globals);
  h.store.update('inAppHotkeysEnabled', false);
  assert.equal(h.saved().inAppHotkeysEnabled, false);
  assert.deepEqual(calls, []);
  h.store.updateHotkey('hotkeys', { ...globals[0], key: 'F9' });
  assert.equal(h.saved().hotkeys[0].key, 'F9');
  assert.equal(h.saved().inAppHotkeys[0].key, '');
  h.store.resetHotkeys();
  assert.deepEqual(h.saved().hotkeys, DEFAULT_APP_SETTINGS.hotkeys);
  assert.deepEqual(h.saved().inAppHotkeys, DEFAULT_APP_SETTINGS.inAppHotkeys);
  assert.deepEqual(h.saved().sheetHotkeys, DEFAULT_APP_SETTINGS.sheetHotkeys);
  assert.deepEqual(h.saved().pianoRollHotkeys, DEFAULT_APP_SETTINGS.pianoRollHotkeys);
  assert.deepEqual(calls.map(([enabled, keys]) => [enabled, keys[0].key, keys[0].ctrl]), [[false, 'F9', true], [false, 'Space', true]]);
  await h.store.suspendHotkeys();
  assert.ok(h.store.hotkeysSuspended);
  await h.store.resumeHotkeys();
  assert.ok(!h.store.hotkeysSuspended);
});

test('hotkey registration failures are visible once and stale permission replies cannot replace newer settings', async () => {
  const h = await harness();
  await h.store.init();
  h.api.settings.updateGlobalHotkeys = async () => { throw new Error('Permission denied'); };
  await h.store.syncHotkeys();
  await h.store.syncHotkeys();
  assert.equal(h.errors.length, 1);
  assert.match(h.errors[0][1], /Permission denied/);

  let rejectPending;
  let disabled = false;
  h.api.settings.updateGlobalHotkeys = (enabled) => enabled
    ? new Promise((_, reject) => { rejectPending = reject; })
    : Promise.resolve(disabled = true);
  const pending = h.store.syncHotkeys();
  await h.store.suspendHotkeys();
  assert.equal(disabled, true, 'Disabling cannot wait behind a desktop permission prompt');
  rejectPending(new Error('Old authorization cancelled'));
  await pending;
  assert.equal(h.errors.length, 1);
});

test('desktop-selected shortcut triggers are displayed without overwriting the requested binding', async () => {
  const h = await harness();
  let bindingsChanged;
  h.api.settings.onHotkeyBindingsChanged = callback => { bindingsChanged = callback; };
  await h.store.init();
  const requested = JSON.parse(JSON.stringify(h.store.settings.hotkeys));
  bindingsChanged([{ action: 'PlayPause', trigger: 'Ctrl+Alt+P' }]);
  assert.equal(h.store.hotkeyTriggers.PlayPause, 'Ctrl+Alt+P');
  assert.deepEqual(h.store.settings.hotkeys, requested);
  bindingsChanged([]);
  assert.deepEqual(h.store.hotkeyTriggers, {});
});

test('Windows hotkey sync keeps its native bindings and does not invoke a portal read', async () => {
  const h = await harness();
  h.store.isWindows = true;
  const calls = [];
  h.api.settings.updateGlobalHotkeys = async (enabled, bindings) => { calls.push([enabled, bindings]); return true; };
  h.api.settings.getHotkeyBindings = () => { throw new Error('Windows must not read desktop portal bindings'); };
  await h.store.syncHotkeys();
  await h.store.suspendHotkeys();
  await h.store.resumeHotkeys();
  assert.deepEqual(calls.map(call => call[0]), [true, false, true]);
  assert.ok(calls.every(call => call[1] === h.store.settings.hotkeys));
  assert.deepEqual(h.errors, []);
});

test('model catalog intervals save independently from the app update schedule', async () => {
  const { store, api } = await harness();
  const writes = [];
  api.settings.updateSettings = async patch => { writes.push(patch); return true; };
  const prefs = store.settings.midiTranscription;
  const schedule = store.settings.updateCheckFrequency;
  const values = getCatalogRefreshOptions(key => key).map(option => option.value);
  assert.deepEqual(values, ['everyOpen', '10min', 'hourly', 'daily', 'weekly', 'manual']);
  assert.deepEqual(getUpdateCheckFrequencyOptions(key => key).map(option => option.value),
    ['10min', 'hourly', 'daily', 'weekly', 'launch']);
  assert.equal(prefs.catalogRefreshInterval, 'everyOpen');
  for (const value of values) {
    await store.setTranscription('catalogRefreshInterval', value);
    assert.equal(prefs.catalogRefreshInterval, value);
  }
  assert.equal(store.settings.updateCheckFrequency, schedule);
  assert.deepEqual(writes, values.map(catalogRefreshInterval => ({ midiTranscription: { catalogRefreshInterval } })));
});

test('preloading starts enabled and can change independently of retention and catalog refresh', async () => {
  const { store, api } = await harness();
  const writes = [];
  api.settings.updateSettings = async patch => { writes.push(patch); return true; };
  const prefs = store.settings.midiTranscription;
  assert.equal(prefs.preloadModels, true);
  await store.setTranscription('preloadModels', false);
  assert.equal(prefs.preloadModels, false);
  assert.equal(prefs.modelRetention, 'adaptive');
  assert.equal(prefs.catalogRefreshInterval, 'everyOpen');
  assert.deepEqual(writes, [{ midiTranscription: { preloadModels: false } }]);
});

test('model ordering and visibility save independently and roll back a rejected list edit', async () => {
  const { store, api, errors } = await harness();
  const writes = [];
  api.settings.updateSettings = async patch => { writes.push(patch); return true; };
  const prefs = store.settings.midiTranscription;
  assert.deepEqual([...prefs.hiddenModels], []);
  assert.deepEqual([...prefs.modelOrder], []);
  const order = ['dettato', 'medium', 'large'];
  assert.equal(await store.setTranscription('modelOrder', order), true);
  assert.equal(await store.setTranscription('hiddenModels', ['large']), true);
  assert.deepEqual(writes, [
    { midiTranscription: { modelOrder: order } },
    { midiTranscription: { hiddenModels: ['large'] } },
  ]);
  api.settings.updateSettings = async () => false;
  assert.equal(await store.setTranscription('hiddenModels', []), false);
  assert.deepEqual([...prefs.hiddenModels], ['large']);
  assert.deepEqual([...prefs.modelOrder], order);
  assert.equal(errors.length, 1);
});

test('model retention remembers the custom time across modes without changing the playback delay', async () => {
  const { store, api } = await harness();
  const writes = [];
  api.settings.updateSettings = async patch => { writes.push(patch); return true; };
  const prefs = store.settings.midiTranscription;
  assert.equal(prefs.modelRetention, 'adaptive');
  assert.equal(prefs.modelRetentionSeconds, 120);
  await store.setTranscription('modelRetention', 'custom');
  await store.setTranscription('modelRetentionSeconds', 137);
  await store.setTranscription('modelRetention', 'immediate');
  await store.setTranscription('modelRetention', 'adaptive');
  await store.setTranscription('modelRetention', 'custom');
  assert.equal(prefs.modelRetention, 'custom');
  assert.equal(prefs.modelRetentionSeconds, 137);
  assert.equal(prefs.resumeDelaySeconds, 120);
  assert.deepEqual(writes, [
    { midiTranscription: { modelRetention: 'custom' } },
    { midiTranscription: { modelRetentionSeconds: 137 } },
    { midiTranscription: { modelRetention: 'immediate' } },
    { midiTranscription: { modelRetention: 'adaptive' } },
    { midiTranscription: { modelRetention: 'custom' } },
  ]);
});

test('transcription patches roll back failed edits per field without undoing another dropdown', async () => {
  const { store, api, errors } = await harness();
  const saved = store.settings.midiTranscription;
  assert.equal(saved.playbackProtection, true);
  assert.equal(saved.resumeDelaySeconds, 120);
  assert.equal(saved.whenModelCanPause, 'alwaysAsk');
  assert.equal(saved.whenModelCannotPause, 'alwaysAsk');
  const writes = [];
  const pending = [];
  api.settings.updateSettings = async patch => {
    writes.push(patch);
    const d = Promise.withResolvers();
    pending.push(d);
    return d.promise;
  };
  const a = store.setTranscription('whenModelCanPause', 'pauseConversion');
  const b = store.setTranscription('whenModelCannotPause', 'keepConverting');
  const c = store.setTranscription('whenModelCanPause', 'stopConversion');
  assert.equal(saved.whenModelCanPause, 'stopConversion');
  assert.deepEqual(writes, [
    { midiTranscription: { whenModelCanPause: 'pauseConversion' } },
    { midiTranscription: { whenModelCannotPause: 'keepConverting' } },
    { midiTranscription: { whenModelCanPause: 'stopConversion' } },
  ]);
  pending[0].reject(Error('first save failed'));
  pending[1].resolve(true);
  assert.equal(await a, false);
  assert.equal(await b, true);
  assert.equal(saved.whenModelCanPause, 'stopConversion');
  pending[2].resolve(false);
  assert.equal(await c, false);
  assert.equal(saved.whenModelCanPause, 'alwaysAsk');
  assert.equal(saved.whenModelCannotPause, 'keepConverting');
  assert.equal(errors.length, 2);
  assert.equal(saved.resumeDelaySeconds, 120);
  assert.equal(saved.playbackProtection, true);
  assert.equal(store.settings.alerts.whenModelCanPause, undefined);
});
