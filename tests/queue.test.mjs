import { createProtection } from './conversion-protection-harness.mjs';
import * as sharedDefaults from '../src/shared/defaults/settings.ts';
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { compileModule } from 'svelte/compiler';
import { PlaybackPositionGate } from '../src/renderer/lib/utils/playbackPosition.ts';
import { onDestroy, onMount, untrack } from 'svelte';
import { render } from 'svelte/server';
import { loadControl } from './svelte-harness.mjs';
import * as guitarLayout from '../src/renderer/lib/utils/guitarLayout.ts';
import { isAccessibilityError, permissionAlertKey, readMacosPermissions } from '../src/renderer/lib/utils/accessibility.ts';
import * as libraryOrdering from '../src/renderer/lib/utils/libraryOrdering.ts';
import * as music from '../src/renderer/lib/utils/musicConstants.ts';
import * as playability from '../src/renderer/lib/utils/playability.ts';
import * as sessionPreferences from '../src/renderer/lib/utils/sessionPreferences.ts';

// Run the actual rune store with the Svelte runtime and an in-memory native boundary.
const source = stripTypeScriptTypes(readFileSync(new URL('../src/renderer/lib/state/playbackStore.svelte.ts', import.meta.url), 'utf8'), { mode: 'transform' });
let harnessId = 0;
async function createPlayer({ writeQueue, readQueue, writeSongSettings, readSong, readMidi, playback = {}, native = false, preferences = {} } = {}) {
  const writes = [];
  const shuffleWrites = [];
  const playbackCalls = [];
  const songSettingsWrites = [];
  const preferenceWrites = [];
  const notifications = [];
  let persisted = [];
  const songs = ['a', 'b', 'c', 'd', 'e'].map(id => ({
    id, title: id, artist: '', album: '', filePath: `${id}.mid`, durationMs: 60000,
    bpm: 120, nativeBpm: 120, bpmOverride: null, baseKey: 0, baseKeyOffset: 0, keyOffset: 0,
    transposeMode: 'Smart', speed: 1, holdNotes: false, mergeNotes: false, mergeToleranceMs: 100,
    tracks: [], notes: [], keyMarkers: [], dateAdded: '2026-01-01T00:00:00Z',
  }));
  const libraryStore = { songs, playlists: [{ id: 'songs', title: 'All Songs' }, { id: 'favorites', title: 'Favorites' }], songsByPlaylist: { favorites: songs.slice(1, 3) }, init: async () => {} };
  libraryStore.reload = async () => {};
  const gameStore = { activeGame: null, songSettingsContext: { gameId: 'game-a', instrumentId: 'lyre' },
    hasPlaybackMapping: async () => true,
    init: async () => {}, onSettingsContextChange() {}, onGameStatusChange() {} };
  const settingsStore = {
    settings: {
      autoCorrectThreshold: 21,
      alerts: { ...sharedDefaults.DEFAULT_APP_SETTINGS.alerts },
      doNotRepeatPlayedSongs: sharedDefaults.DEFAULT_APP_SETTINGS.doNotRepeatPlayedSongs,
    },
  };
  const api = {
    songs: { getSongById: async id => readSong ? readSong(id) : songs.find(song => song.id === id),
    readMidiFile: async path => readMidi(path),
    saveSongSettings: async (id, settings, scope) => {
      songSettingsWrites.push([id, settings, scope]);
      if (writeSongSettings) await writeSongSettings(id, settings, scope);
      return true;
    } },
    queue: {
      getQueue: async () => readQueue ? readQueue() : persisted,
      setQueue: async (ids, shuffledIds, shuffleOnly) => {
        writes.push([...ids]);
        shuffleWrites.push([...shuffledIds]);
        if (writeQueue) await writeQueue(ids, shuffledIds, shuffleOnly);
        persisted = ids.map(id => {
          const position = shuffledIds.indexOf(id);
          return { ...songs.find(s => s.id === id), shuffleOrder: position === -1 ? null : position };
        });
        return true;
      },
    },
    playback: new Proxy({}, { get: (_, method) => typeof method === 'string' && method.startsWith('on')
      ? (callback) => playback[method]?.(callback) ?? (() => {})
      : async (...args) => {
      playbackCalls.push([method, ...args]);
      return playback[method] ? playback[method](...args)
        : method === 'listSoundFonts' ? []
        : method === 'listPresetSoundFonts' ? ['default', 'legacy'] : true;
    } }),
  };
  const mocks = {
    '../../../shared/defaults/settings.js': sharedDefaults,
    '../backend/preferences.js': { loadUiPreferences: async () => preferences,
      saveUiPreferences: value => preferenceWrites.push(structuredClone(value)), flushUiPreferences: async () => {} },
    '../utils/sessionPreferences.js': sessionPreferences,
    '../backend/index.js': { api, isTauri: native, loadedMidiToMidiFile: song => ({ ...song }) },
    '../utils/musicConstants.js': music,
    '../utils/playability.js': playability,
    '../utils/libraryOrdering.js': libraryOrdering,
    '../ui/notificationCenter.svelte': { notificationCenter: new Proxy({}, { get: (_, method) => (...args) => notifications.push([method, ...args]) }) },
    '../utils/playbackPosition.js': { PlaybackPositionGate },
    '../utils/accessibility.js': { isAccessibilityError, permissionAlertKey, readMacosPermissions },
    './uiStore.svelte.js': { uiStore: { init: async () => {}, clearPermissionDialog() {}, studio: { ...sharedDefaults.DEFAULT_UI_PREFERENCES.studio } } },
    './gameStore.svelte.js': { gameStore },
    './libraryStore.svelte.js': { libraryStore },
    './settingsStore.svelte.js': { settingsStore },
    '../i18n': { t: (key) => key === 'titleBar.appName' ? 'Auto MIDI Player' : key === 'player.unknownArtist' ? 'Unknown Artist' : key },
  };
  mocks['./conversionProtection.js'] = createProtection({
    api, gameStore, settingsStore, uiStore: mocks['./uiStore.svelte.js'].uiStore,
    notify: mocks['../ui/notificationCenter.svelte'].notificationCenter,
  });
  const key = `__queueHarness${++harnessId}`;
  globalThis[key] = mocks;
  const compiled = compileModule(source.replace(/^import \{([^}]+)\} from '([^']+)';/gm,
    (_, names, path) => `const {${names}} = globalThis.${key}[${JSON.stringify(path)}];`),
  { filename: 'playbackStore.svelte.js', generate: 'client' }).js.code
    .replace("'svelte/internal/client'", JSON.stringify(import.meta.resolve('svelte/internal/client')));
  const { playbackStore: player } = await import(`data:text/javascript;base64,${Buffer.from(compiled).toString('base64')}`);
  delete globalThis[key];
  player.isListenMode = true;
  const { uiStore } = mocks['./uiStore.svelte.js'];
  const { conversionProtection } = mocks['./conversionProtection.js'];
  return { player, songs, writes, shuffleWrites, playbackCalls, libraryStore, songSettingsWrites, gameStore, settingsStore, uiStore, preferenceWrites, notifications, api, conversionProtection };
}
const ids = songs => songs.map(s => s.id);

test('track and song playability agree across mutes, transposition and note edits', async () => {
  const { player, gameStore } = await createPlayer();
  gameStore.activeInstrument = { keyCount: 21, minMidiNote: 48, maxMidiNote: 83 };
  player.transposeMode = 'Ignore';
  player.activeSong = {
    tracks: [{ index: 0, noteCount: 2 }, { index: 1, noteCount: 2 }],
    notes: [
      { trackIndex: 0, noteNumber: 48 }, { trackIndex: 0, pitch: 49 },
      { trackId: 2, noteNumber: 36 }, { trackId: 2, noteNumber: 86 },
    ],
  };
  const [first, second] = player.activeSong.tracks;
  assert.equal(player.getTrackPlayablePercentage(first), 50);
  assert.equal(player.getTrackPlayablePercentage(second), 0);
  assert.equal(player.playablePercentage, 25);
  player.trackVolumes[0] = 0;
  assert.equal(player.totalNotes, 2);
  assert.equal(player.accessibleNotes, 0);
  player.transposeMode = 'Up';
  assert.equal(player.getTrackPlayablePercentage(second), 100);
  assert.equal(player.accessibleNotes, 2);
  player.trackVolumes[0] = 1;
  assert.equal(player.playablePercentage, 75);
  player.activeSong.notes[1].pitch = 50;
  assert.equal(player.playablePercentage, 100);
  player.activeSong.keyOffset = 1;
  assert.equal(player.playablePercentage, 0);
  player.transposeMode = 'Smart';
  assert.equal(player.playablePercentage, 100);
});

test('metadata and per-track note arrays retain their distinct fallback rules', async () => {
  const { player } = await createPlayer();
  player.transposeMode = 'Ignore';
  player.activeSong = {
    tracks: [
      { index: 0, noteCount: 3, playablePercentage: 66, notes: [] },
      { index: 1, noteCount: 2, notes: [{ pitch: 60 }, { pitch: 20 }] },
    ],
    notes: [],
  };
  assert.equal(player.accessibleNotes, 4);
  assert.equal(player.getTrackPlayablePercentage(player.activeSong.tracks[0]), 66);
  assert.equal(player.getTrackPlayablePercentage(player.activeSong.tracks[1]), 50);
  player.activeSong.tracks[1].isMuted = true;
  assert.equal(player.accessibleNotes, 2);
  assert.equal(player.totalNotes, 3);
});

test('missed macOS denial toasts, locks Listen Mode and never resumes game input on grant', async () => {
  const h = await createPlayer();
  h.settingsStore.isMacOS = true;
  h.player.isListenMode = false;
  h.gameStore.activeGame = { id: 'Roblox', isRunning: true };
  let granted = false;
  const steps = [];
  h.api.system = { macosAccessibilityGranted: async () => { steps.push('check'); return granted; } };
  h.uiStore.requestAccessibility = () => steps.push('dialog');
  h.gameStore.focusActiveGame = async () => steps.push('focus');
  assert.equal(await h.player.play(h.songs[0]), false);
  assert.deepEqual(steps, ['check', 'dialog']);
  assert.ok(!h.playbackCalls.some(([name]) => name === 'play'));
  assert.equal(h.notifications[0][1], 'accessibility.noPermission');
  assert.equal(h.player.isListenMode, true);
  assert.equal(h.player.listenModeLocked, true);
  assert.ok(h.playbackCalls.some(([name, value]) => name === 'setListenMode' && value === true));
  granted = true;
  await h.player.refreshMacosPermissions('focus');
  assert.equal(h.player.listenModeLocked, false);
  assert.equal(h.player.isListenMode, true);
  assert.equal(await h.player.play(h.songs[1]), true);
  assert.deepEqual(steps, ['check', 'dialog', 'check']);
  assert.ok(h.preferenceWrites.some(p => p.macosPermissions?.accessibility));
  granted = false;
  assert.equal(await h.player.setListenMode(false), false);
  assert.equal(h.player.listenModeLocked, true);
  assert.equal(h.player.isListenMode, true);
  assert.equal(h.notifications.length, 2);
  assert.ok(!h.playbackCalls.some(([name, value]) => name === 'setListenMode' && value === false));
});

test('macOS offers window title access before focus and still plays after skipping it', async () => {
  const h = await createPlayer();
  h.settingsStore.isMacOS = true;
  h.player.isListenMode = false;
  h.gameStore.activeGame = { id: 'HPMA', isRunning: true, windowNames: ['Harry Potter: Magic Awakened'] };
  const steps = [];
  h.api.system = {
    macosAccessibilityGranted: async () => true,
    macosScreenRecordingGranted: async () => { steps.push('preflight'); return false; },
    requestMacosScreenRecording: () => assert.fail('playback must not prompt macOS directly'),
  };
  h.uiStore.requestAccessibility = data => {
    assert.equal(data.screenRecording, true);
    steps.push('offer');
  };
  h.gameStore.focusActiveGame = async () => steps.push('focus');
  assert.equal(await h.player.play(h.songs[0]), false);
  assert.deepEqual(steps, ['preflight', 'offer']);
  assert.ok(!h.playbackCalls.some(([name]) => name === 'play'));
  assert.equal(await h.player.play(h.songs[0]), true);
  assert.deepEqual(steps, ['preflight', 'offer', 'preflight', 'focus']);
});

test('macOS remembers prior grants and prioritizes lost Accessibility over Screen Recording', async () => {
  const h = await createPlayer();
  h.settingsStore.isMacOS = true;
  h.gameStore.activeGame = { isRunning: true, windowNames: ['Roblox'] };
  let allowed = false;
  let screen = false;
  h.api.system = {
    macosAccessibilityGranted: async () => allowed,
    macosScreenRecordingGranted: async () => screen,
  };
  const dialogs = [];
  h.uiStore.requestAccessibility = data => dialogs.push(data);
  h.settingsStore.settings.alerts.macosAccessibility = false;
  await h.player.restoreSession({ playback: { isListenMode: false }, macosPermissions: { accessibility: true } });
  assert.deepEqual(dialogs, [{ screenRecording: false, lost: true }]);
  assert.equal(h.player.listenModeLocked, true);
  assert.equal(h.player.isListenMode, true);
  assert.deepEqual(h.notifications, []);
  assert.ok(!h.playbackCalls.some(([name, value]) => name === 'setListenMode' && value === false));
  await h.player.refreshMacosPermissions('focus');
  assert.equal(dialogs.length, 1);
  allowed = true;
  h.settingsStore.settings.alerts.macosAccessibilityLost = false;
  h.uiStore.activeDialog = 'accessibility';
  await h.player.refreshMacosPermissions('focus');
  assert.deepEqual(dialogs[1], { screenRecording: true, lost: false });
  h.uiStore.activeDialog = null;
  screen = true;
  await h.player.refreshMacosPermissions('focus');
  assert.ok(h.preferenceWrites.some(p => p.macosPermissions?.screenRecording));
  screen = false;
  await h.player.refreshMacosPermissions('focus');
  assert.deepEqual(dialogs[2], { screenRecording: true, lost: true });
  allowed = false;
  await h.player.refreshMacosPermissions('focus');
  assert.equal(h.player.listenModeLocked, true);
  assert.equal(dialogs.length, 3);
});

test('muting all permission reminders does not authorize input or block process-only playback', async () => {
  const h = await createPlayer();
  h.settingsStore.isMacOS = true;
  h.settingsStore.settings.alerts = { macosAccessibility: false, macosAccessibilityLost: false, macosScreenRecording: false };
  h.uiStore.requestAccessibility = () => assert.fail('muted');
  h.gameStore.activeGame = { isRunning: true, windowNames: ['Roblox'] };
  h.gameStore.focusActiveGame = async () => true;
  h.api.system = { macosAccessibilityGranted: async () => false, macosScreenRecordingGranted: async () => false };
  await h.player.restoreSession({ playback: { isListenMode: false } });
  assert.ok(h.player.listenModeLocked && h.player.isListenMode);
  h.api.system.macosAccessibilityGranted = async () => true;
  await h.player.refreshMacosPermissions('focus');
  assert.equal(await h.player.setListenMode(false), true);
  assert.equal(await h.player.play(h.songs[0]), true);
  await h.player.handleAccessibilityFailure();
  await h.player.handleAccessibilityFailure();
  assert.equal(h.notifications.filter(n => n[1] === 'accessibility.noPermission').length, 1);
  assert.ok(h.player.listenModeLocked && h.player.isListenMode);
});

test('re-enabling a muted Accessibility reminder works before restarting AMP', async () => {
  const h = await createPlayer();
  h.settingsStore.isMacOS = true;
  h.settingsStore.setAlert = async (key, value) => {
    h.settingsStore.settings.alerts[key] = value;
    return true;
  };
  const dialogs = [];
  h.uiStore.requestAccessibility = data => dialogs.push(data);
  h.api.system = { macosAccessibilityGranted: async () => false };
  await h.player.refreshMacosPermissions('startup');
  await h.player.setPermissionReminder('macosAccessibility', false);
  await h.player.refreshMacosPermissions('focus');
  assert.equal(dialogs.length, 1);
  await h.player.setPermissionReminder('macosAccessibility', true);
  await h.player.refreshMacosPermissions('focus');
  assert.equal(dialogs.length, 2);
  assert.equal(h.player.listenModeLocked, true);
});

test('the lost Accessibility switch only silences revocations and leaves the lock and toast active', async () => {
  const h = await createPlayer();
  h.settingsStore.isMacOS = true;
  h.settingsStore.setAlert = async (key, value) => {
    h.settingsStore.settings.alerts[key] = value;
    return true;
  };
  const dialogs = [];
  h.uiStore.requestAccessibility = data => dialogs.push(data);
  let granted = false;
  h.api.system = { macosAccessibilityGranted: async () => granted };
  await h.player.setPermissionReminder('macosAccessibilityLost', false);
  await h.player.refreshMacosPermissions('startup');
  assert.deepEqual(dialogs, [{ screenRecording: false, lost: false }]);
  granted = true;
  await h.player.refreshMacosPermissions('focus');
  granted = false;
  await h.player.handleAccessibilityFailure();
  assert.equal(dialogs.length, 1);
  assert.ok(h.player.listenModeLocked && h.player.isListenMode);
  assert.equal(h.notifications[0][1], 'accessibility.noPermission');
  await h.player.setPermissionReminder('macosAccessibilityLost', true);
  await h.player.refreshMacosPermissions('focus');
  assert.deepEqual(dialogs[1], { screenRecording: false, lost: true });
  await h.player.setPermissionReminder('macosAccessibility', false);
  await h.player.setPermissionReminder('macosAccessibility', true);
  await h.player.refreshMacosPermissions('focus');
  assert.equal(dialogs.length, 2);
  granted = true;
  await h.player.refreshMacosPermissions('focus');
  granted = false;
  await h.player.refreshMacosPermissions('focus');
  assert.deepEqual(dialogs[2], { screenRecording: false, lost: true });
});

