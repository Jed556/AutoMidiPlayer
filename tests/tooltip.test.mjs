import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { compile, compileModule } from 'svelte/compiler';
import * as svelte from 'svelte/internal/client';
import { elementByClass, loadControl } from './svelte-harness.mjs';
import { render } from 'svelte/server';
import { tooltipRevealFrames } from '../src/renderer/lib/utils/textSweep.ts';
import { enUS } from '../src/renderer/lib/i18n/locales/en-US.ts';
import { zhCN } from '../src/renderer/lib/i18n/locales/zh-CN.ts';

let harnessId = 0;

async function harness(t) {
  const keys = ['window', 'document', 'requestAnimationFrame', 'MutationObserver'];
  const originals = new Map(keys.map(key => [key, Object.getOwnPropertyDescriptor(globalThis, key)]));
  const events = new Map();
  let frames = [];
  let onMutation;
  globalThis.MutationObserver = class {
    constructor(callback) { onMutation = callback; }
    observe() {}
  };
  globalThis.window = {
    innerWidth: 1024, innerHeight: 768,
    addEventListener(name, callback) {
      if (!events.has(name)) events.set(name, new Set());
      events.get(name).add(callback);
    },
    removeEventListener(name, callback) { events.get(name)?.delete(callback); },
  };
  globalThis.document = {
    documentElement: { classList: { contains: () => false } },
    body: {},
    querySelectorAll: () => [],
  };
  globalThis.requestAnimationFrame = callback => { frames.push(callback); return frames.length; };
  const key = `__tooltipHarness${++harnessId}`;
  globalThis[key] = { animationStore: { isOff: true, durationMs: 0 } };
  const source = stripTypeScriptTypes(readFileSync(new URL('../src/renderer/lib/ui/tooltipManager.svelte.ts', import.meta.url), 'utf8'))
    .replace("import { animationStore } from '../state/animationStore.svelte.js';", `const { animationStore } = globalThis.${key};`);
  const compiled = compileModule(source, { filename: 'tooltipManager.svelte.js', generate: 'client' }).js.code
    .replace("'svelte/internal/client'", JSON.stringify(import.meta.resolve('svelte/internal/client')));
  const { tooltipManager: manager } = await import(`data:text/javascript;base64,${Buffer.from(compiled).toString('base64')}`);
  globalThis[key] = { tooltipManager: manager };
  const action = stripTypeScriptTypes(readFileSync(new URL('../src/renderer/lib/actions/tooltip.ts', import.meta.url), 'utf8'))
    .replace("'svelte/attachments'", JSON.stringify(import.meta.resolve('svelte/attachments')))
    .replace(/import \{[^}]+\} from '..\/ui\/tooltipManager.svelte';/, `const { tooltipManager } = globalThis.${key};`);
  const { tooltipAction: tooltip } = await import(`data:text/javascript;base64,${Buffer.from(action).toString('base64')}`);
  delete globalThis[key];
  manager.initGlobal();
  t.after(() => {
    manager.hide(true);
    for (const [name, descriptor] of originals) {
      if (descriptor) Object.defineProperty(globalThis, name, descriptor);
      else delete globalThis[name];
    }
  });
  return {
    manager, tooltip,
    dispatch(name, event = {}) { for (const callback of events.get(name) ?? []) callback(event); },
    mutate(target, attributeName) { onMutation([{ type: 'attributes', target, attributeName }]); },
    frame() { const pending = frames; frames = []; pending.forEach(callback => callback()); },
    activate(target, text = 'Tooltip', options = {}, mouseEvent) {
      manager.show(target, { text, delay: 10_000, exitDelay: 0, ...options }, mouseEvent);
      manager.isRendered = true;
      manager.isVisible = true;
    },
  };
}

