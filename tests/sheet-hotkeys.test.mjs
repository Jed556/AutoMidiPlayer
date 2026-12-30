import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { createDefaultSettings } from '../src/shared/defaults/settings.ts';
import { matchViewHotkey, viewHotkeyTitle, hotkeyGroupsOverlap } from '../src/renderer/lib/utils/inAppHotkeys.ts';

const source = readFileSync(new URL('../src/renderer/lib/views/PianoSheetView.svelte', import.meta.url), 'utf8');
const handlers = stripTypeScriptTypes(source.slice(source.indexOf('  function zoomTo('), source.indexOf('  let isCopied =')));

function sheet(t) {
  const original = globalThis.document;
  const doc = globalThis.document = { hasFocus: () => true, activeElement: null };
  t.after(() => {
    if (original === undefined) delete globalThis.document;
    else globalThis.document = original;
  });
  const zoom = { target: 100, set(target, options) { this.target = target; this.duration = options.duration; } };
  const settings = createDefaultSettings();
  const context = {
    zoom, motionDuration: 210, minZoom: 75, maxZoom: 250, matchViewHotkey,
    settingsStore: { settings }, uiStore: { activeTab: 'sheet' }, playbackStore: { activeSong: {} },
    output: { fitWidthPercent: () => 138 },
  };
  const down = new Function(...Object.keys(context), handlers + '\nreturn handleSheetKey;')(...Object.values(context));
  function press(code, modifiers = {}) {
    const event = { code, key: code, ctrlKey: true, metaKey: false, altKey: false, shiftKey: false,
      defaultPrevented: false, preventDefault() { this.defaultPrevented = true; }, ...modifiers };
    down(event);
    return event.defaultPrevented;
  }
  return { ...context, settings, doc, press };
}

test('Sheet shortcuts share toolbar zoom, limits, fit measurement, motion and keypad aliases', t => {
  const { zoom, press } = sheet(t);
  assert.ok(press('Equal', { key: '+', shiftKey: true }));
  assert.equal(zoom.target, 125);
  assert.equal(zoom.duration, 210);
  assert.ok(press('Minus', { key: '-', metaKey: true, ctrlKey: false }));
  assert.equal(zoom.target, 100);
  assert.ok(press('Digit0'));
  assert.equal(zoom.target, 138);
  for (let i = 0; i < 8; i++) press('NumpadAdd', { repeat: true });
  assert.equal(zoom.target, 250);
  for (let i = 0; i < 8; i++) press('NumpadSubtract', { repeat: true });
  assert.equal(zoom.target, 75);
  assert.ok(press('Numpad0', { metaKey: true, ctrlKey: false }));
  assert.equal(zoom.target, 138);
});

test('only an active Sheet with a song accepts shortcuts and leaves typing alone', t => {
  const h = sheet(t);
  for (const [target, name, value] of [[h.doc, 'hasFocus', () => false],
    [h.doc, 'activeElement', { closest: selector => selector.includes('input') }],
    [h.uiStore, 'activeTab', 'studio'], [h.uiStore, 'gameSelectorOpen', true],
    [h.uiStore, 'activeDialog', 'settings'], [h.playbackStore, 'activeSong', null],
    [h.settingsStore, 'hotkeysSuspended', true], [h.settings, 'inAppHotkeysEnabled', false]]) {
    const previous = target[name];
    target[name] = value;
    assert.equal(h.press('Equal'), false, name);
    target[name] = previous;
  }
  for (const options of [{ ctrlKey: false }, { altKey: true }, { isComposing: true }, { defaultPrevented: true }]) {
    h.press('Equal', options);
  }
  assert.equal(h.zoom.target, 100);
  h.doc.activeElement = { closest: selector => selector.split(', ').includes('textarea') };
  assert.ok(h.press('Equal'));
  assert.equal(h.zoom.target, 125);
});

test('rebinding removes the old aliases and updates hints while preserving independent wheel input', t => {
  const { settings, press, zoom } = sheet(t);
  const title = () => viewHotkeyTitle(settings, 'SheetZoomIn', 'Zoom', 'Wheel');
  const binding = settings.sheetHotkeys.find(item => item.action === 'SheetZoomIn');
  assert.match(title(), /^Zoom \((Ctrl|Cmd)\+\+, Wheel\)$/);
  binding.key = 'KeyI';
  assert.equal(title(), 'Zoom (Ctrl+I, Wheel)');
  assert.equal(press('Equal', { key: '+', shiftKey: true }), false);
  assert.equal(press('NumpadAdd'), false);
  assert.ok(press('KeyI'));
  assert.equal(zoom.target, 125);
  settings.inAppHotkeysEnabled = false;
  assert.equal(title(), 'Zoom (Wheel)');
  settings.inAppHotkeysEnabled = true;
  binding.key = '';
  assert.equal(title(), 'Zoom (Wheel)');
  assert.equal(press('KeyI'), false);
});

test('only the two separate view groups can share a key', () => {
  for (const a of ['sheetHotkeys', 'pianoRollHotkeys']) {
    assert.ok(hotkeyGroupsOverlap(a, a));
    assert.ok(hotkeyGroupsOverlap(a, 'inAppHotkeys'));
    assert.ok(hotkeyGroupsOverlap('hotkeys', a));
  }
  assert.equal(hotkeyGroupsOverlap('sheetHotkeys', 'pianoRollHotkeys'), false);
});