test('a queued screen reminder survives focus until granted while editing', async () => {
  const h = await createPlayer();
  h.settingsStore.isMacOS = true;
  h.gameStore.activeGame = { isRunning: true, windowNames: ['Roblox'] };
  let screen = false;
  h.api.system = { macosAccessibilityGranted: async () => true, macosScreenRecordingGranted: async () => screen };
  h.uiStore.activeDialog = 'edit';
  h.uiStore.requestAccessibility = data => { h.uiStore.permissionPrompt = data; };
  h.uiStore.clearPermissionDialog = () => { h.uiStore.permissionPrompt = null; };
  await h.player.refreshMacosPermissions('play');
  await h.player.refreshMacosPermissions('focus');
  assert.deepEqual(h.uiStore.permissionPrompt, { screenRecording: true, lost: false });
  screen = true;
  await h.player.refreshMacosPermissions('focus');
  assert.equal(h.uiStore.permissionPrompt, null);
  assert.equal(h.uiStore.activeDialog, 'edit');
});

test('macOS can deny a mode switch after preflight and still keep Listen Mode enabled', async () => {
  const h = await createPlayer({ playback: { setListenMode: async value => value } });
  h.settingsStore.isMacOS = true;
  h.settingsStore.settings.alerts.macosAccessibilityLost = false;
  h.api.system = { macosAccessibilityGranted: async () => true };
  await h.player.toggleListenMode();
  assert.ok(h.player.listenModeLocked && h.player.isListenMode);
  assert.deepEqual(h.playbackCalls.filter(([name]) => name === 'setListenMode'), [
    ['setListenMode', false], ['setListenMode', true],
  ]);
  assert.equal(h.notifications[0][1], 'accessibility.noPermission');
});

test('leaving Listen Mode mid-song offers title access and never focuses a stale game', async () => {
  const h = await createPlayer();
  h.settingsStore.isMacOS = true;
  h.gameStore.activeGame = { id: 'Roblox', isRunning: true, windowNames: ['Roblox'] };
  const steps = [];
  let finish;
  h.api.system = {
    macosAccessibilityGranted: async () => true,
    macosScreenRecordingGranted: () => new Promise(resolve => { finish = resolve; }),
  };
  h.uiStore.requestAccessibility = data => steps.push(data.screenRecording);
  h.gameStore.focusActiveGame = () => assert.fail('must not focus during a permission check');
  assert.equal(await h.player.play(h.songs[0]), true);
  assert.equal(finish, undefined);
  const toggle = h.player.toggleListenMode();
  while (!finish) await Promise.resolve();
  finish(false);
  await toggle;
  assert.deepEqual(steps, [true]);

  finish = undefined;
  const pending = h.player.play(h.songs[0]);
  while (!finish) await Promise.resolve();
  h.gameStore.activeGame = { id: 'Sky', isRunning: true };
  finish(true);
  assert.equal(await pending, false);
  assert.equal(steps.length, 1);
});

test('stopping while a macOS permission check is pending cannot open a stale dialog', async () => {
  const h = await createPlayer();
  h.settingsStore.isMacOS = true;
  h.player.isListenMode = false;
  h.gameStore.activeGame = { isRunning: true };
  let finish;
  h.api.system = { macosAccessibilityGranted: () => new Promise(resolve => { finish = resolve; }) };
  h.uiStore.requestAccessibility = () => assert.fail('stale request');
  const request = h.player.play(h.songs[0]);
  while (!finish) await Promise.resolve();
  await h.player.stop();
  finish(false);
  assert.equal(await request, false);
  assert.deepEqual(h.notifications, []);
});

test('Wayland playback allows manual focus without pretending game detection is available', async () => {
  const h = await createPlayer();
  h.gameStore.activeGame = { id: 'sky', displayName: 'Sky', isRunning: false, requiresManualFocus: true };
  h.player.isListenMode = false;
  await h.player.play(h.songs[0]);
  assert.equal(h.player.isListenMode, false);
  assert.ok(h.playbackCalls.some(call => call[0] === 'play'));
  assert.ok(h.notifications.some(call => call[1] === 'Switch to your game'));
  h.player.handleGameStatusUpdate(h.gameStore.activeGame);
  assert.equal(h.player.status, 'Playing');
});

test('output authorization errors restore playback state and a user stop wins over a late cancellation', async () => {
  const failed = await createPlayer({ playback: { play: async () => { throw new Error('Accessibility permission required'); } } });
  await failed.player.play(failed.songs[0]);
  assert.equal(failed.player.status, 'Stopped');
  assert.ok(failed.notifications.some(call => call[0] === 'error' && call[2].includes('Accessibility')));

  let rejectPlay;
  const pending = await createPlayer({ playback: { play: () => new Promise((_, reject) => { rejectPlay = reject; }) } });
  const starting = pending.player.play(pending.songs[0]);
  while (!rejectPlay) await Promise.resolve();
  await pending.player.stop();
  rejectPlay(new Error('Playback request cancelled.'));
  await starting;
  assert.equal(pending.player.status, 'Stopped');
  assert.ok(pending.notifications.every(call => call[0] !== 'error'));
});

test('a rejected native mode change retains the current Listen Mode', async () => {
  const h = await createPlayer({ playback: { setListenMode: async () => { throw new Error('Output failed'); } } });
  await assert.rejects(h.player.setListenMode(false));
  assert.equal(h.player.isListenMode, true);
});

test('Windows keeps the existing immediate playback and mode-update path', async () => {
  let finishMode;
  const h = await createPlayer({ playback: { setListenMode: () => new Promise(resolve => { finishMode = resolve; }) } });
  h.settingsStore.isWindows = true;
  await h.player.play(h.songs[0]);
  assert.equal(h.player.status, 'Playing');
  assert.deepEqual(h.playbackCalls.filter(call => call[0] === 'play'), [['play', h.songs[0].id]]);
  const changing = h.player.setListenMode(false);
  assert.equal(h.player.isListenMode, false, 'Windows retains the immediate mode update');
  finishMode(true);
  await changing;
});

test('system Play and Pause are idempotent while Toggle changes state', async () => {
  const { player, songs, playbackCalls } = await createPlayer();
  await player.setQueueList(songs.slice(0, 2));
  await player.handleMediaControl({ action: 'play' });
  await player.handleMediaControl({ action: 'play' });
  assert.equal(player.activeSong.id, 'a');
  assert.equal(player.status, 'Playing');
  assert.equal(playbackCalls.filter(([method]) => method === 'play').length, 1);
  await player.handleMediaControl({ action: 'pause' });
  await player.handleMediaControl({ action: 'pause' });
  assert.equal(player.status, 'Paused');
  assert.equal(playbackCalls.filter(([method]) => method === 'pause').length, 1);
  await player.handleMediaControl({ action: 'toggle' });
  assert.equal(player.status, 'Playing');
  await player.handleMediaControl({ action: 'stop' });
  assert.equal(player.status, 'Stopped');
  assert.equal(player.currentTimeSeconds, 0);
});

test('system Next bypasses repeat-one and Previous retains restart/history behavior', async () => {
  const { player, songs } = await createPlayer();
  await player.setQueueList(songs.slice(0, 3));
  await player.play(songs[0]);
  player.loopMode = 'single';
  await player.handleMediaControl({ action: 'next' });
  assert.equal(player.activeSong.id, 'b');
  player.currentTimeSeconds = 10;
  await player.handleMediaControl({ action: 'previous' });
  assert.equal(player.activeSong.id, 'b');
  assert.equal(player.currentTimeSeconds, 0);
  await player.handleMediaControl({ action: 'previous' });
  assert.equal(player.activeSong.id, 'a');
});

test('Studio resets the time scale and requests a vertical fit only when switching songs', async () => {
  const { player, songs, uiStore } = await createPlayer();
  songs[1].durationMs = 8000;
  songs[2].durationMs = 900000;
  uiStore.studio.zoomX = 150;
  await player.setQueueList(songs.slice(0, 3));
  await player.restoreSession({ playback: { activeSongId: 'a', isListenMode: true } });
  assert.equal(uiStore.studioFitSongId, null, 'Session restoration keeps the saved viewport');
  assert.equal(uiStore.studio.zoomX, 150);
  await player.play(songs[1]);
  assert.equal(uiStore.studioFitSongId, 'b');
  assert.equal(uiStore.studio.zoomX, 80);
  uiStore.studio.zoomX = 200;
  await player.nextTrack();
  assert.equal(uiStore.studioFitSongId, 'c', 'Only the latest song awaits a fit');
  assert.equal(uiStore.studio.zoomX, 80, 'Long and short songs use the same scale');
  uiStore.studioFitSongId = null; // Studio displayed C.
  uiStore.studio.zoomX = 120;
  await player.pause();
  await player.play();
  player.currentTimeSeconds = 10;
  await player.prevTrack();
  assert.equal(uiStore.studioFitSongId, null, 'Previous only sought to the start');
  assert.equal(uiStore.studio.zoomX, 120);
  await player.prevTrack();
  assert.equal(uiStore.studioFitSongId, 'b', 'Returning to a previous song fits it again');
  assert.equal(uiStore.studio.zoomX, 80);
  uiStore.studioFitSongId = null;
  uiStore.studio.zoomX = 40;
  await player.handleSongFinished();
  assert.equal(uiStore.studioFitSongId, 'c');
  assert.equal(uiStore.studio.zoomX, 80);
});

test('system playback retains game checks and handles empty queues', async () => {
  const { player, songs, playbackCalls } = await createPlayer();
  await player.handleMediaControl({ action: 'play' });
  await player.handleMediaControl({ action: 'next' });
  await player.handleMediaControl({ action: 'previous' });
  assert.equal(playbackCalls.filter(([method]) => method === 'play').length, 0);
  await player.setQueueList([songs[0]]);
  player.isListenMode = false;
  await player.handleMediaControl({ action: 'play' });
  assert.equal(player.status, 'Stopped', 'A media key must not bypass the game-running check');
});

test('system seek and volume use seconds, clamp values, and ignore invalid numbers', async () => {
  const { player, songs } = await createPlayer();
  await player.play(songs[0]);
  await player.handleMediaControl({ action: 'seek', seconds: 25 });
  await player.handleMediaControl({ action: 'seekBy', seconds: -5 });
  assert.equal(player.currentTimeSeconds, 20);
  await player.handleMediaControl({ action: 'seek', seconds: 999 });
  assert.equal(player.currentTimeSeconds, 60);
  await player.handleMediaControl({ action: 'seek', seconds: NaN });
  assert.equal(player.currentTimeSeconds, 60);
  await player.handleMediaControl({ action: 'volume', volume: 5 });
  assert.equal(player.volume, 2);
  await player.handleMediaControl({ action: 'volume', volume: NaN });
  assert.equal(player.volume, 2);
});

test('an artwork refresh updates all song copies without disturbing playback', async () => {
  const { player, songs } = await createPlayer();
  const song = { ...songs[0], coverArtUrl: 'asset://cover', coverArtPath: 'saved.png' };
  player.loadSong(song);
  player.currentTimeSeconds = 24;
  player.queue = [{ ...song }];
  player.shuffledQueue = [{ ...song }];
  player.autoplayQueue = [{ song: { ...song } }];
  player.historyStack = [{ ...song }];
  player.refreshLibraryMetadata([{ ...song, title: 'Matched', coverArtUrl: undefined, speed: 2 }]);
  for (const entry of [player.activeSong, player.queue[0], player.shuffledQueue[0],
      player.autoplayQueue[0].song, player.historyStack[0]]) {
    assert.equal(entry.title, 'Matched');
    assert.equal(entry.coverArtUrl, undefined);
    assert.equal(entry.coverArtPath, 'saved.png');
    assert.equal(entry.speed, song.speed);
  }
  assert.equal(player.currentTimeSeconds, 24);
  player.refreshLibraryMetadata([song]);
  assert.equal(player.activeSong.coverArtUrl, 'asset://cover');
});

test('a replacement file refreshes the resolved base key without retuning playback or saving new overrides', async () => {
  const { player, songs, songSettingsWrites } = await createPlayer();
  const original = { ...songs[0], fileHash: 'original', baseKey: 4, baseKeyOffset: 4, keyOffset: 3 };
  player.loadSong(original);
  player.queue = [{ ...original }];
  const updated = { ...original, fileHash: 'new', baseKey: -2, baseKeyOffset: -2, keyOffset: 0 };
  player.refreshLibraryMetadata([{ ...updated, fileHash: 'original' }]);
  assert.equal(player.baseKeyOffset, 4);
  player.refreshLibraryMetadata([updated]);
  assert.equal(player.baseKeyOffset, -2);
  assert.equal(player.activeSong.baseKey, -2);
  assert.equal(player.activeSong.keyOffset, 3);
  for (const status of ['Playing', 'Paused']) {
    player.status = status;
    player.refreshLibraryMetadata([{ ...updated, fileHash: status, baseKey: 1, baseKeyOffset: 1 }]);
    assert.equal(player.baseKeyOffset, -2);
    assert.equal(player.activeSong.baseKey, -2);
    assert.equal(player.queue[0].baseKeyOffset, 1);
    assert.equal(player.queue[0].keyOffset, 3);
  }
  assert.deepEqual(songSettingsWrites, []);
});

test('startup restores games during the folder scan and reads songs only after it finishes', async () => {
  const { player, settingsStore, gameStore, libraryStore } = await createPlayer();
  const scan = Promise.withResolvers();
  const events = [];
  settingsStore.midiFolderReady = scan.promise;
  gameStore.init = async () => { events.push('games'); };
  libraryStore.init = async () => { events.push('songs'); };
  const starting = player.initialize();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(events, ['games']);
  scan.resolve();
  await starting;
  assert.deepEqual(events, ['games', 'songs']);
});

test('replaying a replaced song reads the new file and key after playback ends, including after a pause', async () => {
  let reportState;
  const reads = [];
  const { player, songs, playbackCalls } = await createPlayer({
    native: true,
    preferences: { playback: { isListenMode: true } },
    playback: { onStateChanged: callback => { reportState = callback; } },
    readMidi: path => new Promise(resolve => reads.push({ path, resolve })),
  });
  await player.initialize();
  const original = { ...parsedMidi(songs[0]), fileHash: 'before', baseKey: 2, baseKeyOffset: 2 };
  const updated = { ...original, fileHash: 'after', baseKey: -3, baseKeyOffset: -3 };
  const loads = () => playbackCalls.filter(([name]) => name === 'loadMidiFile').length;
  await player.play(original);
  const count = loads();
  player.refreshLibraryMetadata([updated]);
  await player.pause();
  player.refreshLibraryMetadata([updated]);
  await player.play();
  assert.equal(loads(), count);
  assert.equal(reads.length, 0);
  assert.equal(player.baseKeyOffset, 2);
  reportState('Stopped');
  await player.play();
  assert.equal(loads(), count + 1);
  assert.equal(player.baseKeyOffset, -3);
  await player.stop();
  player.refreshLibraryMetadata([original]);
  await player.play();
  assert.equal(loads(), count + 2);
  assert.equal(player.baseKeyOffset, 2);
  assert.deepEqual(reads.map(read => read.path), [original.filePath, original.filePath]);
  reads[1].resolve(parsedMidi(original, 68));
  await new Promise(resolve => setImmediate(resolve));
  reads[0].resolve(parsedMidi(updated, 72));
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(player.activeSong.notes[0].noteNumber, 68, 'an older read must not replace the current notes');
});

test('replacing a stopped song does not overwrite an unsaved instrument key', async () => {
  const { player, songs, songSettingsWrites } = await createPlayer();
  const original = { ...songs[0], fileHash: 'original', baseKey: 4, baseKeyOffset: 4 };
  player.loadSong(original);
  player.setBaseKeyOffset(3);
  player.refreshLibraryMetadata([{ ...original, fileHash: 'updated', baseKey: -2, baseKeyOffset: -2 }]);
  await player.flushPendingSongSettings();
  assert.equal(player.baseKeyOffset, 3);
  assert.equal(songSettingsWrites.at(-1)[1].baseKey, 3);
});

test('adding a marker preserves the snapped note boundary through native sync and saving', async () => {
  const { player, songs, playbackCalls, songSettingsWrites } = await createPlayer();
  const onsets = [1001, 1004.9, 1005, 1008.384, 105348.384];
  player.loadSong({ ...songs[0], notes: onsets.map((startMs, i) => ({
    id: `note-${i}`, noteNumber: 60, startMs, startTime: startMs / 1000, lengthMs: 100,
  })) });
  for (const startMs of onsets) {
    // Isolate each onset, then place the marker just before it, as in Studio.
    player.activeSong.notes = [{ id: 'target', noteNumber: 60, startMs, startTime: startMs / 1000, lengthMs: 100 }];
    player.addKeyMarker(startMs / 1000 - 0.02, 3);
    const marker = player.selectedMarker;
    assert.ok(marker.timeMs <= startMs, `${marker.timeMs}ms must not fall after the ${startMs}ms note`);
    assert.ok(startMs - marker.timeMs < 1);
    assert.equal(marker.time, marker.timeMs / 1000);
    assert.equal(playbackCalls.findLast(([method]) => method === 'setKeyMarkers')[1]
      .find(item => item.id === marker.id).timeMs, marker.timeMs);
    await player.flushSongSettings();
    assert.ok(JSON.parse(songSettingsWrites.at(-1)[1].keyChanges)
      .some(item => item.TimeMs === marker.timeMs && item.KeyOffset === 3));
  }
});

test('chord tolerance restores and saves for the loaded instrument', async () => {
  const { player, songs, songSettingsWrites, playbackCalls } = await createPlayer();
  Object.assign(songs[0], { chordDetectionMilliseconds: 85 });
  player.loadSong(songs[0]);
  assert.equal(player.chordDetectionMilliseconds, 85);
  assert.deepEqual(playbackCalls.findLast(([method]) => method === 'setNoteProcessing'),
    ['setNoteProcessing', false, 100, 85]);
  player.setChordDetectionMilliseconds(55);
  await player.flushSongSettings();
  assert.equal(songSettingsWrites[0][1].chordDetectionMilliseconds, 55);
  assert.deepEqual(playbackCalls.findLast(([method]) => method === 'setNoteProcessing'),
    ['setNoteProcessing', false, 100, 55]);
  assert.deepEqual(songSettingsWrites[0][2], { kind: 'instrument', gameId: 'game-a', instrumentId: 'lyre' });
  player.loadSong(songs[1]);
  assert.equal(sharedDefaults.DEFAULT_APP_SETTINGS.defaultChordDetectionMilliseconds, 100);
  assert.equal(player.chordDetectionMilliseconds, sharedDefaults.DEFAULT_APP_SETTINGS.defaultChordDetectionMilliseconds,
    'A new song must not inherit the previous song tolerance');
});