function target(rect = { left: 100, right: 200, top: 100, bottom: 130, width: 100, height: 30 }, attributes = {}, parent = null) {
  const listeners = new Map();
  return {
    getAttribute: name => attributes[name] ?? null,
    hasAttribute: name => name in attributes,
    setAttribute(name, value) { attributes[name] = value; },
    removeAttribute(name) { delete attributes[name]; },
    closest(selector) {
      if (selector.includes('[title]') && ['title', 'data-tooltip', 'data-amp-tooltip'].some(key => key in attributes)) return this;
      if (parent) return parent.closest(selector);
      return null;
    },
    contains(node) { return node === this; },
    addEventListener(name, cb) {
      if (!listeners.has(name)) listeners.set(name, new Set());
      listeners.get(name).add(cb);
    },
    removeEventListener(name, cb) {
      listeners.get(name)?.delete(cb);
    },
    dispatch(name, e = {}) {
      for (const cb of listeners.get(name) ?? []) cb(e);
    },
    getBoundingClientRect: () => rect,
  };
}

function duringRender(callback) {
  // Svelte uses the same mutation guard for templates and derived expressions.
  return svelte.get(svelte.derived(() => { callback(); return true; }));
}

test('removing a focused control during rendering defers tooltip state changes', async t => {
  const h = await harness(t);
  h.activate(target());
  h.manager.isVisible = false;
  assert.throws(() => duringRender(() => { h.manager.isVisible = false; }), /state_unsafe_mutation/);
  assert.doesNotThrow(() => duringRender(() => h.dispatch('focusout')));
  assert.equal(h.manager.isRendered, true, 'The render pass cannot update global tooltip state');
  await Promise.resolve();
  assert.equal(h.manager.isVisible, false);
  assert.equal(h.manager.isRendered, false);
});

test('a delayed focusout cannot dismiss a newly shown tooltip, including the same target', async t => {
  const h = await harness(t);
  const first = target();
  const second = target();
  h.activate(first);
  h.dispatch('focusout');
  h.activate(second, 'Second');
  await Promise.resolve();
  assert.equal(h.manager.isVisible, true);
  assert.equal(h.manager.options.text, 'Second');
  h.dispatch('focusout');
  h.activate(second, 'Refocused');
  await Promise.resolve();
  assert.equal(h.manager.isVisible, true);
  assert.equal(h.manager.options.text, 'Refocused');
});

test('destroying a tooltip action is safe during rendering and only hides its own target', async t => {
  const h = await harness(t);
  const active = target();
  const unrelated = h.tooltip(target(), 'Unrelated');
  h.activate(active);
  assert.doesNotThrow(() => duringRender(() => unrelated.destroy()));
  await Promise.resolve();
  assert.equal(h.manager.isVisible, true);
  const action = h.tooltip(active, 'Active');
  assert.doesNotThrow(() => duringRender(() => action.destroy()));
  await Promise.resolve();
  assert.equal(h.manager.isVisible, false);
  assert.equal(h.manager.isRendered, false);
});

test('disabling an unrelated tooltip action preserves the current tooltip', async t => {
  const h = await harness(t);
  const action = h.tooltip(target(), 'Inactive');
  h.activate(target());
  action.update({ text: 'Inactive', disabled: true });
  await Promise.resolve();
  assert.equal(h.manager.isVisible, true);
});

test('follow-off anchors to the element center regardless of entry point or pointer movement', async t => {
  const h = await harness(t);
  const wide = target({ left: 100, right: 700, top: 200, bottom: 400, width: 600, height: 200 });
  for (const position of ['top', 'bottom', 'left', 'right']) {
    h.activate(wide, 'Anchored', { position, followCursor: false }, { clientX: 150, clientY: 220 });
    h.manager.updatePosition();
    const before = { ...h.manager.coords };
    if (position === 'top' || position === 'bottom') assert.equal(before.left, 400);
    else assert.equal(before.top, 300);
    h.manager.updateMousePosition({ clientX: 650, clientY: 380 });
    h.frame();
    h.manager.updatePosition(); // Resize/scroll must not re-anchor to the last pointer position either.
    assert.deepEqual(h.manager.coords, before);
  }
});

test('global follow toggles reposition the active tooltip and follow pointer movement', async t => {
  const h = await harness(t);
  h.activate(target(), 'Follow', {}, { clientX: 120, clientY: 115 });
  h.manager.updatePosition();
  assert.equal(h.manager.coords.left, 150);
  h.manager.setFollowCursor(true);
  assert.equal(h.manager.coords.left, 120);
  h.manager.updateMousePosition({ clientX: 180, clientY: 120 });
  h.frame();
  assert.equal(h.manager.coords.left, 180);
  h.manager.setFollowCursor(false);
  assert.equal(h.manager.coords.left, 150);
});

