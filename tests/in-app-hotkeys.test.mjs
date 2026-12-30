import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { createDefaultSettings } from '../src/shared/defaults/settings.ts';
import { hotkeyBindingFromEvent } from '../src/shared/utils/hotkeyBindings.ts';
import { sameHotkey, controlUsesKey } from '../src/renderer/lib/utils/inAppHotkeys.ts';

const binding = (key, extra = {}) => ({ key, ctrl: false, alt: false, shift: false, ...extra });
test('in-app bindings recognize global legacy names, exact modifiers and distinct numpad keys', () => {
  for (const [physical, legacy] of [
    ['ArrowRight', 'Right'], ['ArrowDown', 'Down'], ['KeyQ', 'q'], ['Digit0', '0'],
    ['Escape', 'Esc'], ['Enter', 'Return'], ['PageDown', 'PgDn'], ['Slash', '/'],
  ]) {
    assert.ok(sameHotkey(binding(physical), binding(legacy, { meta: false })));
    for (const modifier of ['alt', 'shift', 'ctrl', 'meta']) {
      assert.equal(sameHotkey(binding(physical), binding(legacy, { [modifier]: true })), false);
    }
  }
  assert.equal(sameHotkey(binding('Numpad0'), binding('Digit0')), false);
  assert.equal(sameHotkey(binding(''), binding('')), false);
});

function harness() {
  const source = readFileSync(new URL('../src/renderer/App.svelte', import.meta.url), 'utf8');
  const handlers = stripTypeScriptTypes(source.slice(source.indexOf('  async function runInAppHotkey('), source.indexOf('  let currentTab =')));
  const calls = [];
  const record = action => (...args) => { calls.push([action, ...args]); };
  const settingsStore = { settings: createDefaultSettings(), hotkeysSuspended: false };
  const preview = { togglePlay: record('preview'), durationSeconds: 45, seek: record('seek'), pause: record('pausePreview'),
    stepSpeed: record('previewSpeed') };
  const context = {
    settingsStore, hotkeyBindingFromEvent, controlUsesKey, sameHotkey,
    uiStore: { activeTab: 'songs', goForward: record('forward'), goBack: record('back') },
    document: { activeElement: null, hasFocus: () => true }, updateStore: {},
    converterStore: { mainPreview: null, transport: preview },
    api: { playback: { panicStop: record('panic') } },
    discoveryPreviewStore: { stop: record('stopDiscovery') },
    playbackStore: { togglePlay: record('song'), nextTrack: record('next'), prevTrack: record('previous'),
      increaseSpeed: record('faster'), decreaseSpeed: record('slower'), stop: record('stop') },
  };
  const handle = new Function(...Object.keys(context), `
    const showStartup = false, showOnboarding = false;
    ${handlers}
    return handleGlobalKeydown;
  `)(...Object.values(context));
  function press(code = 'Space', options = {}) {
    const event = { code, key: code === 'Space' ? ' ' : code, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false,
      defaultPrevented: false, preventDefault() { this.defaultPrevented = true; }, ...options };
    handle(event);
    return event;
  }
  return { calls, press, ...context, settings: settingsStore.settings };
}

test('Space triggers once while focused and honors editing, overlays and independent scope switches', () => {
  const h = harness();
  assert.equal(h.press().defaultPrevented, true);
  assert.equal(h.press('Space', { repeat: true }).defaultPrevented, true);
  h.press('Space', { shiftKey: true });
  h.press('Space', { isComposing: true });
  h.press('Space', { defaultPrevented: true });
  h.document.hasFocus = () => false;
  h.press();
  h.document.hasFocus = () => true;
  for (const [target, key] of [[h.uiStore, 'gameSelectorOpen'], [h.uiStore, 'activeDialog'],
    [h.settingsStore, 'hotkeysSuspended'], [h.updateStore, 'isApplyingUpdate']]) {
    target[key] = true;
    h.press();
    target[key] = false;
  }
  for (const control of ['input', 'textarea', 'select', '[contenteditable]', 'button', '[role="slider"]', '[role="switch"]']) {
    h.document.activeElement = { closest: selector => selector.includes(control) ? {} : null };
    assert.equal(h.press().defaultPrevented, false, control);
  }
  h.document.activeElement = null;
  h.settings.inAppHotkeysEnabled = false;
  h.press();
  assert.deepEqual(h.calls, [['song']]);
  h.settings.inAppHotkeysEnabled = true;
  h.settings.hotkeysEnabled = false;
  h.press();
  assert.deepEqual(h.calls, [['song'], ['song']]);
});