test('merge and chord tolerance controls synchronize complete settings live and reset on song changes', async () => {
  const { player, songs, playbackCalls, songSettingsWrites } = await createPlayer();
  player.loadSong({ ...songs[0], mergeNotes: true, mergeToleranceMs: 175,
    chordDetectionMilliseconds: 65 });
  assert.deepEqual(playbackCalls.findLast(([method]) => method === 'setNoteProcessing'),
    ['setNoteProcessing', true, 175, 65]);
  player.setMergeToleranceMs(90);
  player.setMergeNotes(false);
  player.setChordDetectionMilliseconds(45);
  assert.deepEqual(playbackCalls.filter(([method]) => method === 'setNoteProcessing').slice(-3), [
    ['setNoteProcessing', true, 90, 65],
    ['setNoteProcessing', false, 90, 65],
    ['setNoteProcessing', false, 90, 45],
  ]);
  const beforeInvalid = playbackCalls.length;
  for (const invalid of [NaN, -1, 0, 1.5, 1001]) player.setMergeToleranceMs(invalid);
  assert.equal(playbackCalls.length, beforeInvalid);
  player.loadSong({ ...songs[1], mergeNotes: undefined, mergeToleranceMs: undefined });
  assert.deepEqual(playbackCalls.findLast(([method]) => method === 'setNoteProcessing'),
    ['setNoteProcessing', false, sharedDefaults.DEFAULT_APP_SETTINGS.defaultMergeToleranceMs, sharedDefaults.DEFAULT_APP_SETTINGS.defaultChordDetectionMilliseconds]);
  await player.flushPendingSongSettings();
  assert.equal(songSettingsWrites[0][0], 'a');
  assert.equal(songSettingsWrites[0][1].mergeMilliseconds, 90);
  assert.equal(songSettingsWrites[0][1].chordDetectionMilliseconds, 45);
});

test('native loading reapplies processing before playback and song switches do not retain old effects', async () => {
  const { player, songs, playbackCalls } = await createPlayer({ native: true });
  await player.play({ ...parsedMidi(songs[0]), mergeNotes: true, mergeToleranceMs: 200,
    chordDetectionMilliseconds: 80 });
  let loadIndex = playbackCalls.findLastIndex(([method]) => method === 'loadMidiFile');
  assert.equal(playbackCalls.slice(0, loadIndex).some(([method]) => method === 'setNoteProcessing'), false);
  assert.deepEqual(playbackCalls.slice(loadIndex).filter(([method]) => ['setNoteProcessing', 'play'].includes(method)), [
    ['setNoteProcessing', true, 200, 80], ['play', 'a'],
  ]);
  const switchIndex = playbackCalls.length;
  await player.play(parsedMidi(songs[1]));
  loadIndex = playbackCalls.findLastIndex(([method]) => method === 'loadMidiFile');
  assert.equal(playbackCalls.slice(switchIndex, loadIndex).some(([method]) => method === 'setNoteProcessing'), false,
    'Selecting a different song must not apply its effects to the previously loaded native song');
  assert.deepEqual(playbackCalls.slice(loadIndex).filter(([method]) => ['setNoteProcessing', 'play'].includes(method)), [
    ['setNoteProcessing', false, 100, sharedDefaults.DEFAULT_APP_SETTINGS.defaultChordDetectionMilliseconds], ['play', 'b'],
  ]);
});

test('processing edits to an unloaded preview cannot change the previous native song', async () => {
  const { player, songs, playbackCalls } = await createPlayer({ native: true });
  await player.play(parsedMidi(songs[0]));
  player.loadSong(parsedMidi(songs[1]));
  playbackCalls.length = 0;
  player.setMergeNotes(true);
  player.setMergeToleranceMs(180);
  await player.applyEditedSong({ ...player.activeSong, chordDetectionMilliseconds: 75 });
  assert.equal(playbackCalls.some(([method]) => method === 'setNoteProcessing'), false);
  await player.play();
  assert.deepEqual(playbackCalls.findLast(([method]) => method === 'setNoteProcessing'),
    ['setNoteProcessing', true, 180, 75]);
  await player.flushPendingSongSettings();
});

test('startup restores song, playhead, shuffle order and audio choices without starting playback', async () => {
  const { player, playbackCalls, libraryStore, writes } = await createPlayer({
    readQueue: async () => libraryStore.songs.slice(0, 3).map((song, i) => ({ ...song, shuffleOrder: [1, 2, 0][i] })),
    preferences: {
      selectedPlaylistId: 'favorites', pedalsEnabled: false,
      playback: { activeSongId: 'c', positionSeconds: 23.5, queuePlaylistId: 'favorites',
        isShuffled: true, loopMode: 'all',
        volume: 1.2, isListenMode: false, synthMode: 'raw' },
    },
  });
  await player.initialize();
  assert.equal(writes.length, 0);
  assert.equal(player.activeSong.id, 'c');
  assert.equal(player.activeQueueIndex, 0);
  assert.equal(player.currentTimeSeconds, 23.5);
  assert.equal(player.status, 'Stopped');
  assert.deepEqual(ids(player.shuffledQueue), ['c', 'a', 'b']);
  assert.equal(player.loopMode, 'all');
  assert.equal(player.queuePlaylistId, 'favorites');
  assert.equal(libraryStore.selectedPlaylistId, 'favorites');
  assert.equal(player.pedals.enabled, false);
  assert.ok(playbackCalls.some(call => call[0] === 'setListenMode' && call[1] === false));
  assert.ok(playbackCalls.some(call => call[0] === 'setSynthMode' && call[1] === 'raw'));
  assert.ok(playbackCalls.some(call => call[0] === 'setVolume' && call[1] === 120));
  assert.ok(!playbackCalls.some(call => call[0] === 'play'));
  await player.setListenMode(true);
  await player.nextTrack();
  assert.equal(player.activeSong.id, 'a');
});

test('first launch with an imported library leaves the player empty and saves no selection', async () => {
  const { player, libraryStore, playbackCalls, preferenceWrites } = await createPlayer();
  libraryStore.songs[0].dateAdded = '2026-12-14T12:00:00Z';
  await player.initialize();
  assert.equal(player.activeSong, null);
  assert.equal(player.activeQueueIndex, -1);
  assert.equal(player.durationSeconds, 0);
  assert.equal(player.status, 'Stopped');
  assert.equal(player.hasPlayableSong, false);
  assert.ok(!playbackCalls.some(([method]) => method === 'loadMidiFile' || method === 'play'));
  await player.flushPersistence();
  assert.equal(preferenceWrites.at(-1).playback.activeSongId, null);
});

test('a saved queue with no selection waits for Play before loading its first song', async () => {
  const { player, songs } = await createPlayer({
    preferences: { playback: { activeSongId: null, isListenMode: true } },
  });
  await player.setQueueList([songs[2], songs[1]]);
  await player.initialize();
  assert.equal(player.activeSong, null);
  assert.equal(player.activeQueueIndex, -1);
  assert.deepEqual(ids(player.queue), ['c', 'b']);
  await player.togglePlay();
  assert.equal(player.activeSong.id, 'c');
  assert.equal(player.activeQueueIndex, 0);
});

test('initialize restores the saved queue selection instead of picking its first song', async () => {
  const { player, songs, playbackCalls } = await createPlayer({
    preferences: { playback: { activeSongId: 'c', positionSeconds: 14, isListenMode: true } },
  });
  await player.setQueueList(songs.slice(0, 4));
  await player.initialize();
  assert.equal(player.activeSong.id, 'c');
  assert.equal(player.activeQueueIndex, 2);
  assert.equal(player.currentTimeSeconds, 14);
  assert.ok(!playbackCalls.some(call => call[0] === 'play'));
});

test('a session survives recreation and clamps a restored position to song duration', async () => {
  const first = await createPlayer();
  await first.player.setQueueList(first.songs.slice(0, 3), 0, 'favorites');
  first.player.loadSong(first.songs[1]);
  first.player.currentTimeSeconds = 200;
  await first.player.toggleShuffle();
  first.player.loopMode = 'single';
  await first.player.flushPersistence();
  const saved = first.preferenceWrites.at(-1);
  const ranks = first.shuffleWrites.at(-1);
  assert.equal('shuffledSongIds' in saved.playback, false);
  assert.equal(first.writes.length, 2, 'progress and flush do not rewrite the queue');
  const second = await createPlayer({ preferences: saved,
    readQueue: async () => first.songs.slice(0, 3).map(song => ({ ...song, shuffleOrder: ranks.indexOf(song.id) })),
  });
  await second.player.initialize();
  assert.equal(second.player.activeSong.id, 'b');
  assert.equal(second.player.activeQueueIndex, 0);
  assert.equal(second.player.currentTimeSeconds, 60);
  assert.deepEqual(ids(second.player.shuffledQueue), ranks);
  assert.equal(second.player.loopMode, 'single');
  await second.player.toggleShuffle();
  assert.deepEqual(second.writes.at(-1), ['a', 'b', 'c']);
  assert.deepEqual(second.shuffleWrites.at(-1), []);
  assert.equal(second.player.activeQueueIndex, 1);
});

test('shuffle toggle and its retry must not replace hidden queue entries', async () => {
  const modes = [];
  const { player, songs } = await createPlayer({ writeQueue: async (_, __, only) => {
    modes.push(only);
    if (modes.length === 2) throw new Error('temporary write failure');
  } });
  await player.setQueueList(songs.slice(0, 3));
  await player.toggleShuffle();
  await player.flushPersistence();
  assert.deepEqual(modes, [false, true, true]);
});

test('reset audio defaults leaves playback and saved queue positions untouched', async () => {
  const { player, songs, writes, preferenceWrites } = await createPlayer();
  await player.setQueueList(songs.slice(0, 3));
  player.loadSong(songs[1]);
  player.currentTimeSeconds = 15;
  player.loopMode = 'single';
  await player.toggleShuffle();
  const queue = ids(player.shuffledQueue);
  player.volume = 0.5;
  player.synthMode = 'raw';
  player.pedals.enabled = false;
  await player.resetAudioPreferences();
  await player.flushPersistence();
  const last = preferenceWrites.at(-1).playback;
  assert.equal(last.volume, sharedDefaults.DEFAULT_UI_PREFERENCES.playback.volume);
  assert.equal(last.synthMode, sharedDefaults.DEFAULT_UI_PREFERENCES.playback.synthMode);
  assert.equal(player.pedals.enabled, sharedDefaults.DEFAULT_UI_PREFERENCES.pedalsEnabled);
  assert.equal(last.positionSeconds, 15);
  assert.equal(last.activeSongId, 'b');
  assert.equal(last.loopMode, 'single');
  assert.equal(last.isShuffled, true);
  assert.deepEqual(ids(player.shuffledQueue), queue);
  assert.equal(writes.length, 2);
});

test('checkpoints skip unchanged state and the final flush always drains settings writes', async () => {
  const { player, songs, preferenceWrites } = await createPlayer();
  player.loadSong(songs[0]);
  player.persistSession(0);
  player.persistSession(0);
  assert.equal(preferenceWrites.length, 1);
  player.currentTimeSeconds = 8;
  player.persistSession(8);
  assert.equal(preferenceWrites.length, 2);
  await player.flushPersistence();
  assert.equal(preferenceWrites.length, 3);
  assert.equal(preferenceWrites.at(-1).playback.positionSeconds, 8);
});

test('a deleted selection leaves the player empty and unranked queue rows follow shuffled rows', async () => {
  const { player, songs, libraryStore } = await createPlayer();
  player.queue = [{ ...songs[0], shuffleOrder: 3 }, { ...songs[1], shuffleOrder: 0 }, { ...songs[2], shuffleOrder: null }];
  await player.restoreSession({ selectedPlaylistId: 'deleted', playback: {
    activeSongId: 'deleted', queuePlaylistId: 'deleted', positionSeconds: 22,
    isShuffled: true,
  } });
  assert.equal(player.activeSong, null);
  assert.equal(player.currentTimeSeconds, 0);
  assert.equal(player.activeQueueIndex, -1);
  assert.deepEqual(ids(player.shuffledQueue), ['b', 'a', 'c']);
  assert.equal(player.queuePlaylistId, null);
  assert.equal(libraryStore.selectedPlaylistId, 'songs');
});

test('queue edits persist normal and shuffled positions together, independently of progress', async () => {
  const { player, songs, writes, shuffleWrites, preferenceWrites } = await createPlayer();
  await player.setQueueList(songs.slice(0, 3));
  player.loadSong(songs[0]);
  await player.toggleShuffle();
  const sequence = ids(player.shuffledQueue);
  await player.reorderQueue([songs[2], songs[1], songs[0]]);
  assert.deepEqual(writes.at(-1), ['c', 'b', 'a']);
  assert.deepEqual(shuffleWrites.at(-1), sequence);
  await player.playNext(songs[3]);
  await player.addToQueue(songs[4]);
  await player.removeMultipleFromQueue(['b']);
  assert.deepEqual(writes.at(-1), ['c', 'a', 'd', 'e']);
  assert.deepEqual(shuffleWrites.at(-1), ['a', 'd', 'c', 'e']);
  await player.loadQueueFromDb();
  assert.deepEqual(ids(player.shuffledQueue), ['a', 'd', 'c', 'e']);
  const count = writes.length;
  player.persistSession(5);
  await player.flushPersistence();
  assert.equal(writes.length, count);
  assert.ok(preferenceWrites.every(p => !('shuffledSongIds' in p.playback)));
  await player.clearQueue();
  assert.deepEqual(writes.at(-1), []);
  assert.deepEqual(shuffleWrites.at(-1), []);
});

test('Play after restoration loads the engine and seeks to the saved position', async () => {
  const { player, songs, playbackCalls } = await createPlayer({ native: true });
  songs[1].notes = [{ pitch: 60, startTime: 0, duration: 1 }];
  await player.setQueueList(songs.slice(0, 3));
  await player.restoreSession({ playback: { activeSongId: 'b', positionSeconds: 12.5, isListenMode: true } });
  await player.play();
  assert.ok(playbackCalls.some(call => call[0] === 'loadMidiFile' && call[1] === 'b.mid'));
  assert.ok(playbackCalls.some(call => call[0] === 'seek' && call[1] === 12500));
  assert.equal(player.status, 'Playing');
});

test('manual key offsets stay relative to the detected base and save to the selected instrument', async () => {
  const { player, songs, gameStore, playbackCalls, songSettingsWrites } = await createPlayer();
  gameStore.activeInstrument = { id: 'lyre', notes: Array.from({ length: 21 }, (_, i) => 48 + i) };
  player.loadSong({ ...songs[0], baseKey: 3, baseKeyOffset: 3 });
  assert.equal(player.keyOffset, 0);
  assert.equal(player.keyOffsetBase, 3);
  assert.equal(player.effectiveKeyOffset, 3);
  const zero = music.generateKeyOptions(player.keyOffsetBase).find(option => option.value === 0);
  assert.equal(zero.noteDisplay, 'D#');
  assert.equal(music.getKeyNoteNameWithOctave(player.activeKeyAdjustment.offset), 'D\u266f3');
  player.setKeyOffset(2);
  assert.equal(player.keyOffset, 2);
  assert.equal(player.baseKeyOffset, 3);
  assert.equal(player.activeSong.baseKey, 3);
  assert.deepEqual(playbackCalls.at(-1), ['setKeyOffset', 5]);
  await player.flushPendingSongSettings();
  assert.equal(songSettingsWrites[0][1].key, 2);
  assert.equal(songSettingsWrites[0][1].baseKey, 3);
  assert.equal(songSettingsWrites[0][2].instrumentId, 'lyre');
  player.setTransposeMode('Ignore');
  assert.equal(player.keyOffsetBase, 0);
  assert.equal(player.effectiveKeyOffset, 2);
  assert.deepEqual(playbackCalls.at(-1), ['setKeyOffset', 2]);
  await player.flushPendingSongSettings();
});

test('chord pads suppress Smart and preserve manual offsets, markers and the saved keyboard setting', async () => {
  const { player, songs, gameStore, playbackCalls } = await createPlayer();
  gameStore.activeInstrument = { id: 'ukulele', keyCount: 14 };
  player.loadSong({ ...songs[0], baseKey: -4, baseKeyOffset: -4, keyOffset: 0, transposeMode: 'Smart' });
  assert.equal(player.effectiveKeyOffset, -4);
  gameStore.isChordPadsMode = true;
  await player.syncPitchSettings();
  assert.deepEqual(playbackCalls.slice(-2), [['setTransposeMode', 'Ignore'], ['setKeyOffset', 0]]);
  assert.equal(player.activeKeyAdjustment, null);
  assert.equal(player.activeSong.transposeMode, 'Smart');
  player.setKeyOffset(2);
  assert.equal(player.effectiveKeyOffset, 2);
  player.enableKeyChangeMarkers = true;
  player.activeSong.keyMarkers = [{ timeMs: 0, keyOffset: 3 }];
  assert.equal(player.activeKeyAdjustment.offset, 3);
  gameStore.isChordPadsMode = false;
  await player.syncPitchSettings();
  assert.deepEqual(playbackCalls.slice(-2), [['setTransposeMode', 'Smart'], ['setKeyOffset', -2]]);
  await player.flushPendingSongSettings();
});