test('changing an active action follow/position option applies without changing its text', async t => {
  const h = await harness(t);
  const node = target();
  const action = h.tooltip(node, { text: 'Same', followCursor: false });
  h.activate(node, 'Same', { followCursor: false }, { clientX: 180, clientY: 115 });
  h.manager.updatePosition();
  assert.doesNotThrow(() => duringRender(() => action.update({ text: 'Same', followCursor: true, position: 'bottom' })));
  await Promise.resolve();
  h.frame();
  assert.equal(h.manager.coords.left, 180);
  assert.equal(h.manager.coords.actualPosition, 'bottom');
  action.update({ text: 'Same', followCursor: false });
  await Promise.resolve();
  assert.equal(h.manager.coords.left, 150);
});

test('per-tooltip follow overrides take precedence over the global default', async t => {
  const h = await harness(t);
  h.manager.setFollowCursor(true);
  h.activate(target(), 'Override', { followCursor: false }, { clientX: 180, clientY: 115 });
  h.manager.updatePosition();
  assert.equal(h.manager.coords.left, 150);
  h.manager.setFollowCursor(false);
  h.activate(target(), 'Override', { followCursor: true }, { clientX: 180, clientY: 115 });
  h.manager.updatePosition();
  assert.equal(h.manager.coords.left, 180);
});

test('keyboard focus anchors to the focused element even when follow is enabled', async t => {
  const h = await harness(t);
  h.manager.setFollowCursor(true);
  h.manager.updateMousePosition({ clientX: 800, clientY: 600 });
  h.activate(target());
  h.manager.updatePosition();
  assert.equal(h.manager.coords.left, 150);
  assert.equal(h.manager.coords.top, 94);
});

test('moving the pointer over a focused control resumes following after click focus', async t => {
  const h = await harness(t);
  const node = target();
  h.manager.setFollowCursor(true);
  h.activate(node);
  h.manager.updatePosition();
  assert.equal(h.manager.coords.left, 150);
  h.dispatch('mousemove', { target: node, clientX: 180, clientY: 115 });
  h.frame();
  assert.equal(h.manager.coords.left, 180);
});

test('tooltips flip at each viewport edge and stay inside the viewport in both modes', async t => {
  const h = await harness(t);
  h.manager.registerTooltipElement({ offsetWidth: 120, offsetHeight: 28 });
  const edges = [
    ['top', 'bottom', { left: 400, right: 500, top: 0, bottom: 30, width: 100, height: 30 }, 450, 5],
    ['bottom', 'top', { left: 400, right: 500, top: 738, bottom: 768, width: 100, height: 30 }, 450, 763],
    ['left', 'right', { left: 0, right: 100, top: 300, bottom: 330, width: 100, height: 30 }, 5, 315],
    ['right', 'left', { left: 924, right: 1024, top: 300, bottom: 330, width: 100, height: 30 }, 1019, 315],
  ];
  for (const followCursor of [false, true]) {
    for (const [position, expected, rect, clientX, clientY] of edges) {
      h.activate(target(rect), 'Edge', { position, followCursor }, { clientX, clientY });
      h.manager.updatePosition();
      const { top, left, actualPosition } = h.manager.coords;
      assert.equal(actualPosition, expected);
      const x = left - (actualPosition === 'left' ? 120 : actualPosition === 'right' ? 0 : 60);
      const y = top - (actualPosition === 'top' ? 28 : actualPosition === 'bottom' ? 0 : 14);
      assert.ok(x >= 8 && x + 120 <= 1016, `${position}: horizontal bounds`);
      assert.ok(y >= 8 && y + 28 <= 760, `${position}: vertical bounds`);
    }
  }
});

test('deferred action options cannot overwrite a replacement tooltip', async t => {
  const h = await harness(t);
  const node = target();
  const action = h.tooltip(node, 'First');
  h.activate(node, 'First');
  action.update({ text: 'Updated', followCursor: true });
  h.activate(node, 'Replacement', { followCursor: false });
  await Promise.resolve();
  h.frame();
  assert.equal(h.manager.options.text, 'Replacement');
  assert.equal(h.manager.options.followCursor, false);
});