test('global and local chords never trigger twice or accidentally move through the tab history', () => {
  const h = harness();
  const modifiers = { ctrlKey: true, altKey: true };
  h.settings.inAppHotkeys = [{ ...binding('ArrowRight', { ctrl: true, alt: true }), action: 'Next' }];
  h.press('ArrowRight', modifiers);
  h.press();
  assert.deepEqual(h.calls, []);
  h.settings.hotkeysEnabled = false;
  h.press('ArrowRight', modifiers);
  h.press('ArrowRight', { altKey: true });
  assert.deepEqual(h.calls, [['next'], ['forward']]);
});

test('navigation and reload defer to a custom shortcut only in its active view', () => {
  const h = harness();
  h.settings.sheetHotkeys = [{ ...binding('ArrowLeft', { alt: true }), action: 'SheetZoomOut' }];
  h.settings.pianoRollHotkeys = [{ ...binding('F5'), action: 'RollResetZoomX' }];
  h.uiStore.activeTab = 'sheet';
  assert.equal(h.press('ArrowLeft', { altKey: true }).defaultPrevented, false);
  for (const tab of ['studio', 'converter']) {
    h.uiStore.activeTab = tab;
    assert.equal(h.press('F5').defaultPrevented, false);
    assert.equal(h.press('ArrowLeft', { altKey: true }).defaultPrevented, true);
  }
  h.settings.inAppHotkeysEnabled = false;
  h.uiStore.activeTab = 'sheet';
  h.press('ArrowLeft', { altKey: true });
  assert.deepEqual(h.calls, [['back'], ['back'], ['back']]);
});

test('Studio can pan with Space without firing a second or disabled playback shortcut', () => {
  const h = harness();
  h.uiStore.activeTab = 'studio';
  const source = readFileSync(new URL('../src/renderer/lib/components/Studio/PianoRollCanvas.svelte', import.meta.url), 'utf8');
  const handlers = stripTypeScriptTypes(source.slice(source.indexOf('  function handleGlobalKeyDown('), source.indexOf('  let resizeObserver:')));
  const studio = new Function('uiStore', 'document', 'controlUsesKey', 'playbackStore', 'preview', 'settingsStore', 'matchViewHotkey', `
    let isSpacePressed = false;
    ${handlers}
    return { down: handleGlobalKeyDown, up: handleGlobalKeyUp, panning: () => isSpacePressed };
  `)(h.uiStore, h.document, controlUsesKey, h.playbackStore, undefined, h.settingsStore, () => undefined);
  for (const enabled of [true, false]) {
    h.settings.inAppHotkeysEnabled = enabled;
    const event = h.press();
    studio.down(event);
    assert.ok(studio.panning());
    studio.up(event);
    assert.ok(!studio.panning());
    assert.deepEqual(h.calls, [['song']]);
  }
});

test('the focused transport follows transcription, then returns to the active song', () => {
  const h = harness();
  h.settings.inAppHotkeys = ['PlayPause', 'Previous', 'Next', 'SpeedUp', 'SpeedDown', 'Panic']
    .map((action, i) => ({ ...binding('F' + (i + 6)), action }));
  h.uiStore.activeTab = 'converter';
  h.press('F9'); h.press('F10');
  assert.deepEqual(h.calls, [], 'an empty Transcription page cannot change the active song speed');
  h.converterStore.mainPreview = h.converterStore.transport;
  h.press('F6'); h.press('F7'); h.press('F8'); h.press('F9'); h.press('F10');
  assert.deepEqual(h.calls, [['preview'], ['seek', 0, { immediate: true }], ['seek', 45, { immediate: true }],
    ['previewSpeed', 0.1], ['previewSpeed', -0.1]]);
  h.calls.length = 0;
  h.uiStore.activeTab = 'studio';
  h.converterStore.mainPreview = null;
  h.press('F6'); h.press('F7'); h.press('F8'); h.press('F9'); h.press('F10'); h.press('F11');
  assert.deepEqual(h.calls, [['song'], ['previous'], ['next'], ['faster'], ['slower'],
    ['stopDiscovery'], ['panic'], ['stop'], ['pausePreview']]);
});