test('Smart applies the saved base only to instruments within the auto-correct threshold', async () => {
  const { player, songs, gameStore, settingsStore, playbackCalls } = await createPlayer();
  player.loadSong({ ...songs[0], baseKey: -2, baseKeyOffset: -2, keyOffset: 1 });
  for (const [threshold, instrument, expectedBase] of [
    [21, null, 0],
    [0, { id: 'lyre', keyCount: 21 }, 0],
    [15, { id: 'lyre', keyCount: 21 }, 0],
    [21, { id: 'lyre', keyCount: 21 }, -2],
    [32, { id: 'lyre', keyCount: 21 }, -2],
    [21, { id: 'piano', keyCount: 88 }, 0],
    [88, { id: 'piano', keyCount: 88 }, -2],
    [21, { id: 'empty', keyCount: 0 }, 0],
    [21, { id: 'custom', notes: [60, 62, 64] }, -2],
  ]) {
    settingsStore.settings.autoCorrectThreshold = threshold;
    gameStore.activeInstrument = instrument;
    assert.equal(player.keyOffsetBase, expectedBase, `threshold ${threshold}, instrument ${instrument?.id}`);
    assert.equal(player.effectiveKeyOffset, 1 + expectedBase);
    await player.syncKeyOffset();
    assert.deepEqual(playbackCalls.at(-1), ['setKeyOffset', 1 + expectedBase]);
    assert.equal(player.keyOffset, 1, 'The manual offset is preserved');
    assert.equal(player.activeSong.baseKey, -2, 'The saved base is preserved');
    assert.equal(player.baseKeyOffset, -2);
  }
  settingsStore.settings.autoCorrectThreshold = 21;
  gameStore.activeInstrument = { id: 'lyre', keyCount: 21 };
  for (const mode of ['Ignore', 'Up', 'Down']) {
    player.transposeMode = mode;
    assert.equal(player.effectiveKeyOffset, 1);
  }
  player.transposeMode = 'Smart';
  player.baseKeyOffset = 0;
  assert.equal(player.keyOffsetBase, 0);
});

test('editing a loaded marker replaces its stale legacy label when saving the new offset', async () => {
  const { player, songs, songSettingsWrites } = await createPlayer();
  songs[0].keyMarkers = [{ id: 'legacy', timeMs: 1000, time: 1, keyOffset: -26,
    key: 'A♯0', noteDisplay: 'A♯0', offsetDisplay: '-26', label: 'A♯0 (-26)', transpose: 2 }];
  player.loadSong(songs[0]);
  player.updateKeyMarker('legacy', 5);
  await player.flushSongSettings();
  const [marker] = JSON.parse(songSettingsWrites[0][1].keyChanges);
  assert.equal(marker.Label, 'F');
  assert.equal(marker.KeyOffset, 5);
  assert.equal(marker.TimeMs, 1000);
  assert.equal(marker.Transpose, 2);
});

test('saving old in-memory markers stores text labels and keeps their numeric offsets', async () => {
  const { player, songs, songSettingsWrites } = await createPlayer();
  songs[0].keyMarkers = [{ id: 'legacy', timeMs: 183013, keyOffset: -26,
    key: 'A♯0 (-26)', noteDisplay: 'A♯0 (-26)', offsetDisplay: '-26', label: 'A♯0 (-26)', transpose: 2 }];
  player.loadSong(songs[0]);
  await player.setPlaybackSpeed(1.25);
  await player.flushSongSettings();
  assert.deepEqual(JSON.parse(songSettingsWrites[0][1].keyChanges), [
    { TimeMs: 183013, KeyOffset: -26, Transpose: 2, Label: 'A♯0' },
  ]);
});

test('loading leaves markers empty until an explicit Studio scan, then saves them for reopening', async () => {
  const detected = [
    { timeMs: 0, keyOffset: -2, label: 'D maj', transpose: null },
    { timeMs: 2500, keyOffset: -4, label: 'E maj', transpose: 1 },
  ];
  const { player, songs, playbackCalls, songSettingsWrites } = await createPlayer({
    native: true, readMidi: async () => parsedMidi(songs[0]),
    playback: { detectKeySignatures: async () => detected },
  });
  player.loadSong(songs[0]);
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(player.activeSong.keyMarkers, []);
  assert.equal(playbackCalls.some(([method]) => method === 'detectKeySignatures'), false);
  assert.deepEqual(playbackCalls.find(([method]) => method === 'setKeyMarkers'), ['setKeyMarkers', []]);
  assert.equal(songSettingsWrites.length, 0);

  await player.autoDetectKeyChanges();
  assert.deepEqual(playbackCalls.filter(([method]) => method === 'detectKeySignatures'),
    [['detectKeySignatures', songs[0].filePath]]);
  const markers = JSON.parse(JSON.stringify(player.activeSong.keyMarkers));
  assert.deepEqual(markers.map(({ timeMs, keyOffset, noteDisplay, transpose }) =>
    ({ timeMs, keyOffset, label: noteDisplay, transpose })), detected);
  assert.deepEqual(playbackCalls.filter(([method]) => method === 'setKeyMarkers').at(-1),
    ['setKeyMarkers', markers]);
  await player.flushPendingSongSettings();
  assert.equal(songSettingsWrites.length, 1);
  assert.equal(songSettingsWrites[0][0], songs[0].id);
  assert.deepEqual(JSON.parse(songSettingsWrites[0][1].keyChanges), detected.map(marker => ({
    TimeMs: marker.timeMs, KeyOffset: marker.keyOffset, Transpose: marker.transpose, Label: marker.label,
  })));

  player.loadSong(songs[1]);
  player.loadSong(songs[0]);
  assert.deepEqual(player.activeSong.keyMarkers, markers);
  assert.equal(playbackCalls.filter(([method]) => method === 'detectKeySignatures').length, 1);
});

test('the key indicator follows the latest enabled marker across seeks and song changes', async () => {
  const { player, songs } = await createPlayer();
  const early = { id: 'early', timeMs: 1000, keyOffset: 0 };
  const late = { id: 'late', timeMs: 2500, keyOffset: -3 };
  player.loadSong({ ...songs[0], keyMarkers: [late, early] });
  player.currentTimeSeconds = 0.999;
  assert.equal(player.activeKeyMarker, null);
  player.currentTimeSeconds = 1;
  assert.equal(player.activeKeyMarker.id, 'early');
  player.currentTimeSeconds = 2.5;
  assert.equal(player.activeKeyMarker.id, 'late');
  player.activeSong.keyMarkers[0].keyOffset = 7;
  assert.equal(player.activeKeyMarker.keyOffset, 7);
  player.currentTimeSeconds = 1.5;
  assert.equal(player.activeKeyMarker.id, 'early');
  player.enableKeyChangeMarkers = false;
  assert.equal(player.activeKeyMarker, null);
  player.enableKeyChangeMarkers = true;
  player.loadSong(songs[1]);
  assert.equal(player.activeKeyMarker, null);
});

test('the guitar wheel uses the key at the playhead, including a zero marker over a transposed song', async () => {
  const { player, songs } = await createPlayer();
  const notes = [{ noteNumber: 68, startMs: 0, lengthMs: 50, trackIndex: 0 }];
  player.loadSong({ ...songs[0], notes, transposeMode: 'Ignore', keyOffset: 2, keyMarkers: [
    { id: 'reset', timeMs: 1000, keyOffset: 0 },
    { id: 'lower', timeMs: 2000, keyOffset: -3 },
  ] });
  const Wheel = loadControl('Instrument/ChordWheelControls.svelte', {
    ...guitarLayout, playbackStore: player, t: key => key, onDestroy, onMount, untrack,
    Button() {}, Dropdown() {}, ChordIcon() {},
  });
  const pads = ['I', 'II', 'III', 'IV', 'V', 'VI'].map(name => ({ name }));
  const props = {
    wheel: { positions: pads, pageCount: 1 }, pads, fretMode: true, paged: false,
    instrument: { id: 'guitar', guitar: { tuning: [64], fretCount: 24 } },
    activePitches: new Set(), activeSlots: new Set(), attacks: [], physicalMode: 'frets',
  };
  const selectedFret = () => render(Wheel, { props }).body.match(/aria-label="([IV]+)"\s+aria-pressed="true"/)?.[1];
  player.currentTimeSeconds = 0.5;
  assert.equal(player.activeKeyAdjustment, null);
  assert.equal(selectedFret(), 'VI');
  player.currentTimeSeconds = 1;
  assert.equal(selectedFret(), 'IV');
  player.currentTimeSeconds = 2;
  assert.equal(selectedFret(), 'I');
  player.currentTimeSeconds = 1.5;
  assert.equal(selectedFret(), 'IV');
  player.enableKeyChangeMarkers = false;
  assert.equal(selectedFret(), 'VI');
});

test('Smart shows its indicator only when the auto-correct threshold includes the instrument', async () => {
  const { player, songs, gameStore, settingsStore } = await createPlayer();
  assert.equal(player.activeKeyAdjustment, null, 'No song has no key indicator');
  gameStore.activeInstrument = { id: 'lyre', keyCount: 21 };
  for (const [baseKey, threshold, keyCount, expected] of [
    [0, 21, 21, 0], [5, 0, 21, null], [5, 15, 21, null], [5, 21, 88, null],
    [5, 21, 21, 5], [5, 32, 21, 5], [5, 21, 0, null],
  ]) {
    settingsStore.settings.autoCorrectThreshold = threshold;
    gameStore.activeInstrument.keyCount = keyCount;
    player.loadSong({ ...songs[0], baseKey, baseKeyOffset: baseKey, transposeMode: 'Ignore' });
    assert.equal(player.activeKeyAdjustment, null);
    player.setTransposeMode('Smart');
    assert.deepEqual(player.activeKeyAdjustment, expected === null ? null : { marker: null, offset: expected });
    for (const mode of ['Ignore', 'Up', 'Down']) {
      player.setTransposeMode(mode);
      assert.equal(player.activeKeyAdjustment, null);
    }
  }
  await player.flushPendingSongSettings();
});

test('marker indicators override Smart and disabling markers restores its check at zero', async () => {
  const { player, songs, gameStore, settingsStore } = await createPlayer();
  gameStore.activeInstrument = { id: 'lyre', keyCount: 21 };
  const marker = { id: 'marker', timeMs: 1000, keyOffset: 7 };
  player.loadSong({ ...songs[0], keyMarkers: [marker] });
  assert.deepEqual(player.activeKeyAdjustment, { marker: null, offset: 0 });
  player.currentTimeSeconds = 1;
  assert.equal(player.activeKeyAdjustment.marker.id, 'marker');
  assert.equal(player.activeKeyAdjustment.offset, 7);
  settingsStore.settings.autoCorrectThreshold = 0;
  assert.equal(player.activeKeyAdjustment.marker.id, 'marker', 'Markers remain visible with auto-correction off');
  assert.equal(player.activeKeyAdjustment.offset, 7);
  player.enableKeyChangeMarkers = false;
  assert.equal(player.activeKeyAdjustment, null);
  settingsStore.settings.autoCorrectThreshold = 21;
  assert.deepEqual(player.activeKeyAdjustment, { marker: null, offset: 0 });
  player.enableKeyChangeMarkers = true;
  player.currentTimeSeconds = 0;
  assert.deepEqual(player.activeKeyAdjustment, { marker: null, offset: 0 });
});

const parsedMidi = (song, pitch = 60) => ({
  ...song, title: 'File title', durationMs: 45000, durationSeconds: 45, bpm: 95, nativeBpm: 95,
  notes: [{ id: `${song.id}-note`, noteNumber: pitch, trackIndex: 2, startMs: 0, lengthMs: 1000 }],
  tracks: [{ index: 2, name: 'Piano', noteCount: 1, isMuted: false, muted: false }],
});

test('loading and refreshing notes preserve explicit track colors and leave accent defaults unset', async () => {
  const { player, songs } = await createPlayer({
    native: true, readMidi: async () => parsedMidi(songs[1]),
  });
  player.loadSong(parsedMidi(songs[0]));
  assert.equal(player.activeSong.tracks[0].color, undefined);
  player.loadSong(songs[1]);
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(player.activeSong.tracks[0].color, undefined);
  player.activeSong.tracks[0].color = '#FF006E';
  player.loadSong(songs[1]);
  assert.equal(player.activeSong.tracks[0].color, '#FF006E');
});

test('selecting library metadata loads Studio notes while stopped and preserves scoped settings', async () => {
  let complete;
  const { player, songs, playbackCalls } = await createPlayer({
    native: true, readMidi: () => new Promise(resolve => { complete = resolve; }),
  });
  const marker = { id: 'marker', timeMs: 1000, keyOffset: 5 };
  player.loadSong({ ...songs[0], title: 'Saved title', disabledTracks: '2', bpmOverride: 140,
    keyOffset: 3, speed: 1.5, keyMarkers: [marker] });
  assert.equal(player.activeSong.notes.length, 0);
  complete(parsedMidi(songs[0]));
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(player.activeSong.notes[0].noteNumber, 60);
  assert.equal(player.activeSong.tracks[0].index, 2);
  assert.equal(player.activeSong.tracks[0].isMuted, true);
  assert.equal(player.activeSong.title, 'Saved title');
  assert.equal(player.activeSong.bpm, 140);
  assert.equal(player.activeSong.nativeBpm, 95);
  assert.equal(player.activeSong.durationSeconds, 45);
  assert.equal(player.activeSong.keyOffset, 3);
  assert.equal(player.activeSong.speed, 1.5);
  assert.deepEqual(player.activeSong.keyMarkers, [marker]);
  assert.equal(player.status, 'Stopped');
  assert.equal(player._currentLoadedPath, null, 'Reading notes must not mark the playback engine as loaded');
  assert.equal(playbackCalls.some(([method]) => ['play', 'loadMidiFile', 'seek'].includes(method)), false);
});

test('Studio can scrub the startup preview without seeking an empty engine', async () => {
  const { player, songs, playbackCalls } = await createPlayer({
    native: true, readMidi: async () => parsedMidi(songs[0]),
  });
  player.loadSong(songs[0]);
  await new Promise(resolve => setImmediate(resolve));
  player.beginScrub();
  await player.seek(12);
  await player.seek(18.5);
  player.endScrub();
  await new Promise(resolve => setTimeout(resolve, 25));
  assert.equal(player.currentTimeSeconds, 18.5);
  assert.equal(player.isScrubbing, false);
  assert.equal(player.status, 'Stopped');
  assert.equal(player.positionGate.accepts({ timeMs: 0, seekId: 0 }), false);
  assert.equal(playbackCalls.some(([method]) => ['seek', 'loadMidiFile', 'play'].includes(method)), false);
  await player.seek(100);
  assert.equal(player.currentTimeSeconds, 45, 'Preview seeks respect the parsed duration');
  await player.seek(-1);
  assert.equal(player.currentTimeSeconds, 0);
});

test('first Play preserves the Studio preview position and seeks the loaded engine before playing', async () => {
  const { player, songs, playbackCalls } = await createPlayer({ native: true });
  const song = parsedMidi(songs[0]);
  player.loadSong(song);
  await player.seek(18.5);
  await player.play();
  const methods = playbackCalls.map(([method]) => method);
  assert.ok(methods.indexOf('loadMidiFile') < methods.indexOf('seek'));
  assert.ok(methods.indexOf('seek') < methods.indexOf('play'));
  assert.equal(playbackCalls.find(([method]) => method === 'seek')[1], 18500);
  assert.equal(player.currentTimeSeconds, 18.5);
  assert.equal(player.activeSong.notes.length, 1);
  assert.equal(player.status, 'Playing');

  await player.pause();
  const firstSeek = player.seek(20);
  const lastSeek = player.seek(22);
  await Promise.all([firstSeek, lastSeek]);
  const seeks = playbackCalls.filter(([method]) => method === 'seek');
  assert.equal(seeks.length, 2, 'Loaded-engine scrubs still coalesce into one seek per frame');
  assert.equal(seeks.at(-1)[1], 22000);
  assert.equal(player.positionGate.accepts({ timeMs: 22000, seekId: seeks.at(-1)[2] }), true);
  await player.play();
  assert.equal(player.currentTimeSeconds, 22);
  assert.equal(playbackCalls.filter(([method]) => method === 'loadMidiFile').length, 1);
  assert.equal(playbackCalls.filter(([method]) => method === 'seek').length, 2);

  await player.play(song);
  assert.equal(player.currentTimeSeconds, 0, 'Explicitly playing the song again still restarts it');
  assert.equal(playbackCalls.filter(([method]) => method === 'seek').at(-1)[1], 0);
});

test('a different song preview never seeks the previously loaded engine song', async () => {
  const { player, songs, playbackCalls } = await createPlayer({ native: true });
  await player.play(parsedMidi(songs[0]));
  await player.stop();
  player.loadSong(parsedMidi(songs[1]));
  await player.seek(15);
  assert.equal(playbackCalls.some(([method]) => method === 'seek'), false);
  assert.equal(player._currentLoadedPath, songs[0].filePath);
  await player.play();
  assert.equal(player._currentLoadedPath, songs[1].filePath);
  assert.equal(playbackCalls.filter(([method]) => method === 'seek').at(-1)[1], 15000);
  assert.equal(player.currentTimeSeconds, 15);
});

test('seeking while the first engine load is pending starts playback at the latest preview position', async () => {
  let complete;
  const { player, songs, playbackCalls } = await createPlayer({
    native: true,
    playback: { loadMidiFile: () => new Promise(resolve => { complete = resolve; }) },
  });
  player.loadSong(parsedMidi(songs[0]));
  await player.seek(5);
  const playing = player.play();
  await new Promise(resolve => setImmediate(resolve));
  await player.seek(27);
  assert.equal(playbackCalls.some(([method]) => method === 'seek'), false);
  complete(true);
  await playing;
  assert.equal(playbackCalls.filter(([method]) => method === 'seek').at(-1)[1], 27000);
  assert.equal(player.currentTimeSeconds, 27);
});

test('a late Studio note read cannot overwrite a newer song selection', async () => {
  const pending = new Map();
  const { player, songs } = await createPlayer({
    native: true, readMidi: path => new Promise(resolve => pending.set(path, resolve)),
  });
  player.loadSong(songs[0]);
  player.loadSong(songs[1]);
  pending.get('b.mid')(parsedMidi(songs[1], 72));
  await new Promise(resolve => setImmediate(resolve));
  pending.get('a.mid')(parsedMidi(songs[0], 60));
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(player.activeSong.id, 'b');
  assert.equal(player.activeSong.notes[0].noteNumber, 72);
});

test('reselecting metadata for the same song retains parsed Studio notes', async () => {
  let reads = 0;
  const { player, songs } = await createPlayer({
    native: true, readMidi: async () => { reads++; return parsedMidi(songs[0]); },
  });
  player.loadSong(songs[0]);
  await new Promise(resolve => setImmediate(resolve));
  player.loadSong({ ...songs[0], disabledTracks: '2' });
  assert.equal(player.activeSong.notes.length, 1);
  assert.equal(player.activeSong.tracks[0].isMuted, true);
  assert.equal(reads, 1);
});