test('global attribute tooltips respond to follow and position changes while hovered', async t => {
  const h = await harness(t);
  const node = target(undefined, { 'data-tooltip': 'Attribute tooltip', 'data-tooltip-follow': 'false' });
  h.dispatch('mouseover', { target: node, clientX: 180, clientY: 115 });
  h.manager.isRendered = true;
  h.manager.updatePosition();
  assert.equal(h.manager.coords.left, 150);
  node.setAttribute('data-tooltip-follow', 'true');
  h.mutate(node, 'data-tooltip-follow');
  assert.equal(h.manager.coords.left, 180);
  node.setAttribute('data-tooltip-position', 'bottom');
  h.mutate(node, 'data-tooltip-position');
  assert.equal(h.manager.coords.actualPosition, 'bottom');
  h.dispatch('mousemove', { clientX: 120, clientY: 120 });
  h.frame();
  assert.equal(h.manager.coords.left, 120);
  node.setAttribute('data-tooltip-follow', 'false');
  h.mutate(node, 'data-tooltip-follow');
  assert.equal(h.manager.coords.left, 150);
  node.removeAttribute('data-tooltip-position');
  h.mutate(node, 'data-tooltip-position');
  h.manager.setDefaultPosition('right');
  assert.equal(h.manager.coords.actualPosition, 'right');
});

test('player and song list anchor tooltips only to the title or artist that overflows', () => {
  const overflow = readFileSync(new URL('../src/renderer/lib/components/Text/OverflowText.svelte', import.meta.url), 'utf8');
  assert.match(overflow, /tooltipDisabled = \$derived\(showTooltip === 'overflow' && !overflowing\)/);
  assert.match(overflow, /data-tooltip-disabled=\{tooltipDisabled \? 'true' : undefined\}/);
  assert.match(overflow, /data-tooltip-follow=\{followCursor\}/);
  const row = readFileSync(new URL('../src/renderer/lib/components/Library/SongListRow.svelte', import.meta.url), 'utf8');
  const source = readFileSync(new URL('../src/renderer/lib/components/Playback/SongInfoControl.svelte', import.meta.url), 'utf8');
  for (const [component, name] of [[row, 'song-title'], [row, 'song-artist'], [source, 'title-text'], [source, 'artist-text']]) {
    const field = elementByClass(component, name);
    assert.doesNotMatch(field, /\btitle=/);
    assert.match(field, /<OverflowText\b[^>]*showTooltip="overflow"[^>]*followCursor=\{false\}/);
  }
  assert.match(source, /\.title-text,\s*\.artist-text\s*\{[^}]*width:\s*fit-content/);
  assert.match(source, /artistWidth\s*=\s*rect\.width\s*}/,
    'The transcription label must keep its fractional width when the overflow loop ends');
  assert.match(source, /\.info-stack\s*:global\(\.overflow-text\)\s*\{[^}]*width:\s*fit-content/);
});

test('a cached song tooltip closes when the text fits and returns when clipped again', async t => {
  const h = await harness(t);
  const node = target(undefined, { title: 'Long song title', 'data-tooltip-follow': 'false' });
  const hover = () => h.dispatch('mouseover', { target: node, clientX: 130, clientY: 110 });
  hover();
  assert.equal(node.getAttribute('data-amp-tooltip'), 'Long song title');
  h.manager.isRendered = true;
  h.manager.isVisible = true;
  node.setAttribute('data-tooltip-disabled', 'true');
  h.mutate(node, 'data-tooltip-disabled');
  await new Promise(resolve => setTimeout(resolve, 150));
  assert.equal(h.manager.isVisible, false);
  hover();
  assert.equal(h.manager.isCurrentTarget(node), false);
  node.removeAttribute('data-tooltip-disabled');
  hover();
  assert.equal(h.manager.isCurrentTarget(node), true);
  assert.equal(h.manager.options.followCursor, false);
});

test('a disabled reason is cleared when a button becomes available', async t => {
  const h = await harness(t);
  const node = target();
  const action = h.tooltip(node, 'Models are currently in use.');
  assert.equal(node.getAttribute('data-amp-tooltip'), 'Models are currently in use.');
  action.update(undefined);
  assert.equal(node.getAttribute('data-amp-tooltip'), null);
  h.dispatch('mouseover', { target: node, clientX: 130, clientY: 110 });
  assert.equal(h.manager.isCurrentTarget(node), false);
  action.destroy();
});

