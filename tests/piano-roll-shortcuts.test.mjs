import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { createDefaultSettings } from '../src/shared/defaults/settings.ts';
import { matchViewHotkey } from '../src/renderer/lib/utils/inAppHotkeys.ts';

const source = readFileSync(new URL('../src/renderer/lib/components/Studio/PianoRollCanvas.svelte', import.meta.url), 'utf8');
const handler = stripTypeScriptTypes(source.slice(source.indexOf('  function handleGlobalKeyDown('), source.indexOf('  function handleGlobalKeyUp(')));

function roll(transcribing = false) {
  const calls = [];
  const record = name => (...args) => calls.push([name, ...args]);
  const playbackStore = { selectedMarkerId: 1, navigateMarker: record('marker'), deleteSelectedMarker: record('delete'),
    currentTimeSeconds: 10, durationSeconds: 60, seek: record('song') };
  const preview = transcribing ? { currentTimeSeconds: 2, durationSeconds: 6, seek: record('preview') } : undefined;
  const settingsStore = { settings: createDefaultSettings() };
  const uiStore = { activeTab: transcribing ? 'converter' : 'studio' };
  const context = {
    playbackStore, preview, transport: preview ?? playbackStore, settingsStore, uiStore,
    matchViewHotkey,
    zoomInX: record('x+'), zoomOutX: record('x-'), resetZoomX: record('reset'),
    zoomInY: record('y+'), zoomOutY: record('y-'), fitKeyHeight: record('fit'),
    onScrollChange: record('scroll'), cancelZoomAnimations() {},
  };
  const down = new Function(...Object.keys(context), `
    let scrollX = 75, scrollY = 8;
    const TOTAL_PITCHES = 88, zoomY = 5, canvasContainer = { clientHeight: 420 };
    ${handler}
    return handleGlobalKeyDown;
  `)(...Object.values(context));
  function press(code, options = {}) {
    let handled = false;
    const old = globalThis.document;
    globalThis.document = { hasFocus: () => true, activeElement: null };
    try {
      down({ code, key: code, ctrlKey: false, shiftKey: false, altKey: false, metaKey: false,
        ...options, preventDefault() { handled = true; } });
      return handled;
    } finally {
      if (old === undefined) delete globalThis.document;
      else globalThis.document = old;
    }
  }
  return { calls, press, uiStore, settingsStore, playbackStore };
}

test('both rolls use the six toolbar zoom commands, allow repeat, and clamp vertical scrolling', () => {
  for (const preview of [false, true]) {
    const h = roll(preview);
    for (const modifier of ['ctrlKey', 'altKey']) {
      for (const key of ['Equal', 'Minus', 'Digit0']) assert.ok(h.press(key, { [modifier]: true, repeat: true }));
    }
    h.press('ArrowUp');
    h.press('ArrowDown');
    assert.deepEqual(h.calls, [['x+'], ['x-'], ['reset'], ['y+'], ['y-'], ['fit'], ['scroll', 75, 0], ['scroll', 75, 20]]);
  }
});

test('seek shortcuts target the active transport and cannot edit Studio markers during transcription', () => {
  const h = roll(true);
  for (const shiftKey of [false, true]) {
    h.press('ArrowLeft', { shiftKey });
    h.press('ArrowRight', { shiftKey });
  }
  h.press('Home');
  h.press('End');
  for (const key of ['BracketLeft', 'BracketRight', 'Delete', 'Backspace']) assert.equal(h.press(key), false);
  assert.deepEqual(h.calls, [['preview', 1], ['preview', 3], ['preview', 0], ['preview', 6],
    ['preview', 0], ['scroll', 0, 8], ['preview', 6]]);
  const studio = roll();
  studio.press('ArrowLeft', { shiftKey: true });
  studio.press('BracketLeft');
  studio.press('BracketRight');
  studio.press('Delete');
  studio.press('Delete', { repeat: true });
  studio.playbackStore.selectedMarkerId = null;
  assert.equal(studio.press('Delete'), false);
  assert.deepEqual(studio.calls, [['song', 5], ['marker', 'prev'], ['marker', 'next'], ['delete']]);
});

test('hidden, suspended, disabled and unbound rolls do not consume shortcuts', () => {
  for (const preview of [false, true]) {
    const h = roll(preview);
    for (const [owner, key, value] of [[h.uiStore, 'activeTab', preview ? 'studio' : 'converter'],
      [h.uiStore, 'gameSelectorOpen', true], [h.uiStore, 'activeDialog', 'settings'],
      [h.settingsStore, 'hotkeysSuspended', true], [h.settingsStore.settings, 'inAppHotkeysEnabled', false],
      [h.settingsStore.settings, 'pianoRollHotkeys', []]]) {
      const original = owner[key];
      owner[key] = value;
      assert.equal(h.press('Equal', { ctrlKey: true }), false);
      owner[key] = original;
    }
    const zoom = h.settingsStore.settings.pianoRollHotkeys.find(binding => binding.action === 'RollZoomInX');
    zoom.key = 'KeyZ';
    assert.equal(h.press('Equal', { ctrlKey: true }), false);
    assert.ok(h.press('KeyZ', { ctrlKey: true }));
    assert.deepEqual(h.calls, [['x+']]);
  }
});