test('songs with parsed notes or missing files do not trigger another Studio file read', async () => {
  let reads = 0;
  const { player, songs } = await createPlayer({ native: true, readMidi: async () => { reads++; } });
  player.loadSong(parsedMidi(songs[0]));
  player.loadSong({ ...songs[1], isMissing: true });
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(reads, 0);
});

test('hold-note timing reaches the engine and persists in the selected song scope', async () => {
  const { player, songs, playbackCalls, songSettingsWrites } = await createPlayer();
  player.loadSong({ ...songs[0], holdNotes: true, tapThresholdMs: 125 });
  assert.deepEqual(playbackCalls.find(([method]) => method === 'setNoteTiming'), ['setNoteTiming', true, 125]);
  player.setTapThresholdMs(240);
  player.setHoldNotes(false);
  assert.deepEqual(playbackCalls.filter(([method]) => method === 'setNoteTiming').at(-1), ['setNoteTiming', false, 240]);
  for (const invalid of [NaN, -1, 0.5, 10001]) player.setTapThresholdMs(invalid);
  assert.equal(player.tapThresholdMs, 240);
  await player.flushPendingSongSettings();
  assert.equal(songSettingsWrites[0][1].tapThresholdMs, 240);
  assert.equal(songSettingsWrites[0][1].holdNotes, false);
  assert.deepEqual(songSettingsWrites[0][2], { kind: 'instrument', gameId: 'game-a', instrumentId: 'lyre' });
  await player.applyEditedSong({ ...songs[0], holdNotes: true, tapThresholdMs: 80 });
  assert.deepEqual(playbackCalls.filter(([method]) => method === 'setNoteTiming').at(-1), ['setNoteTiming', true, 80]);
  player.loadSong(songs[1]);
  assert.equal(player.tapThresholdMs, 0, 'An older song must not inherit the previous threshold');
});

test('a missing layout at launch explains how to recover and blocked navigation preserves the queue position', async () => {
  const { player, songs, playbackCalls, gameStore, notifications } = await createPlayer({ preferences: { playback: { isListenMode: true } } });
  gameStore.hasPlaybackMapping = async () => false;
  await player.initialize();
  assert.deepEqual(notifications.at(-1), ['error', 'player.playbackUnavailable', 'player.chooseValidLayout']);
  await player.setQueueList(songs);
  await player.nextTrack();
  assert.equal(player.activeQueueIndex, -1);
  assert.equal(player.activeSong, null);
  assert.deepEqual(player.historyStack, []);
  assert.equal(playbackCalls.some(([method]) => method === 'play'), false);
  gameStore.hasPlaybackMapping = async () => true;
  await player.togglePlay();
  assert.deepEqual(playbackCalls.filter(([method]) => method === 'play'), [['play', songs[0].id]]);
  await player.nextTrack();
  gameStore.hasPlaybackMapping = async () => false;
  await player.prevTrack();
  assert.equal(player.activeQueueIndex, 1);
  assert.deepEqual(ids(player.historyStack), [songs[0].id]);
  gameStore.hasPlaybackMapping = async () => true;
  await player.prevTrack();
  assert.equal(player.activeSong.id, songs[0].id);
  assert.deepEqual(player.historyStack, []);
});

test('Play during instrument switching waits for the refreshed settings and the mapping acknowledgement', async () => {
  const { player, songs, gameStore, libraryStore, playbackCalls } = await createPlayer();
  let releaseSettings;
  libraryStore.reload = () => new Promise(resolve => { releaseSettings = resolve; });
  let releaseMapping;
  const mapping = new Promise(resolve => { releaseMapping = resolve; });
  gameStore.hasPlaybackMapping = () => mapping;
  const refresh = player.refreshSongSettingsContext();
  const superseded = player.play(songs[1]);
  const play = player.play(songs[0]);
  await new Promise(resolve => setImmediate(resolve));
  releaseSettings();
  await refresh;
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(playbackCalls.some(([method]) => method === 'play'), false);
  releaseMapping(true);
  assert.equal(await superseded, false);
  assert.equal(await play, true);
  assert.deepEqual(playbackCalls.filter(([method]) => method === 'play'), [['play', songs[0].id]]);
});

test('Windows can retry the same song with Play after the engine rejects its start', async () => {
  let valid = false;
  const h = await createPlayer({ playback: { play: () => {
    if (!valid) throw new Error('Choose an instrument with a valid layout in Instrument View.');
    return true;
  } } });
  h.settingsStore.isWindows = true;
  await h.player.play(h.songs[0]);
  assert.equal(h.player.status, 'Stopped');
  assert.match(h.notifications.at(-1)[2], /valid layout/);
  valid = true;
  await h.player.togglePlay();
  assert.equal(h.player.status, 'Playing');
});

test('library removal flushes settings and queued writes before closing only affected playback', async () => {
  let finishQueueWrite;
  const h = await createPlayer({ writeQueue: () => new Promise(resolve => { finishQueueWrite = resolve; }) });
  h.player.loadSong(h.songs[0]);
  await h.player.setPlaybackSpeed(1.25);
  const queued = h.player.addToQueue(h.songs.slice(0, 2));
  await new Promise(resolve => setImmediate(resolve));
  let finished = false;
  const preparing = h.player.prepareSongRemoval(['a']).then(() => { finished = true; });
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(finished, false);
  finishQueueWrite();
  await queued;
  await preparing;
  assert.equal(h.player.activeSong, null);
  assert.equal(h.songSettingsWrites[0][0], 'a');
  assert.equal(h.songSettingsWrites[0][1].speed, 1.25);
  assert.ok(h.playbackCalls.some(([method]) => method === 'stop'));
  h.player.loadSong(h.songs[1]);
  await h.player.prepareSongRemoval(['a']);
  assert.equal(h.player.activeSong.id, 'b');
});

test('a debounced Studio save captures the original song, instrument, and settings', async () => {
  const { player, songs, gameStore, songSettingsWrites } = await createPlayer();
  player.loadSong(songs[0]);
  await player.setPlaybackSpeed(1.5);
  gameStore.songSettingsContext = { gameId: 'game-b', instrumentId: 'piano' };
  player.loadSong(songs[1]);
  await player.flushPendingSongSettings();
  assert.equal(songSettingsWrites.length, 1);
  assert.equal(songSettingsWrites[0][0], 'a');
  assert.equal(songSettingsWrites[0][1].speed, 1.5);
  assert.deepEqual(songSettingsWrites[0][2], { kind: 'instrument', gameId: 'game-a', instrumentId: 'lyre' });
  assert.equal(songs[0].speed, 1.5, 'Queue and library copies retain the saved setting');
  assert.equal(player.playbackSpeed, 1);
});

test('Studio never falls back to a global save without a selected game instrument', async () => {
  const { player, songs, gameStore, songSettingsWrites } = await createPlayer();
  gameStore.songSettingsContext = null;
  player.loadSong(songs[0]);
  await player.setPlaybackSpeed(1.5);
  await player.flushPendingSongSettings();
  assert.equal(songSettingsWrites.length, 0);
});

test('Studio and Tracks show zero while muted and restore the previous track level on unmute', async () => {
  const { player, songs } = await createPlayer();
  songs[0].tracks = [{ index: 0, isMuted: false }];
  player.loadSong(songs[0]);
  const track = player.activeSong.tracks[0];
  await player.setTrackVolume(0, 0.37);
  await player.setTrackMuted(0, true);
  assert.equal(player.getTrackLevel(track), 0);
  await player.setTrackMuted(0, false);
  assert.equal(player.getTrackLevel(track), 0.37);
  await player.setTrackVolume(0, 0);
  assert.equal(player.getTrackLevel(track), 0);
  await player.setTrackMuted(0, false);
  assert.equal(player.getTrackLevel(track), 1);
  await player.flushPendingSongSettings();
});

test('Studio Solo restores manual mutes and fader levels across solo changes without saving temporary mutes', async () => {
  const { player, songs, songSettingsWrites, playbackCalls } = await createPlayer();
  const tracks = [0, 1, 2].map(index => ({ index, isMuted: false }));
  player.loadSong({ ...songs[0], tracks, disabledTracks: '2' });
  player.trackVolumes = { 0: 0.42, 1: 0.63, 2: 0.37 };
  const levels = () => player.activeSong.tracks.map(track => player.getTrackLevel(track));
  await player.toggleTrackSolo(0);
  assert.deepEqual(levels(), [0.42, 0, 0]);
  assert.equal(player.soloTrackIndex, 0);
  await player.toggleTrackSolo(2);
  assert.deepEqual(levels(), [0, 0, 0.37]);
  player.scheduleAutoSaveSongSettings();
  await player.flushPendingSongSettings();
  assert.equal(songSettingsWrites.at(-1)[1].disabledTracks, '2');
  await player.toggleTrackSolo(2);
  assert.equal(player.soloTrackIndex, null);
  assert.deepEqual(levels(), [0.42, 0.63, 0]);
  assert.deepEqual(playbackCalls.filter(([name]) => name === 'setTrackMuted').slice(-3),
    [['setTrackMuted', 0, false], ['setTrackMuted', 1, false], ['setTrackMuted', 2, true]]);
  await player.toggleTrackSolo(0);
  await player.setTrackMuted(1, false);
  assert.equal(player.soloTrackIndex, null);
  assert.deepEqual(levels(), [0.42, 0.63, 0]);
  await player.toggleTrackSolo(1);
  player.loadSong({ ...songs[1], tracks, disabledTracks: null });
  assert.equal(player.soloTrackIndex, null);
  assert.deepEqual(levels(), [1, 1, 1]);
});

test('switching instruments flushes old edits before loading the new instrument settings', async () => {
  let release;
  const gate = new Promise(resolve => { release = resolve; });
  const { player, songs, gameStore, songSettingsWrites, playbackCalls } = await createPlayer({
    writeSongSettings: () => gate,
    readSong: id => ({ ...songs.find(song => song.id === id), speed: 0.75, keyOffset: -3,
      disabledTracks: '1', keyMarkers: [], chordDetectionMilliseconds: 70,
      mergeNotes: true, mergeToleranceMs: 140, enableKeyChangeMarkers: false }),
  });
  songs[0].tracks = [{ index: 0, isMuted: true }, { index: 1, isMuted: false }];
  player.loadSong(songs[0]);
  player.trackVolumes[0] = 0;
  player.setBaseKeyOffset(4);
  gameStore.songSettingsContext = { gameId: 'game-a', instrumentId: 'piano' };
  const refreshing = player.refreshSongSettingsContext();
  assert.equal(player.isChangingSongContext, true);
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(songSettingsWrites[0][2].instrumentId, 'lyre');
  release();
  await refreshing;
  assert.equal(player.playbackSpeed, 0.75);
  assert.equal(player.activeSong.keyOffset, -3);
  assert.equal(player.activeSong.tracks[0].isMuted, false);
  assert.equal(player.activeSong.tracks[1].isMuted, true);
  assert.deepEqual(playbackCalls.findLast(([method]) => method === 'setNoteProcessing'),
    ['setNoteProcessing', true, 140, 70]);
  assert.equal(player.enableKeyChangeMarkers, false);
  assert.equal(player.getTrackVolume(0), 1);
  assert.ok(playbackCalls.some(([method, track, volume]) => method === 'setTrackVolume' && track === 0 && volume === 1));
  assert.ok(playbackCalls.some(([method, track, muted]) => method === 'setTrackMuted' && track === 1 && muted));
  await player.setPlaybackSpeed(1.25);
  await player.flushPendingSongSettings();
  assert.equal(songSettingsWrites[1][2].instrumentId, 'piano');
});

test('update preparation stops playback and flushes debounced settings and queued writes', async () => {
  let releaseQueue;
  const queueGate = new Promise(resolve => { releaseQueue = resolve; });
  const { player, songs, playbackCalls, songSettingsWrites } = await createPlayer({ writeQueue: () => queueGate });
  const queued = player.setQueueList(songs.slice(0, 2));
  player.activeSong = songs[0];
  player.playbackSpeed = 1.5;
  player.scheduleAutoSaveSongSettings();
  let finished = false;
  const preparing = player.prepareForUpdate().then(() => { finished = true; });
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(songSettingsWrites.length, 1);
  assert.equal(songSettingsWrites[0][1].speed, 1.5);
  assert.ok(playbackCalls.some(([method]) => method === 'stop'));
  assert.equal(finished, false);
  releaseQueue();
  await Promise.all([queued, preparing]);
  assert.equal(finished, true);
});

test('a failed song settings save prevents update preparation from succeeding', async () => {
  let fail = true;
  const { player, songs } = await createPlayer({ writeSongSettings: async () => {
    if (fail) throw Object.assign(new Error('Database is busy'), { stack: 'Error: Database is busy' });
  } });
  player.activeSong = songs[0];
  player.scheduleAutoSaveSongSettings();
  await assert.rejects(player.prepareForUpdate(), /Database is busy/);
  fail = false;
  await player.prepareForUpdate();
});

test('an unsaved queue blocks updating until it can be saved', async () => {
  let fail = true;
  const { player, songs } = await createPlayer({ writeQueue: async () => {
    if (fail) throw Object.assign(new Error('Queue write failed'), { stack: 'Error: Queue write failed' });
  } });
  await player.setQueueList(songs.slice(0, 2));
  await assert.rejects(player.prepareForUpdate(), /Queue write failed/);
  fail = false;
  await player.prepareForUpdate();
});

test('playing one library song queues only that song, including the initially selected song', async () => {
  const { player, songs } = await createPlayer();
  player.activeSong = songs[0];
  await player.play();
  assert.deepEqual(ids(player.queue), ['a']);
  await player.play(songs[2]);
  assert.deepEqual(ids(player.queue), ['a', 'c']);
  assert.equal(player.activeQueueIndex, 1);
});

test('playlist play replaces an existing queue even when its first song is already active', async () => {
  const { player, songs, writes } = await createPlayer();
  await player.play(songs[1]);
  await player.addToQueue(songs[4]);
  await player.playPlaylist(songs.slice(1, 4), 'favorites');
  assert.deepEqual(ids(player.queue), ['b', 'c', 'd']);
  assert.deepEqual(writes.at(-1), ['b', 'c', 'd']);
  assert.equal(player.activeSong.id, 'b');
  assert.equal(player.queuePlaylistId, 'favorites');
  await player.playPlaylist(songs.slice(1, 4), 'favorites');
  assert.equal(player.status, 'Paused');
  await player.playPlaylist(songs.slice(1, 4), 'favorites');
  assert.equal(player.status, 'Playing');
});

test('play next moves songs before the current song without corrupting its index and preserves selection order', async () => {
  const { player, songs } = await createPlayer();
  await player.setQueueList(songs);
  await player.play(songs[2]);
  await player.playNext([songs[0], songs[1], songs[2]]);
  assert.deepEqual(ids(player.queue), ['c', 'a', 'b', 'd', 'e']);
  assert.equal(player.activeQueueIndex, 0);
  await player.nextTrack();
  assert.equal(player.activeSong.id, 'a');
});

test('add to queue appends in order, ignores duplicates, and does not interrupt playback', async () => {
  const { player, songs } = await createPlayer();
  await player.play(songs[0]);
  await player.addToQueue([songs[1], songs[2], songs[1]]);
  await player.addToQueue(songs[1]);
  assert.deepEqual(ids(player.queue), ['a', 'b', 'c']);
  assert.equal(player.activeSong.id, 'a');
  assert.equal(player.status, 'Playing');
});

test('empty queue edits stay idle and play next starts at the front', async () => {
  const { player, songs } = await createPlayer();
  await player.addToQueue(songs[2]);
  await player.playNext(songs.slice(0, 2));
  assert.deepEqual(ids(player.queue), ['a', 'b', 'c']);
  assert.equal(player.activeSong, null);
  assert.equal(player.status, 'Stopped');
  await player.play();
  assert.equal(player.activeSong.id, 'a');
});

test('play next can queue the initially selected library song before playback starts', async () => {
  const { player, songs } = await createPlayer();
  player.activeSong = songs[0];
  await player.playNext(songs[0]);
  assert.deepEqual(ids(player.queue), ['a']);
  assert.equal(player.status, 'Stopped');
});

test('playing a song outside the current playlist lets its Play button reload that playlist', async () => {
  const { player, songs } = await createPlayer();
  await player.playPlaylist(songs.slice(0, 2), 'favorites');
  await player.play(songs[4]);
  assert.equal(player.queuePlaylistId, null);
  await player.playPlaylist(songs.slice(0, 2), 'favorites');
  assert.deepEqual(ids(player.queue), ['a', 'b']);
  assert.equal(player.activeSong.id, 'a');
  assert.equal(player.status, 'Playing');
});

test('queue navigation honors loop modes and Previous history', async () => {
  const { player, songs } = await createPlayer();
  await player.setQueueList(songs.slice(0, 2));
  await player.play(songs[0]);
  await player.nextTrack();
  await player.prevTrack();
  assert.equal(player.activeSong.id, 'a');
  player.loopMode = 'single';
  await player.handleSongFinished();
  assert.equal(player.activeSong.id, 'a');
  await player.nextTrack();
  assert.equal(player.activeSong.id, 'b');
  player.loopMode = 'all';
  await player.handleSongFinished();
  assert.equal(player.activeSong.id, 'a');
  player.loopMode = 'off';
  await player.nextTrack();
  await player.nextTrack();
  assert.equal(player.status, 'Stopped');
});

test('shuffle advances through its stable order and honors play next', async () => {
  const { player, songs } = await createPlayer();
  await player.setQueueList(songs.slice(0, 4));
  await player.play(songs[0]);
  player.toggleShuffle();
  await player.playNext(songs[4]);
  const expected = ids(player.shuffledQueue);
  assert.equal(expected[1], 'e');
  for (const id of expected.slice(1)) {
    await player.nextTrack(false);
    assert.equal(player.activeSong.id, id);
    assert.deepEqual(ids(player.shuffledQueue), expected);
  }
  await player.handleSongFinished();
  assert.equal(player.status, 'Stopped');
});