test('the global mouseover and action mouseenter share one morph to the next label', async t => {
  const h = await harness(t);
  const first = target();
  const next = target({ left: 204, right: 254, top: 100, bottom: 130, width: 50, height: 30 });
  const action = h.tooltip(next, { text: 'A much longer tooltip', followCursor: true });
  const pointer = { target: next, clientX: 234, clientY: 115 };
  h.activate(first, 'Hi');
  const revision = h.manager.contentRevision;
  h.dispatch('mouseover', pointer);
  assert.equal(h.manager.contentRevision, revision + 1);
  next.dispatch('mouseenter', pointer);
  assert.equal(h.manager.contentRevision, revision + 1);
  assert.equal(h.manager.options.followCursor, true);
  assert.equal(h.manager.morphContent, true);
  assert.equal(h.manager.isVisible, true);
  action.destroy();
});

test('an interrupted sweep clips both labels to the current surface from the first frame', () => {
  const from = { width: 120, height: 24 };
  const to = { width: 400, height: 48 };
  const reveal = tooltipRevealFrames(from, to);
  assert.equal(reveal[0].offset, 0);
  assert.equal(reveal.at(-1).offset, 1);
  for (const frame of reveal) {
    const [, right, bottom] = frame.clipPath.match(/^inset\(0 ([\d.]+)% ([\d.]+)% 0\)$/);
    const current = (a, b) => a + frame.offset * (b - a);
    assert.ok(Math.abs(to.width * (1 - right / 100) - current(from.width, to.width)) < 0.001);
    assert.ok(Math.abs(to.height * (1 - bottom / 100) - current(from.height, to.height)) < 0.001);
    assert.equal(frame.maskImage, reveal[0].maskImage);
  }
  assert.deepEqual(tooltipRevealFrames(to, from), []);
  assert.equal(tooltipRevealFrames(from, { ...from, height: 48 })[0].maskImage, undefined);
});

test('a fresh tooltip cannot paint its new label on a previous fading surface', async t => {
  const h = await harness(t);
  const far = target({ left: 650, right: 750, top: 100, bottom: 130, width: 100, height: 30 });
  for (const duringExit of [false, true]) {
    h.activate(target(), 'Hi');
    if (duringExit) h.manager.isVisible = false;
    h.manager.show(far, { text: 'A much longer tooltip', delay: 0 });
    assert.equal(h.manager.isRendered, false);
    assert.equal(h.manager.isVisible, false);
    await new Promise(resolve => setTimeout(resolve, 0));
    h.frame();
    assert.equal(h.manager.isRendered, true);
    assert.equal(h.manager.isVisible, false);
    h.frame();
    assert.equal(h.manager.isVisible, true);
    assert.equal(h.manager.morphContent, false);
  }
});

test('text updates before the entrance keep the latest label hidden until its first frame', async t => {
  const h = await harness(t);
  const node = target();
  const action = h.tooltip(node, 'Hi');
  h.manager.show(node, { text: 'Hi', delay: 0 });
  action.update('Updated while waiting');
  await Promise.resolve();
  assert.equal(h.manager.options.text, 'Updated while waiting');
  assert.equal(h.manager.isRendered, false);
  assert.equal(h.manager.isVisible, false);
  await new Promise(resolve => setTimeout(resolve, 0));
  h.frame();
  h.manager.updateCurrentText('Updated while mounting');
  assert.equal(h.manager.isVisible, false);
  h.frame();
  assert.equal(h.manager.isVisible, true);
  assert.equal(h.manager.morphContent, false);
  assert.equal(h.manager.options.text, 'Updated while mounting');
  action.destroy();
});

