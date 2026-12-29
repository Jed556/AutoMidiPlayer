import test from 'node:test';
import assert from 'node:assert/strict';
import { setImmediate as settle } from 'node:timers/promises';
import { createProtection } from './conversion-protection-harness.mjs';
import { DEFAULT_APP_SETTINGS } from '../src/shared/defaults/settings.ts';

const supported = ['alwaysAsk', 'keepConverting', 'pauseConversion', 'stopConversion'];
const output = live => ({ live, song: !live, valid: () => true, playing: false });

function fixture(canPause = true) {
  const events = [], edits = [];
  const prefs = structuredClone(DEFAULT_APP_SETTINGS.midiTranscription);
  const settingsStore = {
    settings: { midiTranscription: prefs },
    async setTranscription(key, value) {
      edits.push([key, value]);
      prefs[key] = value;
      return true;
    },
  };
  const gameStore = {
    activeGame: { id: 'test', isRunning: true, isFocused: true, pid: 123 },
    async focusActiveGame() { events.push('focus'); return true; },
  };
  let resolve;
  const uiStore = {
    showActionDialog(dialog) {
      events.push('dialog');
      this.activeDialog = 'action';
      this.dialogData = dialog;
      return new Promise(r => { resolve = r; });
    },
    closeDialog() {
      this.activeDialog = null;
      this.dialogData = undefined;
      resolve('Cancelled');
    },
  };
  let run = { draftId: 'draft', attempt: 'test', canPause, stage: 'running' };
  const api = {
    midiInput: { getState: async () => ({ active: true, selectedPortId: 'keyboard', listenMode: false }) },
    games: { getGameStatuses: async () => [{ ...gameStore.activeGame, isFocused: false }] },
    converter: {
      progress: async () => run,
      hold: async (enabled, show) => events.push(enabled ? show ? 'hold-show' : 'hold' : 'release'),
      control: async (attempt, action) => {
        assert.equal(attempt, 'test');
        events.push(action);
        if (action.kind === 'stop') run = null;
      },
    },
    playback: { pause: async () => events.push('pause') },
  };
  const { conversionProtection: guard, policy } = createProtection({ api, gameStore, uiStore, settingsStore });
  const choose = (action, save = false) => {
    uiStore.dialogData.conversionChoice(action, save);
    uiStore.closeDialog();
  };
  return { events, edits, prefs, gameStore, uiStore, api, settingsStore, guard, policy, choose,
    expire: () => { run = null; } };
}

test('both model types ask by default and recover missing or invalid playback choices', async () => {
  for (const canPause of [true, false]) {
    const h = fixture(canPause);
    assert.equal(h.policy(h.prefs, canPause), 'alwaysAsk');
    assert.equal(h.policy({}, canPause), 'alwaysAsk');
    const key = canPause ? 'whenModelCanPause' : 'whenModelCannotPause';
    assert.equal(h.policy({ ...h.prefs, [key]: 'unknown' }, canPause), 'alwaysAsk');
    const decision = h.guard.beforeOutput(output(false));
    await settle();
    assert.deepEqual(h.events, ['hold-show', 'dialog']);
    h.choose('keepConverting');
    assert.ok(await decision);
  }
});

test('12 independent preference pairs dispatch by pause capability and route', async () => {
  for (const can of supported) for (const cannot of supported.filter(v => v !== 'pauseConversion')) {
    for (const pause of [false, true]) for (const live of [false, true]) {
      const h = fixture(pause);
      const expected = pause ? can : cannot;
      h.prefs.whenModelCanPause = can;
      h.prefs.whenModelCannotPause = cannot;
      assert.equal(h.policy(h.prefs, pause), expected);
      const result = h.guard.beforeOutput(output(live));
      await settle();
      if (expected === 'alwaysAsk') {
        assert.equal(h.uiStore.dialogData.canPause, pause);
        assert.equal(h.uiStore.dialogData.song, !live);
        assert.deepEqual(h.events, ['hold-show', 'dialog']);
        h.choose('keepConverting');
      } else {
        assert.ok(!h.events.includes('dialog'));
        assert.ok(!h.events.includes('focus'));
      }
      assert.ok(await result);
      const expectedCommand = expected === 'stopConversion' ? { kind: 'stop' }
        : { kind: 'protect', pause: expected === 'pauseConversion', routes: { live, song: !live } };
      assert.deepEqual(h.events.filter(e => typeof e === 'object'), [expectedCommand]);
      assert.deepEqual(h.edits, []);
      h.prefs.playbackProtection = false;
      assert.equal(h.policy(h.prefs, pause), 'keepConverting');
    }
  }
});