test('removing the active song keeps its successor after native queue reloads', async () => {
  const { player, songs } = await createPlayer();
  await player.setQueueList(songs);
  await player.play(songs[2]);
  await player.removeMultipleFromQueue(['a', 'c']);
  await player.loadQueueFromDb();
  assert.equal(player.activeSong.id, 'c');
  await player.nextTrack(false);
  assert.equal(player.activeSong.id, 'd');
  await player.removeMultipleFromQueue(['d']);
  await player.removeMultipleFromQueue(['e']);
  await player.loadQueueFromDb();
  await player.nextTrack();
  assert.equal(player.status, 'Stopped');
});

test('rapid edits are persisted sequentially and a stale read cannot resurrect cleared songs', async () => {
  const resolvers = [];
  let staleRead;
  const { player, songs, writes } = await createPlayer({
    writeQueue: () => new Promise(resolve => resolvers.push(resolve)),
    readQueue: () => new Promise(resolve => { staleRead = resolve; }),
  });
  const read = player.loadQueueFromDb();
  await Promise.resolve();
  const first = player.addToQueue(songs[0]);
  const second = player.addToQueue(songs[1]);
  const clear = player.clearQueue();
  await Promise.resolve();
  assert.deepEqual(writes, [['a']]);
  staleRead([songs[4]]);
  await read;
  assert.deepEqual(ids(player.queue), []);
  resolvers.shift()();
  await first;
  await Promise.resolve();
  resolvers.shift()();
  await second;
  await Promise.resolve();
  resolvers.shift()();
  await clear;
  assert.deepEqual(writes, [['a'], ['a', 'b'], []]);
});

test('play next still takes priority when the playing song has been removed', async () => {
  const { player, songs } = await createPlayer();
  await player.setQueueList(songs.slice(0, 3));
  await player.play(songs[1]);
  await player.removeMultipleFromQueue(['b']);
  await player.playNext(songs[3]);
  await player.loadQueueFromDb();
  await player.nextTrack();
  assert.equal(player.activeSong.id, 'd');
  await player.nextTrack();
  assert.equal(player.activeSong.id, 'c');
});

test('editing a song synchronizes every displayed copy and keeps parsed notes and tracks', async () => {
  const { player, songs, playbackCalls, libraryStore, gameStore } = await createPlayer();
  gameStore.activeInstrument = { id: 'lyre', keyCount: 21 };
  const song = songs[1];
  libraryStore.songsByPlaylist.favorites = [{ ...song }];
  await player.play(song);
  player.activeSong.tracks = [{ index: 7 }];
  await player.applyEditedSong({ ...song, title: 'Updated', baseKey: -2, baseKeyOffset: -2,
    keyOffset: 5, bpmOverride: 180, speed: 1.5, mergeNotes: true, mergeToleranceMs: 250, holdNotes: true,
    chordDetectionMilliseconds: 90 });
  assert.equal(player.activeSong.title, 'Updated');
  assert.equal(player.queue[0].title, 'Updated');
  assert.equal(libraryStore.songsByPlaylist.favorites[0].mergeToleranceMs, 250);
  assert.equal(player.activeSong.tracks[0].index, 7);
  assert.equal(player.mergeNotes, true);
  assert.equal(player.mergeToleranceMs, 250);
  assert.deepEqual(playbackCalls.findLast(([method]) => method === 'setNoteProcessing'),
    ['setNoteProcessing', true, 250, 90]);
  assert.deepEqual(playbackCalls.filter(call => call[0] === 'setSpeed').at(-1), ['setSpeed', 2.25]);
  assert.deepEqual(playbackCalls.filter(call => call[0] === 'setKeyOffset').at(-1), ['setKeyOffset', 3]);
});

test('switching songs while playing resets currentTimeSeconds and ignores stale time updates from previous song', async () => {
  let timeCallback;
  const { player, songs, playbackCalls } = await createPlayer({
    native: true,
    playback: {
      onTimeUpdate: (cb) => { timeCallback = cb; return () => {}; },
      loadMidiFile: async (path) => {
        // Simulate in-flight time update from the old song arriving before load completes
        if (timeCallback) {
          timeCallback({ timeMs: 45000, seekId: 0 });
        }
        return parsedMidi(songs.find(s => s.filePath === path));
      },
    },
  });
  await player.play(parsedMidi(songs[0]));
  player.currentTimeSeconds = 40;
  // Now switch directly to song 1 while playing
  await player.play(parsedMidi(songs[1]));
  assert.equal(player.activeSong.id, 'b');
  assert.equal(player.currentTimeSeconds, 0, 'New song must start at 0:00 without carrying over old song position');
  const songBSeeks = playbackCalls.filter(([method, ms]) => method === 'seek' && ms > 0);
  assert.equal(songBSeeks.length, 0, 'New song must not seek to old song position');
});

test('window title reflects the active playing song without artist when unknown, includes artist when present, and reverts when paused or stopped', async () => {
  const { player, songs } = await createPlayer({ native: true });
  assert.equal(player.windowTitle, 'Auto MIDI Player');

  player.loadSong(parsedMidi(songs[0]));
  assert.equal(player.windowTitle, 'Auto MIDI Player', 'Title remains app name when song is loaded but not playing');

  await player.play(parsedMidi(songs[0]));
  assert.equal(player.windowTitle, 'File title', 'Title shows song title when playing without artist');

  player.activeSong = { ...player.activeSong, artist: 'Artist One' };
  assert.equal(player.windowTitle, 'File title • Artist One', 'Title includes artist when known');

  player.activeSong = { ...player.activeSong, artist: 'Unknown Artist' };
  assert.equal(player.windowTitle, 'File title', 'Title excludes Unknown Artist');

  await player.pause();
  assert.equal(player.windowTitle, 'Auto MIDI Player', 'Title reverts to app name when paused');

  await player.play();
  assert.equal(player.windowTitle, 'File title', 'Title restores active playing song on resume');

  await player.stop();
  assert.equal(player.windowTitle, 'Auto MIDI Player', 'Title reverts to app name when stopped');
});


test('checking installed SoundFonts preserves the MIDI waveform cache until the stack actually reloads', async () => {
  const { player } = await createPlayer();
  const original = player.soundFontOrder;
  await player.refreshSoundFonts();
  assert.equal(player.soundFontOrder, original, 'opening Settings keeps the current stack');

  await player.applySoundFontConfiguration();
  assert.deepEqual(player.soundFontOrder, original);
  assert.notEqual(player.soundFontOrder, original, 'a reloaded bank can change sound even under the same name');
});

test('SoundFont hierarchy persists, restores and keeps the selected single bank when disabled', async () => {
  const {player, preferenceWrites, playbackCalls} = await createPlayer();
  await player.refreshSoundFonts();
  assert.deepEqual(player.soundFontOrder, ['default', 'legacy']);
  await player.applySoundFontConfiguration(['legacy', 'default'], true, 'legacy');
  await player.applySoundFontConfiguration(undefined, false);
  assert.deepEqual(playbackCalls.filter(c => c[0] === 'configureSoundFontStack').at(-1)[1], ['legacy']);
  const saved = preferenceWrites.at(-1).playback;
  assert.equal(saved.soundFontGapFilling, false);
  const restored = await createPlayer();
  await restored.player.restoreSession({playback: saved});
  assert.deepEqual(restored.player.soundFontOrder, ['legacy', 'default']);
  assert.equal(restored.player.soundFontId, 'legacy');
  assert.equal(restored.player.soundFontGapFilling, false);
});

test('failed SoundFont configuration preserves the previous settings and can be retried', async () => {
  let fail = true;
  const {player} = await createPlayer({playback: {configureSoundFontStack: async () => { if(fail) throw new Error('Bad bank'); return true; }}});
  await assert.rejects(player.applySoundFontConfiguration(['legacy','default'], false, 'legacy'));
  assert.deepEqual(player.soundFontOrder, ['default','legacy']);
  assert.equal(player.soundFontGapFilling, true);
  fail = false;
  await player.applySoundFontConfiguration(['legacy','default'], false, 'legacy');
  assert.equal(player.soundFontId, 'legacy');
});

test('missing stock SoundFonts show one error with filenames and leave only available settings cards', async () => {
  const { player, playbackCalls, notifications } = await createPlayer({ playback: {
    listPresetSoundFonts: async () => ['legacy'],
    listSoundFonts: async () => ['Custom.sf2'],
  } });
  await player.restoreSession({ playback: {
    soundFontOrder: ['legacy', 'default', 'Custom.sf2'],
    soundFontId: 'default', soundFontGapFilling: true,
  } });
  assert.deepEqual(player.soundFontOrder, ['legacy', 'Custom.sf2']);
  assert.equal(player.soundFontId, 'legacy');
  assert.deepEqual(playbackCalls.filter(c => c[0] === 'configureSoundFontStack').at(-1)[1], ['legacy', 'Custom.sf2']);
  await player.refreshSoundFonts();
  assert.deepEqual(notifications, [['error', 'settings.stockSoundFontsMissing', 'GeneralUser GS.sf2']]);
  await player.resetSoundFont();
  assert.deepEqual(player.soundFontOrder, ['legacy', 'Custom.sf2']);
  assert.equal(player.soundFontId, 'legacy');
});

test('a missing single SoundFont falls back to the first available font in the saved order', async () => {
  const { player, playbackCalls } = await createPlayer({ playback: {
    listPresetSoundFonts: async () => ['legacy'],
  } });
  await player.restoreSession({ playback: {
    soundFontOrder: ['default', 'legacy'], soundFontId: 'default', soundFontGapFilling: false,
  } });
  assert.equal(player.soundFontGapFilling, false);
  assert.equal(player.soundFontId, 'legacy');
  assert.deepEqual(playbackCalls.filter(c => c[0] === 'configureSoundFontStack').at(-1)[1], ['legacy']);
});

test('startup and reset tolerate no SoundFonts, then recover when a custom font is added', async () => {
  let custom = [];
  const { player, playbackCalls, notifications } = await createPlayer({ playback: {
    listPresetSoundFonts: async () => [],
    listSoundFonts: async () => custom,
    addSoundFont: async () => { custom = ['Custom.sf2']; return 'Custom.sf2'; },
  } });
  await player.restoreSession({ playback: {} });
  await player.resetSoundFont();
  await player.applySoundFontConfiguration(undefined, false);
  assert.deepEqual(player.soundFontOrder, []);
  assert.equal(player.soundFontId, '');
  assert.ok(playbackCalls.filter(c => c[0] === 'configureSoundFontStack').every(c => c[1].length === 0));
  assert.deepEqual(notifications, [['error', 'settings.stockSoundFontsMissing', 'GeneralUser GS.sf2\nRoland GM.sf2']]);
  await player.addSoundFont('Custom.sf2');
  assert.deepEqual(player.soundFontOrder, ['Custom.sf2']);
  assert.equal(player.soundFontId, 'Custom.sf2');
  assert.deepEqual(playbackCalls.filter(c => c[0] === 'configureSoundFontStack').at(-1)[1], ['Custom.sf2']);
});

test('SoundFonts disappearing or returning are reflected when configuring playback', async () => {
  let presets = ['default', 'legacy'];
  const { player, playbackCalls, notifications } = await createPlayer({ playback: {
    listPresetSoundFonts: async () => presets,
  } });
  await player.refreshSoundFonts();
  presets = ['default'];
  await player.applySoundFontConfiguration();
  assert.deepEqual(player.soundFontOrder, ['default']);
  assert.deepEqual(playbackCalls.filter(c => c[0] === 'configureSoundFontStack').at(-1)[1], ['default']);
  presets = ['default', 'legacy'];
  await player.refreshSoundFonts();
  assert.deepEqual(player.soundFontOrder, presets);
  presets = ['default'];
  await player.refreshSoundFonts();
  assert.equal(notifications.length, 2, 'A recurrence is reported after the fonts were restored');
});

test('startup reports SoundFont load failures without rejecting session restoration', async () => {
  const { player, notifications } = await createPlayer({ playback: {
    configureSoundFontStack: async () => { throw new Error('File disappeared during loading'); },
  } });
  await player.restoreSession({ playback: {} });
  assert.deepEqual(notifications, [['error', 'settings.soundFontLoadFailed', 'Error: File disappeared during loading']]);
  assert.equal(player.soundFontBusy, false);
});

test('live SoundFont events remove stock and custom fonts, fall back, and clear the last font', async () => {
  let changed;
  let presets = ['default', 'legacy'];
  let custom = ['Custom.sf2'];
  let unsubscribed = 0;
  const { player, playbackCalls, notifications } = await createPlayer({ playback: {
    listPresetSoundFonts: async () => presets,
    listSoundFonts: async () => custom,
    onSoundFontsChanged: callback => { changed = callback; return () => { unsubscribed++; }; },
  }, preferences: { playback: { soundFontGapFilling: false, soundFontId: 'default' } } });
  await player.initialize();
  presets = ['legacy'];
  changed();
  await player.flushPersistence();
  assert.deepEqual(player.soundFontOrder, ['legacy', 'Custom.sf2']);
  assert.equal(player.soundFontId, 'legacy');
  assert.deepEqual(playbackCalls.filter(c => c[0] === 'configureSoundFontStack').at(-1)[1], ['legacy']);
  assert.deepEqual(notifications.at(-1), ['error', 'settings.stockSoundFontsMissing', 'GeneralUser GS.sf2']);
  presets = [];
  changed();
  await player.flushPersistence();
  assert.equal(player.soundFontId, 'Custom.sf2');
  custom = [];
  changed();
  await player.flushPersistence();
  assert.deepEqual(player.soundFontOrder, []);
  assert.equal(player.soundFontId, '');
  assert.deepEqual(playbackCalls.filter(c => c[0] === 'configureSoundFontStack').at(-1)[1], []);
  // A recreated directory or restored file becomes selectable without reopening Settings.
  presets = ['default'];
  changed();
  await player.flushPersistence();
  assert.deepEqual(player.soundFontOrder, ['default']);
  assert.equal(player.soundFontId, 'default');
  player.stopSoundFontMonitoring();
  assert.equal(unsubscribed, 1);
});

test('live deletion during a SoundFont switch preserves the latest queued choices', async () => {
  let changed;
  let finishSwitch;
  let switching = false;
  let presets = ['default', 'legacy'];
  const { player, playbackCalls } = await createPlayer({ playback: {
    listPresetSoundFonts: async () => presets,
    onSoundFontsChanged: callback => { changed = callback; return () => {}; },
    configureSoundFontStack: async () => {
      if (switching) { switching = false; await new Promise(resolve => { finishSwitch = resolve; }); }
      return true;
    },
  } });
  await player.initialize();
  switching = true;
  const selection = player.applySoundFontConfiguration(['legacy', 'default'], false, 'legacy');
  while (!finishSwitch) await new Promise(resolve => setImmediate(resolve));
  presets = ['legacy', 'default'];
  changed();
  finishSwitch();
  await selection;
  await player.flushPersistence();
  assert.deepEqual(player.soundFontOrder, ['legacy', 'default']);
  assert.equal(player.soundFontId, 'legacy');
  assert.equal(player.soundFontGapFilling, false);
  assert.deepEqual(playbackCalls.filter(c => c[0] === 'configureSoundFontStack').at(-1)[1], ['legacy']);
});

test('custom SoundFont paths display only their file name and survive session restoration', async () => {
  const path = 'C:\\Music\\SoundFonts\\My Bank.sf2';
  const {player, playbackCalls} = await createPlayer({playback: {listSoundFonts: async () => [path]}});
  await player.restoreSession({playback: {soundFontOrder: [path, 'default', 'legacy'], soundFontId: path, soundFontGapFilling: false}});
  assert.equal(player.soundFontLabel(path), 'My Bank');
  assert.equal(player.soundFontLabel('/home/music/Other.sf2'), 'Other');
  assert.equal(player.customSoundFontName, 'My Bank');
  assert.deepEqual(playbackCalls.filter(call => call[0] === 'configureSoundFontStack').at(-1)[1], [path]);
});

test('playing a single song queues only that song while Play All queues the full playlist and tracks autoplay source', async () => {
  const { player, songs, writes } = await createPlayer();

  // Clicking a song in a playlist queues only that song, while remembering the source playlist for Autoplay
  player.setAutoplaySource('favorites');
  await player.play(songs[2]);
  assert.deepEqual(ids(player.queue), ['c']);
  assert.deepEqual(writes.at(-1), ['c']);
  assert.equal(player.activeSong.id, 'c');
  assert.equal(player.queuePlaylistId, null);
  assert.equal(player.autoplaySourcePlaylistId, 'favorites');
  assert.equal(player.status, 'Playing');

  // Play All queues the entire playlist and toggles play/pause on repeat clicks
  await player.playPlaylist(songs, 'favorites');
  assert.deepEqual(ids(player.queue), ['a', 'b', 'c', 'd', 'e']);
  assert.deepEqual(writes.at(-1), ['a', 'b', 'c', 'd', 'e']);
  assert.equal(player.activeSong.id, 'a');
  assert.equal(player.queuePlaylistId, 'favorites');
  assert.equal(player.status, 'Playing');

  await player.playPlaylist(songs, 'favorites');
  assert.equal(player.status, 'Paused');
  assert.deepEqual(ids(player.queue), ['a', 'b', 'c', 'd', 'e']);
});

test('autoplay off leaves autoplayQueue empty and stops after queued songs finish', async () => {
  const { player, songs } = await createPlayer();
  assert.equal(player.isAutoplay, false);
  await player.play(songs[0]);
  assert.equal(player.autoplayQueue.length, 0);
  await player.handleSongFinished();
  assert.equal(player.status, 'Stopped');
  assert.equal(player.autoplayQueue.length, 0);
});