test('toggling or updating a hovered control preserves the tooltip without disappearing', async t => {
  const h = await harness(t);
  const node = target();
  const action = h.tooltip(node, 'Initial Text');
  h.activate(node, 'Initial Text', {}, { clientX: 150, clientY: 115 });
  h.manager.updatePosition();
  assert.equal(h.manager.isVisible, true);
  assert.equal(h.manager.options.text, 'Initial Text');

  // Simulate focusout and mouseout that can occur during click re-rendering while pointer stays on target
  h.dispatch('focusout');
  h.dispatch('mouseout', { target: node, relatedTarget: null });
  action.update('Updated Text');

  await Promise.resolve();
  h.frame();

  assert.equal(h.manager.isVisible, true);
  assert.equal(h.manager.options.text, 'Updated Text');

  // Verify that any pending handoff timer does not dismiss the active tooltip while hovering
  await new Promise(resolve => setTimeout(resolve, 150));
  assert.equal(h.manager.isVisible, true);
});

test('clicking bottom panel controls preserves tooltip and updates text when still hovered', async t => {
  const h = await harness(t);
  const panel = { closest: sel => sel.includes('player-control-panel') ? panel : null };
  const node = target({ left: 100, right: 200, top: 100, bottom: 130, width: 100, height: 30 }, { title: 'Play' }, panel);
  h.dispatch('mouseover', { target: node, clientX: 150, clientY: 115 });
  h.activate(node, 'Play', {}, { clientX: 150, clientY: 115 });
  assert.equal(h.manager.isVisible, true);
  assert.equal(h.manager.options.text, 'Play');

  // Control is toggled on click, title attribute changes to Pause
  node.setAttribute('title', 'Pause');
  h.dispatch('click', { target: node, clientX: 150, clientY: 115 });
  h.frame();

  assert.equal(h.manager.isVisible, true);
  assert.equal(h.manager.options.text, 'Pause');

  await new Promise(resolve => setTimeout(resolve, 150));
  assert.equal(h.manager.isVisible, true);
});