test('a remembered choice applies once, only to the matching field, and a new session rechecks it', async () => {
  for (const canPause of [true,false]) for (const live of [true,false]) {
    for (const action of supported.slice(1)) {
      if (!canPause && action === 'pauseConversion') continue;
      const h = fixture(canPause);
      h.prefs.whenModelCanPause = 'alwaysAsk';
      const current = h.guard.beforeOutput(output(live));
      await settle();
      assert.equal(await h.guard.beforeOutput(output(live)), false);
      const choose = h.uiStore.dialogData.conversionChoice;
      choose(action, true);
      choose('stopConversion', true);
      h.uiStore.closeDialog();
      assert.ok(await current);
      assert.deepEqual(h.edits, [[canPause ? 'whenModelCanPause' : 'whenModelCannotPause', action]]);
      assert.equal(h.events.at(-1), 'release');
      assert.ok(h.events.includes('focus'));
      if (action !== 'stopConversion') {
        assert.ok(await h.guard.beforeOutput(output(live)));
        assert.equal(h.events.filter(e => typeof e === 'object').length, 1);
        h.guard.endSong(); h.guard.endLive();
        assert.ok(await h.guard.beforeOutput(output(live)));
        assert.equal(h.events.filter(e => e === 'dialog').length, 1);
        assert.equal(h.events.filter(e => typeof e === 'object').length, 2);
      }
    }
  }
});

test('dismissal, target changes, finished runs and Panic invalidate delayed actions and preferences', async () => {
  for (const reason of ['escape', 'panic', 'closedGame', 'finished', 'request', 'unsupported']) {
    const h = fixture(false);
    let valid = true;
    const result = h.guard.beforeOutput({ ...output(false), playing: true, valid: () => valid });
    await settle();
    assert.deepEqual(h.events, ['pause','hold-show','dialog']);
    const choose = h.uiStore.dialogData.conversionChoice;
    if (reason === 'panic') h.guard.interrupt();
    if (reason === 'closedGame') h.gameStore.activeGame.isRunning = false;
    if (reason === 'finished') h.expire();
    if (reason === 'request') valid = false;
    if (reason !== 'escape') choose(reason === 'unsupported' ? 'pauseConversion' : 'stopConversion', true);
    h.uiStore.closeDialog();
    assert.equal(await result, false, reason);
    assert.deepEqual(h.edits, []);
    assert.deepEqual(h.events, ['pause', 'hold-show', 'dialog', 'release']);
  }
});

test('stop waits for confirmation, refusal and late replies after Panic never allow playback', async () => {
  for (const scenario of ['confirmed', 'refused', 'late', 'stillRunning']) {
    const h = fixture();
    h.prefs.whenModelCanPause = 'stopConversion';
    const reply = Promise.withResolvers();
    h.api.converter.control = () => reply.promise;
    let started = false;
    const result = h.guard.beforeOutput(output(false)).then(r => started = r);
    await settle();
    assert.equal(started, false);
    assert.deepEqual(h.events, ['hold']);
    if (scenario === 'late') h.guard.interrupt();
    if (scenario !== 'stillRunning') h.expire();
    if (scenario === 'refused') reply.reject(Error('provider refused'));
    else reply.resolve();
    assert.equal(await result, scenario === 'confirmed');
    assert.equal(h.events.at(-1), 'release');
  }
});

test('conversion preflight protects active output before model launch and avoids immediate stop', async () => {
  for (const canPause of [false, true]) {
    const h = fixture(canPause);
    h.prefs.whenModelCanPause = 'alwaysAsk';
    const result = h.guard.beforeConversion(canPause, false, () => true);
    await settle();
    assert.equal(h.uiStore.dialogData.starting, true);
    h.choose(canPause ? 'pauseConversion' : 'keepConverting', true);
    assert.deepEqual(await result, { song: false, live: canPause });
    assert.equal(h.edits.length, 1);
    h.prefs.whenModelCannotPause = h.prefs.whenModelCanPause = 'stopConversion';
    assert.equal(await h.guard.beforeConversion(canPause, true, () => true), null);
    h.prefs.playbackProtection = false;
    assert.deepEqual(await h.guard.beforeConversion(canPause, true, () => true), { song: false, live: false });
  }
});

test('failed preference persistence honors the current session and leaves the next decision open', async () => {
  const h = fixture();
  h.prefs.whenModelCanPause = 'alwaysAsk';
  h.settingsStore.setTranscription = async () => false;
  const result = h.guard.beforeOutput(output(true));
  await settle();
  h.choose('pauseConversion', true);
  assert.equal(await result, true);
  assert.equal(h.prefs.whenModelCanPause, 'alwaysAsk');
  assert.equal(await h.guard.beforeOutput(output(true)), true);
  h.guard.endLive();
  const second = h.guard.beforeOutput(output(true));
  await settle();
  assert.equal(h.events.filter(e => e === 'dialog').length, 2);
  h.uiStore.closeDialog();
  assert.equal(await second, false);
});