test('autoplay with shuffle off and doNotRepeatPlayedSongs on advances cyclically without repeating and stops when exhausted', async () => {
  const { player, songs, notifications } = await createPlayer();
  player.setAutoplaySource('songs');
  player.toggleAutoplay();
  assert.equal(notifications.length, 0);
  await player.play(songs[2]); // Play 'c' -> stages 'd'

  assert.deepEqual(ids(player.queue), ['c']);
  assert.deepEqual(player.autoplayQueue.map(i => i.song.id), ['d']);
  assert.equal(player.autoplayQueue[0].played, false);
  assert.equal(player.activeTrackSource, 'queue');

  const visited = [player.activeSong.id];
  for (let step = 0; step < 4; step++) {
    await player.handleSongFinished();
    visited.push(player.activeSong.id);
    assert.equal(player.status, 'Playing');
    assert.equal(player.activeTrackSource, 'autoplay');
  }
  assert.deepEqual(visited, ['c', 'd', 'e', 'a', 'b']);
  assert.deepEqual(ids(player.queue), ['c']);
  assert.equal(player.autoplayQueue.every(i => i.played), true);

  // All 5 songs played; with doNotRepeatPlayedSongs=true and loopMode=off, playback stops
  await player.handleSongFinished();
  assert.equal(player.status, 'Stopped');

  // With loopMode='all', finishing wraps back around when no new autoplay song exists
  player.loopMode = 'all';
  await player.handleSongFinished();
  assert.equal(player.status, 'Playing');
  assert.equal(player.activeSong.id, 'c');
});

test('autoplay with shuffle on and doNotRepeatPlayedSongs on visits every unplayed song once', async () => {
  const { player, songs } = await createPlayer();
  player.isShuffled = true;
  player.toggleAutoplay();
  await player.play(songs[0]);

  const visited = [player.activeSong.id];
  for (let step = 0; step < 4; step++) {
    await player.handleSongFinished();
    visited.push(player.activeSong.id);
  }
  assert.equal(visited.length, 5);
  assert.equal(new Set(visited).size, 5);
  await player.handleSongFinished();
  assert.equal(player.status, 'Stopped');
});

test('autoplay with doNotRepeatPlayedSongs off repeats songs without immediate back-to-back repeats using unique uids', async () => {
  const { player, songs, settingsStore } = await createPlayer();
  settingsStore.settings.doNotRepeatPlayedSongs = false;
  player.toggleAutoplay();
  await player.play(songs[0]);

  const visited = [player.activeSong.id];
  for (let step = 0; step < 7; step++) {
    await player.handleSongFinished();
    visited.push(player.activeSong.id);
    assert.equal(player.status, 'Playing');
  }
  assert.deepEqual(visited, ['a', 'b', 'c', 'd', 'e', 'a', 'b', 'c']);
  const uids = player.autoplayQueue.map(i => i.uid);
  assert.equal(new Set(uids).size, uids.length);
});

test('toggling doNotRepeatPlayedSongs and Autoplay updates unplayed lookahead without disrupting active autoplay playback', async () => {
  const { player, songs, settingsStore, notifications } = await createPlayer({ preferences: { playback: { isListenMode: true } } });
  await player.initialize();
  player.toggleAutoplay();
  await player.play(songs[0]);
  for (let i = 0; i < 4; i++) {
    await player.handleSongFinished();
  }
  // All 5 songs played; no unplayed lookahead staged while doNotRepeatPlayedSongs=true
  assert.equal(player.autoplayQueue.some(i => !i.played), false);

  // Enabling repeats refreshes lookahead immediately
  settingsStore.settings.doNotRepeatPlayedSongs = false;
  settingsStore.onDoNotRepeatPlayedSongsChanged?.(false);
  assert.equal(player.autoplayQueue.some(i => !i.played), true);

  // Disabling Autoplay removes unplayed lookahead while keeping played/active autoplay rows
  const notificationsBefore = notifications.length;
  player.toggleAutoplay();
  assert.equal(player.isAutoplay, false);
  assert.equal(player.autoplayQueue.some(i => !i.played), false);
  assert.equal(player.autoplayQueue.length, 4);
  player.toggleAutoplay();
  assert.equal(player.isAutoplay, true);
  assert.equal(notifications.length, notificationsBefore);
});

test('manual queue additions while in autoplay play before resuming autoplay', async () => {
  const { player, songs } = await createPlayer();
  player.toggleAutoplay();
  await player.play(songs[0]); // queue: ['a'], autoplay lookahead: ['b']
  await player.handleSongFinished(); // now playing autoplay 'b', staged 'c'
  assert.equal(player.activeSong.id, 'b');
  assert.equal(player.activeTrackSource, 'autoplay');

  // Queue 'e' via playNext while playing autoplay 'b'
  await player.playNext(songs[4]);
  assert.deepEqual(ids(player.queue), ['a', 'e']);
  await player.handleSongFinished();
  assert.equal(player.activeSong.id, 'e');
  assert.equal(player.activeTrackSource, 'queue');

  // After manual queued track finishes, playback resumes into staged autoplay 'c'
  await player.handleSongFinished();
  assert.equal(player.activeSong.id, 'c');
  assert.equal(player.activeTrackSource, 'autoplay');
});

test('removing an upcoming autoplay row stages a replacement and clearQueue resets both queue and autoplay', async () => {
  const { player, songs, playbackCalls } = await createPlayer();
  player.toggleAutoplay();
  await player.play(songs[0]);
  assert.deepEqual(player.autoplayQueue.map(i => i.song.id), ['b']);

  const dismissedUid = player.autoplayQueue[0].uid;
  player.removeAutoplayItems([dismissedUid]);
  assert.deepEqual(player.autoplayQueue.map(i => i.song.id), ['c']);

  await player.clearQueue();
  assert.deepEqual(ids(player.queue), []);
  assert.deepEqual(player.autoplayQueue, []);
  assert.deepEqual(player.playedSongIds, []);
  assert.equal(player.activeTrackSource, null);
  assert.equal(player.status, 'Stopped');
  assert.equal(player.activeSong, null);
  assert.equal(player.currentTimeSeconds, 0);
  assert.equal(player.durationSeconds, 0);
  assert.ok(playbackCalls.some(([method]) => method === 'stop'));
});

test('autoplay state and source playlist survive session persistence and restoration', async () => {
  const first = await createPlayer();
  first.player.toggleAutoplay();
  first.player.setAutoplaySource('favorites');
  await first.player.play(first.songs[1]);
  await first.player.flushPersistence();

  const saved = first.preferenceWrites.at(-1);
  assert.equal(saved.playback.isAutoplay, true);
  assert.equal(saved.playback.autoplaySourcePlaylistId, 'favorites');

  const second = await createPlayer({ preferences: saved });
  await second.player.setQueueList([second.songs[1]]);
  await second.player.initialize();
  assert.equal(second.player.isAutoplay, true);
  assert.equal(second.player.autoplaySourcePlaylistId, 'favorites');
  assert.equal(second.player.autoplayQueue.length, 1);
  assert.equal(second.player.autoplayQueue[0].song.id, 'c');
});

test('playPlaylist with Autoplay ON stages unplayed library songs so playback continues past playlist end', async () => {
  const { player, libraryStore } = await createPlayer();
  player.toggleAutoplay();
  await player.playPlaylist(libraryStore.songsByPlaylist.favorites, 'favorites'); // queues ['b', 'c']

  assert.equal(player.activeSong.id, 'b');
  assert.deepEqual(ids(player.queue), ['b', 'c']);
  // 'favorites' is fully queued, so Autoplay stages 'd' from All Songs immediately
  assert.deepEqual(player.autoplayQueue.map(i => i.song.id), ['d']);
  assert.equal(player.autoplaySourcePlaylistTitle, null);

  await player.handleSongFinished(); // finishes 'b' -> plays 'c'
  assert.equal(player.activeSong.id, 'c');
  assert.equal(player.activeTrackSource, 'queue');

  const autoplayVisited = [];
  for (let i = 0; i < 3; i++) {
    await player.handleSongFinished();
    autoplayVisited.push(player.activeSong.id);
    assert.equal(player.activeTrackSource, 'autoplay');
  }
  assert.deepEqual(autoplayVisited, ['d', 'e', 'a']);
  assert.equal(player.autoplayQueue.every(i => i.played), true);
  assert.equal(player.autoplayQueue.some(i => i.song.id === 'b' || i.song.id === 'c'), false);

  await player.handleSongFinished();
  assert.equal(player.status, 'Stopped');
});

test('single-song playlist play finishes playlist unplayed songs first then falls back continuously to library', async () => {
  const { player, songs } = await createPlayer();
  player.setAutoplaySource('favorites');
  player.toggleAutoplay();
  await player.play(songs[1]); // play 'b' from 'favorites' (['b', 'c'])

  assert.deepEqual(player.autoplayQueue.map(i => i.song.id), ['c']);
  assert.equal(player.autoplaySourcePlaylistTitle, 'Favorites');

  await player.handleSongFinished(); // finishes 'b' -> plays 'c' from Favorites, stages 'd' from All Songs
  assert.equal(player.activeSong.id, 'c');
  assert.equal(player.activeTrackSource, 'autoplay');
  assert.deepEqual(player.autoplayQueue.map(i => i.song.id), ['c', 'd']);
  assert.equal(player.autoplaySourcePlaylistTitle, null);

  await player.handleSongFinished(); // plays 'd', stages 'e'
  assert.equal(player.activeSong.id, 'd');
  await player.handleSongFinished(); // plays 'e', stages 'a'
  assert.equal(player.activeSong.id, 'e');
  await player.handleSongFinished(); // plays 'a', no unplayed left
  assert.equal(player.activeSong.id, 'a');
  await player.handleSongFinished();
  assert.equal(player.status, 'Stopped');
});

test('single-song playlist with doNotRepeatPlayedSongs off falls back to another library song instead of back-to-back repeat', async () => {
  const { player, songs, libraryStore, settingsStore } = await createPlayer();
  libraryStore.songsByPlaylist.favorites = [songs[1]]; // 1-song playlist ['b']
  settingsStore.settings.doNotRepeatPlayedSongs = false;
  player.setAutoplaySource('favorites');
  player.toggleAutoplay();

  await player.play(songs[1]); // play 'b'
  assert.equal(player.autoplayQueue.length, 1);
  assert.notEqual(player.autoplayQueue[0].song.id, 'b');
  assert.equal(player.autoplayQueue[0].song.id, 'c');
  assert.equal(player.autoplaySourcePlaylistTitle, null);
});

test('clearQueue stops playback, clears active song and visual state, flushes song settings, keeps autoplay idle, and allows clean replay', async () => {
  const { player, songs, playbackCalls, songSettingsWrites } = await createPlayer({ native: true });
  player.toggleAutoplay();
  player.loopMode = 'single';
  await player.play(parsedMidi(songs[0]));
  player.currentTimeSeconds = 18;
  player.activeNotes = [{ pitch: 60, trackId: 2 }];
  player.selectedMarkerId = 'marker-1';
  player.trackVolumes[2] = 0.5;
  player.arrangement = { slot: 1 };
  await player.setPlaybackSpeed(1.5);

  await player.clearQueue();

  assert.equal(playbackCalls.at(-1)[0], 'stop');
  assert.equal(player.status, 'Stopped');
  assert.equal(player.activeSong, null);
  assert.equal(player.currentTimeSeconds, 0);
  assert.equal(player.durationSeconds, 0);
  assert.deepEqual(player.activeNotes, []);
  assert.equal(player.selectedMarkerId, null);
  assert.deepEqual(player.trackVolumes, {});
  assert.equal(player.arrangement, null);
  assert.equal(player._currentLoadedPath, null);
  assert.equal(player.hasPlayableSong, false);
  assert.equal(player.canGoNext, false);
  assert.equal(player.windowTitle, 'Auto MIDI Player');
  assert.equal(songSettingsWrites.length, 1);
  assert.equal(songSettingsWrites[0][0], 'a');
  assert.equal(songSettingsWrites[0][1].speed, 1.5);

  // Subsequent idle calls must not start playback or repopulate autoplay when queue is cleared
  await player.togglePlay();
  await player.handleMediaControl({ action: 'play' });
  await player.handleMediaControl({ action: 'next' });
  await player.handleMediaControl({ action: 'previous' });
  await player.handleSongFinished();
  player.refreshAutoplayLookahead();
  player.toggleShuffle();
  assert.equal(player.status, 'Stopped');
  assert.equal(player.activeSong, null);
  assert.deepEqual(player.autoplayQueue, []);

  // Clearing while actively playing an autoplay track also stops and clears activeSong
  player.loopMode = 'off';
  await player.play(parsedMidi(songs[0]));
  await player.nextTrack(true);
  assert.equal(player.activeTrackSource, 'autoplay');
  assert.equal(player.status, 'Playing');
  await player.clearQueue();
  assert.equal(player.status, 'Stopped');
  assert.equal(player.activeSong, null);
  assert.deepEqual(player.autoplayQueue, []);

  // Replaying the previously cleared song in native mode reloads and starts cleanly
  playbackCalls.length = 0;
  const replayed = await player.play(parsedMidi(songs[0]));
  assert.equal(replayed, true);
  assert.equal(player.status, 'Playing');
  assert.equal(player.activeSong.id, 'a');
  assert.ok(playbackCalls.some(([method, path]) => method === 'loadMidiFile' && path === 'a.mid'));
  assert.ok(playbackCalls.some(([method, id]) => method === 'play' && id === 'a'));

  // Clearing again, then loading into Studio, scrubbing, and playing reloads at the scrubbed position
  await player.clearQueue();
  playbackCalls.length = 0;
  player.loadSong(parsedMidi(songs[0]));
  await player.seek(15);
  assert.equal(playbackCalls.some(([method]) => method === 'seek'), false);
  const studioPlayed = await player.play();
  assert.equal(studioPlayed, true);
  assert.equal(player.status, 'Playing');
  assert.equal(player.currentTimeSeconds, 15);
  assert.ok(playbackCalls.some(([method, path]) => method === 'loadMidiFile' && path === 'a.mid'));
  assert.ok(playbackCalls.some(([method, ms]) => method === 'seek' && ms === 15000));
});

test('clearQueue cancels in-flight play requests during loadMidiFile and addToQueue', async () => {
  // 1. Cancelled during native loadMidiFile
  let finishLoad;
  const nativeHarness = await createPlayer({
    native: true,
    playback: { loadMidiFile: () => new Promise(resolve => { finishLoad = resolve; }) },
  });
  const pendingNativePlay = nativeHarness.player.play(parsedMidi(nativeHarness.songs[0]));
  while (!finishLoad) await new Promise(resolve => setImmediate(resolve));
  await nativeHarness.player.clearQueue();
  finishLoad(true);
  assert.equal(await pendingNativePlay, false);
  assert.equal(nativeHarness.player.activeSong, null);
  assert.equal(nativeHarness.player._currentLoadedPath, null);
  assert.equal(nativeHarness.player.status, 'Stopped');
  assert.equal(nativeHarness.playbackCalls.some(([method]) => method === 'play'), false);

  // 2. Cancelled during addToQueue persistence
  const writeResolvers = [];
  const queueHarness = await createPlayer({
    writeQueue: () => new Promise(resolve => writeResolvers.push(resolve)),
  });
  const pendingQueuePlay = queueHarness.player.play(queueHarness.songs[0]);
  while (writeResolvers.length === 0) await new Promise(resolve => setImmediate(resolve));
  let cleared = false;
  const clearing = queueHarness.player.clearQueue().then(() => { cleared = true; });
  while (!cleared) {
    if (writeResolvers.length > 0) writeResolvers.shift()();
    await new Promise(resolve => setImmediate(resolve));
  }
  await clearing;
  assert.equal(await pendingQueuePlay, false);
  assert.deepEqual(ids(queueHarness.player.queue), []);
  assert.equal(queueHarness.player.activeSong, null);
  assert.equal(queueHarness.player.activeTrackSource, null);
  assert.equal(queueHarness.player.status, 'Stopped');
  assert.equal(queueHarness.playbackCalls.some(([method]) => method === 'play'), false);
});

test('interrupted native play after _currentLoadedPath is set still syncs markers, key offset, transpose, and speed on retry', async () => {
  let finishLoad;
  let holdNextLoad = false;
  const { player, songs, playbackCalls } = await createPlayer({
    native: true,
    playback: {
      loadMidiFile: (path) => {
        if (!holdNextLoad) return Promise.resolve(parsedMidi(songs.find(s => s.filePath === path)));
        holdNextLoad = false;
        return new Promise(resolve => {
          finishLoad = () => resolve(parsedMidi(songs.find(s => s.filePath === path)));
        });
      },
    },
  });
  await player.play(parsedMidi(songs[0]));

  const marker = { id: 'm1', timeMs: 500, keyOffset: 4, noteDisplay: 'E' };
  const songB = { ...parsedMidi(songs[1]), keyOffset: 3, baseKey: 2, baseKeyOffset: 2,
    transposeMode: 'Down', speed: 1.25, keyMarkers: [marker] };

  holdNextLoad = true;
  const firstAttempt = player.play(songB);
  while (!finishLoad) await new Promise(resolve => setImmediate(resolve));
  // Simulate playback:song_loaded arriving and setting _currentLoadedPath before loadMidiFile resolves,
  // followed by an interruption (pause) before settings sync runs.
  player._currentLoadedPath = songB.filePath;
  player._engineSettingsSynced = false;
  await player.pause();
  finishLoad();
  assert.equal(await firstAttempt, false);

  playbackCalls.length = 0;
  const retried = await player.play(songB);
  assert.equal(retried, true);
  assert.deepEqual(playbackCalls.findLast(([m]) => m === 'setKeyMarkers'), ['setKeyMarkers', [marker]]);
  assert.deepEqual(playbackCalls.findLast(([m]) => m === 'setKeyOffset'), ['setKeyOffset', 3]);
  assert.deepEqual(playbackCalls.findLast(([m]) => m === 'setTransposeMode'), ['setTransposeMode', 'Down']);
  assert.deepEqual(playbackCalls.findLast(([m]) => m === 'setSpeed'), ['setSpeed', 1.25]);
  assert.deepEqual(playbackCalls.findLast(([m]) => m === 'play'), ['play', 'b']);
});