test('OverflowText configures CSS transition to fade in and out gradient clipper on hover', () => {
  const source = readFileSync(new URL('../src/renderer/lib/components/Text/OverflowText.svelte', import.meta.url), 'utf8');
  assert.match(source, /transition:\s*--overflow-fade-left/);
  assert.match(source, /--overflow-fade-right/);
  assert.match(source, /@media \(prefers-reduced-motion: reduce\) \{[\s\S]*?\.overflow-text \{ transition: none; \}/);
  assert.match(source, /:global\(\.no-animations\)\s*\.overflow-text \{ transition: none; \}/);
});

test('clicking toggle button in dialogs preserves tooltip and morphs text while still hovered', async t => {
  const h = await harness(t);
  const node = target({ left: 800, right: 832, top: 40, bottom: 72, width: 32, height: 32 });
  const action = h.tooltip(node, 'Show direct dependencies and credits');
  h.activate(node, 'Show direct dependencies and credits', {}, { clientX: 816, clientY: 56 });
  assert.equal(h.manager.isVisible, true);
  assert.equal(h.manager.options.text, 'Show direct dependencies and credits');

  // Pointer down & focusin when pressing the button
  h.dispatch('pointerdown', { target: node, clientX: 816, clientY: 56 });
  h.dispatch('focusin', { target: node });

  // Click event and action update to toggled text while still hovered
  h.dispatch('click', { target: node, clientX: 816, clientY: 56 });
  action.update('Show all licenses');

  await Promise.resolve();
  h.frame();

  assert.equal(h.manager.isVisible, true);
  assert.equal(h.manager.options.text, 'Show all licenses');
  assert.equal(h.manager.morphContent, true);

  // Still visible after handoff timeout
  await new Promise(resolve => setTimeout(resolve, 150));
  assert.equal(h.manager.isVisible, true);

  // Moving pointer away from button dismisses tooltip
  node.dispatch('mouseleave', { target: node, relatedTarget: null });
  await new Promise(resolve => setTimeout(resolve, 150));
  assert.equal(h.manager.isVisible, false);
});

function dropdownLabels(props) {
  const labels = [];
  const Dropdown = loadControl('Common/Dropdown.svelte', {
    createDropdownState: () => ({ isOpen: true }), onDestroy() {}, FluentIcon() {},
    CustomScrollViewer(payload, { children }) { children(payload); },
    OverflowText(_, { text, showTooltip }) { labels.push([text, showTooltip]); },
  });
  return { html: render(Dropdown, { props }).body, labels };
}

test('dropdown triggers, options and group names only repeat their label when clipped', () => {
  const { html, labels } = dropdownLabels({
    options: [{ value: 1, label: 'Medium', description: 'Balanced' }, { isSubmenu: true, label: 'More', items: [] }],
    value: 1, title: ' Medium ', tooltipText: 'Medium', singleLineDescriptions: true,
  });
  assert.doesNotMatch(html, / (?:data-tooltip|title)=/);
  assert.deepEqual(labels, [
    ['Medium', 'overflow'], ['Medium', 'overflow'], ['Balanced', 'overflow'], ['More', 'overflow'],
  ]);
  assert.deepEqual(dropdownLabels({ placeholder: 'Select', title: 'Select' }).labels, [['Select', 'overflow']]);
});

test('dropdowns keep descriptive help and respect an explicit tooltip opt-out', () => {
  const props = { options: [1, 2], value: 1, title: 'Choose a channel', ariaLabel: 'Channel' };
  const { html, labels } = dropdownLabels(props);
  assert.match(html, /data-tooltip="Choose a channel"/);
  assert.match(html, /aria-label="Channel"/);
  assert.deepEqual(labels, [['1', false], ['1', 'overflow'], ['2', 'overflow']]);
  const help = dropdownLabels({ options: ['Automatic'], tooltipText: 'Follow the system' });
  assert.deepEqual(help.labels, [['Automatic', false], ['Automatic', 'overflow']]);
  const quiet = dropdownLabels({ ...props, showTooltips: false });
  assert.doesNotMatch(quiet.html, /data-tooltip="Choose a channel"/);
  assert.ok(quiet.labels.every(([, tooltip]) => !tooltip));
});

test('TooltipHost formats localized WIP tooltips with a centered secondary row and cone icon', () => {
  const filename = 'TooltipHost.svelte';
  const source = readFileSync(new URL('../src/renderer/lib/components/Feedback/' + filename, import.meta.url), 'utf8');
  const { warnings } = compile(source, { filename, generate: 'client', css: 'external' });
  assert.deepEqual(warnings.filter(w => w.code === 'css_unused_selector'), []);

  const renderTooltip = (locale, text) => {
    const icons = [];
    const tooltipManager = {
      isRendered: true,
      isVisible: true,
      coords: { top: 100, left: 100, actualPosition: 'top' },
      options: { text },
      contentRevision: 0,
      morphContent: false,
      registerTooltipElement() {},
    };
    const TooltipHost = loadControl('Feedback/TooltipHost.svelte', {
      onMount() {},
      onDestroy() {},
      tick: async () => {},
      untrack: fn => fn(),
      fromAction: () => () => {},
      portal: () => () => {},
      tooltipManager,
      animationStore: { durationMs: 0 },
      t: key => key.split('.').reduce((value, part) => value[part], locale),
      createFrameResizeObserver: () => ({ observe() {}, disconnect() {} }),
      animateTextSweep: () => [],
      tooltipRevealFrames: () => [],
      FluentIcon(renderer, props) {
        icons.push(props);
        renderer.push(`<i data-icon="${props.name}" data-size="${props.size}" class="${props.class}"></i>`);
      },
      PedalIcon() {},
      SettingsPathText() {},
    });
    return { html: render(TooltipHost).body, icons };
  };

  for (const locale of [enUS, zhCN]) {
    const [heading, status] = locale.converter.sendToEditor.split('\n');
    const { html, icons } = renderTooltip(locale, locale.converter.sendToEditor);
    assert.match(html, /class="[^"]*\bamp-tooltip-label\b[^"]*\bis-wip\b/);
    assert.match(html, new RegExp(`<span class="amp-tooltip-heading[^>]*>${heading}</span>`));
    assert.match(
      html,
      new RegExp(`<span class="amp-tooltip-wip[^>]*>.*<i data-icon="RoadCone16" data-size="10" class="amp-tooltip-wip-icon"></i>.*<span>${status}</span>.*</span>`)
    );
    assert.equal(icons.length, 1);
    assert.equal(icons[0].name, 'RoadCone16');
    assert.equal(icons[0].size, 10);
  }

  const plain = renderTooltip(enUS, 'Favorites\n5 songs • 12:34');
  assert.doesNotMatch(plain.html, /\bis-wip\b/);
  assert.equal(plain.icons.length, 0);
});