test('an approved start covers both existing routes and only the same attempt', async () => {
  for (const action of ['keepConverting', 'pauseConversion']) {
    const h = fixture();
    h.prefs.whenModelCanPause = 'alwaysAsk';
    const approval = h.guard.beforeConversion(true, true, () => true);
    await settle();
    h.choose(action);
    assert.deepEqual(await approval, { song: action === 'pauseConversion', live: action === 'pauseConversion' });
    assert.equal(await h.guard.beforeOutput(output(false)), true);
    assert.equal(await h.guard.beforeOutput(output(true)), true);
    assert.deepEqual(h.events, ['dialog']);
    assert.deepEqual(h.edits, []);
    h.guard.endSong();
    const resume = h.guard.beforeOutput(output(false));
    await settle();
    assert.equal(h.events.filter(e => e === 'dialog').length, 2);
    h.uiStore.closeDialog();
    assert.equal(await resume, false);
    assert.equal(await h.guard.beforeOutput(output(true)), true);
    h.api.converter.progress = async () => ({ attempt: 'another', draftId: 'draft', canPause: true, stage: 'running' });
    const next = h.guard.beforeOutput(output(true));
    await settle();
    assert.equal(h.events.filter(e => e === 'dialog').length, 3);
    h.uiStore.closeDialog();
    assert.equal(await next, false);
  }
});

test('changing the live device while switching a song and keyboard out of Listen Mode cancels both', async () => {
  const h = fixture();
  h.prefs.whenModelCanPause = 'alwaysAsk';
  const request = h.guard.beforeMode(true, () => true);
  await settle();
  assert.deepEqual(h.events, ['pause', 'hold-show', 'dialog']);
  h.api.midiInput.getState = async () => ({ active: true, selectedPortId: 'other', listenMode: true });
  h.choose('stopConversion', true);
  assert.equal(await request, false);
  assert.deepEqual(h.events, ['pause', 'hold-show', 'dialog', 'release']);
  assert.deepEqual(h.edits, []);
});

test('a replacement dialog releases the pending request without closing the replacement', async () => {
  const h = fixture(false);
  const request = h.guard.beforeOutput(output(true));
  await settle();
  const old = h.uiStore.dialogData;
  h.uiStore.dialogData = { title: 'Other' };
  old.conversionChoice('stopConversion', true);
  assert.equal(await request, false);
  assert.equal(h.guard.pending, false);
  assert.deepEqual(h.edits, []);
  assert.equal(h.uiStore.dialogData.title, 'Other');
  assert.equal(h.events.at(-1), 'release');
});

test('a device connected during the non-pausing advance warning invalidates the launch', async () => {
  const h = fixture(false);
  h.api.midiInput.getState = async () => ({ active: false, listenMode: false });
  h.uiStore.showActionDialog = async request => {
    assert.equal(request.title, 'converter.noPauseStart');
    h.api.midiInput.getState = async () => ({ active: true, selectedPortId: 'new', listenMode: false });
    return 'Confirmed';
  };
  assert.equal(await h.guard.beforeConversion(false, false, () => true), null);
  assert.deepEqual(h.edits, []);
});

test('the original job must still own the decision after the game regains focus', async () => {
  const h = fixture();
  h.prefs.whenModelCanPause = 'alwaysAsk';
  h.gameStore.focusActiveGame = async () => {
    h.expire();
    return true;
  };
  const outputRequest = h.guard.beforeOutput(output(false));
  await settle();
  h.choose('keepConverting', true);
  assert.equal(await outputRequest, false);
  assert.deepEqual(h.edits, []);
  assert.equal(h.events.at(-1), 'release');
});

test('Panic during the final native handoff blocks the delayed play request', async () => {
  const h = fixture();
  h.prefs.whenModelCanPause = 'alwaysAsk';
  const release = Promise.withResolvers();
  h.api.converter.hold = async held => { if (!held) await release.promise; };
  const outputRequest = h.guard.beforeOutput(output(false));
  await settle();
  h.choose('pauseConversion');
  await settle();
  assert.ok(h.guard.pending);
  h.guard.interrupt();
  release.resolve();
  assert.equal(await outputRequest, false);
  assert.equal(h.guard.pending, false);
  assert.deepEqual(h.edits, []);
});


test('a provider without cancellation keeps game output held until an available action is confirmed', async () => {
  for (const pause of [false, true]) {
    const h = fixture(pause);
    const run = await h.api.converter.progress();
    run.canCancel = false;
    h.prefs.whenModelCanPause = h.prefs.whenModelCannotPause = 'stopConversion';
    const invalid = h.guard.beforeOutput(output(false));
    await settle();
    assert.equal(h.uiStore.dialogData.canCancel, false);
    h.choose('stopConversion', true);
    assert.equal(await invalid, false);
    assert.deepEqual(h.edits, []);
    const pending = h.guard.beforeOutput(output(true));
    await settle();
    assert.equal(h.uiStore.dialogData.canPause, pause);
    h.choose(pause ? 'pauseConversion' : 'keepConverting');
    assert.equal(await pending, true);
    assert.equal(h.events.some(e => e.kind === 'stop'), false);
  }
});