test('refreshSongSettingsContext starting during focusActiveGame waits and loads the target song settings', async () => {
  let releaseFocus;
  const songA = { id: 'a', title: 'a', artist: '', album: '', filePath: 'a.mid', durationMs: 60000,
    bpm: 120, nativeBpm: 120, bpmOverride: null, baseKey: 5, baseKeyOffset: 5, keyOffset: 2,
    transposeMode: 'Smart', speed: 1, holdNotes: false, mergeNotes: false, mergeToleranceMs: 100,
    tracks: [], notes: [], keyMarkers: [], dateAdded: '2026-01-01T00:00:00Z' };
  const songB = { ...songA, id: 'b', title: 'b', filePath: 'b.mid', baseKey: 0, baseKeyOffset: 0, keyOffset: -4 };

  const { player, gameStore, libraryStore, playbackCalls } = await createPlayer({
    native: true,
    readSong: id => id === 'a' ? { ...songA } : { ...songB },
  });
  libraryStore.songs.splice(0, 2, songA, songB);
  gameStore.activeGame = { id: 'game-a', displayName: 'Game A', isRunning: true, requiresManualFocus: false };
  gameStore.focusActiveGame = () => new Promise(resolve => { releaseFocus = resolve; });

  await player.play(songA);
  player.isListenMode = false;
  playbackCalls.length = 0;

  const playB = player.play(songB);
  while (!releaseFocus) await new Promise(resolve => setImmediate(resolve));

  // Trigger a context refresh while focusActiveGame() is still pending.
  gameStore.songSettingsContext = { gameId: 'game-b', instrumentId: 'piano' };
  const refreshing = player.refreshSongSettingsContext();
  releaseFocus(true);
  await new Promise(resolve => setImmediate(resolve));
  await Promise.all([refreshing, playB]);

  assert.equal(player.activeSong.id, 'b');
  assert.equal(player.activeSong.keyOffset, -4);
  assert.equal(player.baseKeyOffset, 0);
  assert.deepEqual(playbackCalls.findLast(([m]) => m === 'setKeyOffset'), ['setKeyOffset', -4]);
});

test('switching songs suppresses intermediate Stopped state flicker but reverts to Stopped if native play fails', async () => {
  let stateCallback;
  let shouldFailPlay = false;
  let failOnLoad = false;
  const statusHistory = [];
  const { player, songs } = await createPlayer({
    native: true,
    preferences: { playback: { isListenMode: true } },
    playback: {
      onStateChanged: (cb) => {
        stateCallback = (status) => {
          cb(status);
          statusHistory.push(player.status);
        };
        return () => {};
      },
      loadMidiFile: async (path) => {
        stateCallback?.('Stopped');
        if (failOnLoad) throw new Error('load failed');
        return parsedMidi(songs.find(s => s.filePath === path));
      },
      play: async () => {
        if (shouldFailPlay) throw new Error('play failed');
        stateCallback?.('Playing');
        return true;
      },
    },
  });
  await player.initialize();
  await player.play(parsedMidi(songs[0]));
  assert.equal(player.status, 'Playing');
  statusHistory.length = 0;

  // Normal song switch while playing must not flicker to Stopped.
  await player.play(parsedMidi(songs[1]));
  assert.equal(player.status, 'Playing');
  assert.equal(statusHistory.includes('Stopped'), false, 'status must not flicker to Stopped mid-switch');

  // If api.playback.play() fails after loadMidiFile stopped the engine, status must revert to Stopped.
  shouldFailPlay = true;
  const failed = await player.play(parsedMidi(songs[2]));
  assert.equal(failed, false);
  assert.equal(player.status, 'Stopped');
});

test('pre-load seek to 0 does not poison PlaybackPositionGate and block subsequent time updates on Play', async () => {
  let emitTime;
  const { player, songs, playbackCalls } = await createPlayer({
    native: true,
    preferences: { playback: { isListenMode: true } },
    playback: {
      onTimeUpdate: (cb) => { emitTime = cb; return () => {}; },
      loadMidiFile: async (path) => parsedMidi(songs.find(s => s.filePath === path)),
      play: async () => true,
    },
  });
  await player.initialize();
  player.loadSong(parsedMidi(songs[0]));

  // Seeking before the native engine has loaded this song must not mint a native seekId.
  await player.seek(0);
  await new Promise(resolve => setTimeout(resolve, 30));
  assert.equal(playbackCalls.some(([method]) => method === 'seek'), false);

  assert.equal(await player.play(), true);
  emitTime({ timeMs: 1250, seekId: 0 });
  assert.equal(player.currentTimeSeconds, 1.25);
});

test('LoadSong zero-time event during play transition does not clobber pre-load seek position', async () => {
  let emitTime;
  let latestEngineSeekId = 0;
  const { player, songs, playbackCalls } = await createPlayer({
    native: true,
    preferences: { playback: { isListenMode: true } },
    playback: {
      onTimeUpdate: (cb) => { emitTime = cb; return () => {}; },
      loadMidiFile: async (path) => parsedMidi(songs.find(s => s.filePath === path)),
      setKeyMarkers: async () => {
        // Simulate Command::LoadSong's playback:time { timeMs: 0, seekId: 0 } arriving after
        // _currentLoadedPath is set but before play() finishes syncing position.
        emitTime?.({ timeMs: 0, seekId: 0 });
        return true;
      },
      seek: async (_ms, seekId) => {
        latestEngineSeekId = seekId;
        return true;
      },
      play: async () => true,
    },
  });
  await player.initialize();
  player.loadSong(parsedMidi(songs[0]));
  await player.seek(12);
  assert.equal(player.currentTimeSeconds, 12);

  assert.equal(await player.play(), true);
  await new Promise(resolve => setTimeout(resolve, 30));
  assert.ok(latestEngineSeekId > 0);
  assert.deepEqual(
    playbackCalls.findLast(([method]) => method === 'seek'),
    ['seek', 12000, latestEngineSeekId],
  );

  emitTime({ timeMs: 12500, seekId: latestEngineSeekId });
  assert.equal(player.currentTimeSeconds, 12.5);
});

test('interrupted play after _currentLoadedPath is set still syncs pre-load position on retry', async () => {
  let emitTime;
  let finishLoad;
  let holdNextLoad = true;
  let latestEngineSeekId = 0;
  const { player, songs, playbackCalls } = await createPlayer({
    native: true,
    preferences: { playback: { isListenMode: true } },
    playback: {
      onTimeUpdate: (cb) => { emitTime = cb; return () => {}; },
      loadMidiFile: (path) => {
        if (!holdNextLoad) return Promise.resolve(parsedMidi(songs.find(s => s.filePath === path)));
        holdNextLoad = false;
        return new Promise(resolve => {
          finishLoad = () => resolve(parsedMidi(songs.find(s => s.filePath === path)));
        });
      },
      seek: async (_ms, seekId) => {
        latestEngineSeekId = seekId;
        return true;
      },
      play: async () => true,
    },
  });
  await player.initialize();
  player.loadSong(parsedMidi(songs[0]));
  await player.seek(8);

  const firstAttempt = player.play();
  while (!finishLoad) await new Promise(resolve => setImmediate(resolve));
  // Simulate playback:song_loaded setting _currentLoadedPath before loadMidiFile resolves,
  // followed by an interruption before position sync runs.
  player._currentLoadedPath = songs[0].filePath;
  player._engineSettingsSynced = false;
  player._enginePositionSynced = false;
  await player.pause();
  finishLoad();
  assert.equal(await firstAttempt, false);

  playbackCalls.length = 0;
  assert.equal(await player.play(), true);
  await new Promise(resolve => setTimeout(resolve, 30));
  assert.ok(latestEngineSeekId > 0);
  assert.deepEqual(
    playbackCalls.findLast(([method]) => method === 'seek'),
    ['seek', 8000, latestEngineSeekId],
  );

  emitTime({ timeMs: 8500, seekId: latestEngineSeekId });
  assert.equal(player.currentTimeSeconds, 8.5);
});

test('loop mode all and single take precedence over autoplay, disable toggling autoplay, and re-enable autoplay when exited', async () => {
  const { player, libraryStore } = await createPlayer();
  player.toggleAutoplay();
  assert.equal(player.isAutoplay, true);
  assert.equal(player.isAutoplayActive, true);
  assert.equal(player.isAutoplayDisabledByLoop, false);

  await player.playPlaylist(libraryStore.songsByPlaylist.favorites, 'favorites'); // queues ['b', 'c']
  assert.deepEqual(player.autoplayQueue.map(i => i.song.id), ['d']);

  // Enable Loop All: Autoplay becomes disabled, unplayed lookahead clears, toggleAutoplay is ignored
  player.cycleLoopMode(); // off -> all
  assert.equal(player.loopMode, 'all');
  assert.equal(player.isAutoplayDisabledByLoop, true);
  assert.equal(player.isAutoplayActive, false);
  assert.equal(player.autoplayQueue.length, 0);

  player.toggleAutoplay();
  assert.equal(player.isAutoplay, true);
  assert.equal(player.isAutoplayActive, false);

  // Finishing 'b' -> 'c' -> 'b' loops the playlist instead of playing Autoplay 'd'
  await player.handleSongFinished();
  assert.equal(player.activeSong.id, 'c');
  assert.equal(player.activeTrackSource, 'queue');

  await player.handleSongFinished();
  assert.equal(player.activeSong.id, 'b');
  assert.equal(player.activeTrackSource, 'queue');
  assert.equal(player.autoplayQueue.length, 0);

  // Cycling Loop All -> Loop Single keeps Autoplay disabled, clears unplayed lookahead, and loops the single song
  player.cycleLoopMode(); // all -> single
  assert.equal(player.loopMode, 'single');
  assert.equal(player.isAutoplayDisabledByLoop, true);
  assert.equal(player.isAutoplayActive, false);
  assert.equal(player.autoplayQueue.length, 0);

  player.toggleAutoplay();
  assert.equal(player.isAutoplay, true);
  assert.equal(player.isAutoplayActive, false);

  await player.handleSongFinished();
  assert.equal(player.activeSong.id, 'b');
  assert.equal(player.activeTrackSource, 'queue');
  assert.equal(player.autoplayQueue.length, 0);

  // Cycling out of Loop Single (single -> off) restores Autoplay and stages 'd' again
  player.cycleLoopMode(); // single -> off
  assert.equal(player.loopMode, 'off');
  assert.equal(player.isAutoplayDisabledByLoop, false);
  assert.equal(player.isAutoplayActive, true);
  assert.deepEqual(player.autoplayQueue.map(i => i.song.id), ['d']);

  await player.handleSongFinished(); // finishes 'b' -> plays 'c'
  assert.equal(player.activeSong.id, 'c');
  await player.handleSongFinished(); // finishes 'c' -> advances into Autoplay 'd'
  assert.equal(player.activeSong.id, 'd');
  assert.equal(player.activeTrackSource, 'autoplay');
});

test('restoreSession with loopMode single disables autoplay, avoids staging lookahead, and loops the single song', async () => {
  const { player, songs, playbackCalls } = await createPlayer({
    preferences: {
      playback: {
        activeSongId: 'a',
        isAutoplay: true,
        loopMode: 'single',
        isListenMode: true,
      },
    },
  });
  await player.setQueueList([songs[0]]);
  await player.initialize();

  assert.equal(player.loopMode, 'single');
  assert.equal(player.isAutoplay, true);
  assert.equal(player.isAutoplayDisabledByLoop, true);
  assert.equal(player.isAutoplayActive, false);
  assert.equal(player.autoplayQueue.length, 0);
  assert.equal(player.canGoNext, false);

  await player.play(songs[0]);
  playbackCalls.length = 0;
  await player.handleSongFinished();
  assert.equal(player.activeSong.id, 'a');
  assert.equal(player.autoplayQueue.length, 0);
  assert.deepEqual(playbackCalls.findLast(([m]) => m === 'play'), ['play', 'a']);
});

test('disposeListeners cleans up registered listeners across repeated initialize calls', async () => {
  const statusCallbacks = new Set();
  const gameStatusCallbacks = new Set();
  const { player, gameStore } = await createPlayer({
    playback: {
      onStateChanged: (cb) => {
        statusCallbacks.add(cb);
        return () => statusCallbacks.delete(cb);
      },
    },
  });
  gameStore.onGameStatusChange = (cb) => {
    gameStatusCallbacks.add(cb);
    return () => gameStatusCallbacks.delete(cb);
  };

  await player.initialize();
  assert.equal(statusCallbacks.size, 1);
  assert.equal(gameStatusCallbacks.size, 1);

  await player.initialize();
  assert.equal(statusCallbacks.size, 1);
  assert.equal(gameStatusCallbacks.size, 1);

  player.disposeListeners();
  assert.equal(statusCallbacks.size, 0);
  assert.equal(gameStatusCallbacks.size, 0);
});

test('bottom control panel toggles (shuffle, loop, listen mode) do not emit routine toast notifications', async () => {
  const { player, songs, notifications } = await createPlayer();
  await player.setQueueList(songs.slice(0, 3));

  player.toggleShuffle();
  player.toggleShuffle();
  assert.equal(player.isShuffled, false);

  player.cycleLoopMode(); // off -> all
  player.cycleLoopMode(); // all -> single
  player.cycleLoopMode(); // single -> off
  assert.equal(player.loopMode, 'off');

  await player.toggleListenMode(); // true -> false (not playing)
  await player.toggleListenMode(); // false -> true
  assert.equal(player.isListenMode, true);

  assert.equal(notifications.length, 0);
});

test('game hotkey waits for one conversion decision, restores focus, then carries it through the queue', async () => {
  const events = [];
  const h = await createPlayer({ playback: { play: async () => { events.push('play'); return true; } } });
  const { player, gameStore, settingsStore, uiStore, api, songs } = h;
  await player.setQueueList(songs.slice(0, 2));
  player.isListenMode = false;
  settingsStore.settings.midiTranscription.whenModelCanPause = 'alwaysAsk';
  gameStore.activeGame = { id: 'test', pid: 12, isRunning: true, isFocused: true };
  gameStore.focusActiveGame = async () => {
    events.push('focus');
    gameStore.activeGame.isFocused = true;
    return true;
  };
  api.games = { getGameStatuses: async () => [gameStore.activeGame] };
  api.converter = {
    progress: async () => ({ attempt: 'a', draftId: 'd', canPause: true, stage: 'running' }),
    hold: async (enabled, present) => {
      if (present) gameStore.activeGame.isFocused = false;
      events.push(enabled ? 'hold' : 'release');
    },
    control: async (_id, action) => events.push(action.pause ? 'arm' : 'keep'),
  };
  let resolve;
  uiStore.showActionDialog = request => {
    events.push('ask');
    uiStore.activeDialog = 'action';
    uiStore.dialogData = request;
    return new Promise(r => resolve = r);
  };
  uiStore.closeDialog = () => { uiStore.activeDialog = null; resolve('Cancelled'); };
  const play = player.togglePlay();
  await new Promise(r => setImmediate(r));
  await player.togglePlay();
  assert.deepEqual(events, ['hold', 'ask']);
  uiStore.dialogData.conversionChoice('pauseConversion', false);
  uiStore.closeDialog();
  await play;
  assert.deepEqual(events, ['hold', 'ask', 'arm', 'focus', 'release', 'play']);
  await player.handleSongFinished();
  assert.equal(events.filter(e => e === 'ask').length, 1);
  assert.equal(events.filter(e => e === 'play').length, 2);
  await player.pause();
  const resume = player.handleMediaControl({ action: 'play' });
  await new Promise(r => setImmediate(r));
  assert.equal(events.filter(e => e === 'ask').length, 2);
  await player.stop();
  await resume;
  assert.equal(events.filter(e => e === 'play').length, 2);
  assert.equal(player.status, 'Stopped');
});

test('leaving Listen Mode resolves a playing song and an enabled keyboard in one decision', async () => {
  const events = [];
  const h = await createPlayer({ playback: {
    pause: async () => events.push('pause'),
    setListenMode: async mode => { events.push(['mode', mode]); return true; },
    play: async () => { events.push('play'); return true; },
  } });
  const { player, settingsStore, uiStore, api, gameStore, conversionProtection } = h;
  settingsStore.isWindows = true;
  await player.play(h.songs[0]);
  events.length = 0;
  gameStore.activeGame = { id: 'g', pid: 123, isRunning: true, isFocused: true };
  api.games = { getGameStatuses: async () => [gameStore.activeGame] };
  api.midiInput = { getState: async () => ({ active: true, listenMode: true, selectedPortId: 'p' }) };
  settingsStore.settings.midiTranscription.whenModelCanPause = 'alwaysAsk';
  conversionProtection.active = true;
  api.converter = {
    progress: async () => ({ attempt: 'run', draftId: 'd', stage: 'running', canPause: true }),
    hold: async held => events.push(held ? 'hold' : 'release'),
    control: async (_id, action) => events.push(action),
  };
  const response = Promise.withResolvers();
  uiStore.showActionDialog = request => {
    events.push('ask');
    uiStore.activeDialog = 'action';
    uiStore.dialogData = request;
    return response.promise;
  };
  const switching = player.toggleListenMode();
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(player.isListenMode, true);
  assert.deepEqual(events, ['pause', 'hold', 'ask']);
  uiStore.dialogData.conversionChoice('pauseConversion', false);
  uiStore.activeDialog = null;
  response.resolve('Cancelled');
  await switching;
  assert.equal(player.isListenMode, false);
  assert.deepEqual(events, ['pause', 'hold', 'ask',
    { kind: 'protect', pause: true, routes: { song: true, live: true } },
    'release', ['mode', false], 'play']);
});

test('Windows still focuses the running game on a playing switch without a conversion', async () => {
  const h = await createPlayer();
  h.settingsStore.isWindows = true;
  await h.player.play(h.songs[0]);
  h.gameStore.activeGame = { id: 'g', pid: 123, isRunning: true, isFocused: false };
  let focused = 0;
  h.gameStore.focusActiveGame = async () => { focused++; return true; };
  await h.player.toggleListenMode();
  assert.equal(focused, 1);
  assert.equal(h.player.isListenMode, false);
  assert.equal(h.player.isPlaying, true);
});

test('leaving Listen Mode with no game or device cannot stop a conversion', async () => {
  const h = await createPlayer();
  h.settingsStore.isWindows = true;
  await h.player.play(h.songs[0]);
  h.gameStore.activeGame = { id: 'g', isRunning: false };
  h.settingsStore.settings.midiTranscription.whenModelCanPause = 'stopConversion';
  h.conversionProtection.active = true;
  const commands = [];
  h.api.converter = {
    progress: async () => ({ draftId: 'draft', attempt: 'job', stage: 'running', canPause: true }),
    hold: async () => commands.push('hold'),
    control: async () => commands.push('control'),
  };
  await h.player.toggleListenMode();
  assert.deepEqual(commands, []);
  assert.equal(h.player.isListenMode, false);
  assert.equal(h.player.isPlaying, false);
});
