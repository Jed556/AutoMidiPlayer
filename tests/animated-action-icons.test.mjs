import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { folderBackMaskHeight, folderCover, folderLink, folderLinkPulse } from '../src/renderer/lib/components/Icons/folderMotion.ts';
import { paperFlight, paperPosition } from '../src/renderer/lib/components/Icons/deleteMotion.ts';
import { compile } from 'svelte/compiler';
import { render } from 'svelte/server';
import { untrack } from 'svelte';
import { Tween } from 'svelte/motion';
import { ICONS } from '../src/renderer/lib/components/Icons/iconData.ts';
import { loadControl } from './svelte-harness.mjs';
import { leftPath, rightPath, playSlices, pauseSlices, shapePath, waitingBar } from '../src/renderer/lib/components/Icons/playPauseMotion.ts';
import { downloadMotion } from '../src/renderer/lib/components/Icons/downloadMotion.ts';
import { saveMotion } from '../src/renderer/lib/components/Icons/saveMotion.ts';
import { visibilityMotion } from '../src/renderer/lib/components/Icons/visibilityMotion.ts';
import { iconButton } from '../src/renderer/lib/components/Icons/iconButton.ts';

test('button animations follow rapid skips, ignore disabled controls and replay once per preview trigger', () => {
  const button = new EventTarget();
  const node = { closest: () => button };
  const press = () => button.dispatchEvent(new Event('click'));
  let plays = 0;
  const click = () => { plays++; };
  const binding = iconButton(node, { click });
  press();
  press();
  assert.equal(plays, 2);
  button.disabled = true;
  press();
  button.disabled = false;
  button.inert = true;
  press();
  button.inert = false;
  assert.equal(plays, 2);
  binding.destroy();
  press();
  assert.equal(plays, 2);

  const preview = iconButton(node, { click, trigger: 0 });
  press();
  preview.update({ click, trigger: 1 });
  preview.update({ click, trigger: 1 });
  assert.equal(plays, 3);
  preview.destroy();
});

test('Play and Pause keep drawable SVG geometry with and without CSS path transitions', () => {
  const filename = 'PlayPauseIcon.svelte';
  const source = readFileSync(new URL('../src/renderer/lib/components/Icons/' + filename, import.meta.url), 'utf8');
  const { css, warnings } = compile(source, { filename, generate: 'client', css: 'external' });
  assert.deepEqual(warnings.filter(w => w.code === 'css_unused_selector'), []);
  assert.match(source, /<path [^>]*d=\{leftPath\(/);
  assert.match(source, /<path [^>]*d=\{rightPath\(/);
  assert.match(css.code, /transition:\s*d\s/);

  for (const [path, startX, endX] of [[leftPath, 3, 2], [rightPath, 7.9, 10]]) {
    const points = progress => {
      const d = path(progress);
      assert.match(d, /^M [\d.]+ [\d.]+ C [\d. ]+ Z$/);
      const coords = d.match(/[\d.]+/g).map(Number);
      assert.equal(coords.length, 2 + 8 * 6);
      assert.deepEqual(coords.slice(-2), coords.slice(0, 2));
      return coords;
    };
    const play = points(0), pause = points(1);
    assert.equal(play[0], startX);
    assert.equal(pause[0], endX);
    points(0.5).forEach((v, i) => assert.ok(Math.abs(v - (play[i] + pause[i]) / 2) < 1e-8));
  }
});

test('waiting splits Play into three slices and grows Pause’s middle bar from the center', () => {
  assert.equal(playSlices.length, 3);
  assert.equal(shapePath(pauseSlices[0]), leftPath(1));
  assert.equal(shapePath(pauseSlices[2]), rightPath(1));
  assert.ok(pauseSlices[1].every(v => v === 8));
  const bounds = points => {
    const xs = points.filter((_, i) => i % 2 === 0);
    const ys = points.filter((_, i) => i % 2 === 1);
    return [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
  };
  const pieces = playSlices.map(bounds);
  assert.deepEqual(pieces.map(([left, right]) => [left, right]), [[3, 7.1], [6.9, 11.1], [10.9, 15.25]]);
  assert.ok(pieces[0][2] < pieces[1][2] && pieces[1][2] < pieces[2][2]);
  for (let i = 0; i < 3; i++) {
    for (const height of [3.5, 8, 14]) {
      const bar = waitingBar(i, height);
      assert.equal(bar.length, playSlices[i].length);
      assert.equal(bar.length, pauseSlices[i].length);
      assert.deepEqual(bar.slice(-2), bar.slice(0, 2));
      const [left, right, top, bottom] = bounds(bar);
      assert.equal((left + right) / 2, 3 + i * 5);
      assert.equal((top + bottom) / 2, 8);
      assert.equal(bottom - top, height);
      assert.equal(right - left, 3);
    }
  }
});

test('download hover runs once across re-entry, respects keyboard intent, and detaches cleanly', async t => {
  const previous = globalThis.CSSAnimation;
  globalThis.CSSAnimation = class {
    constructor(finished) { this.finished = finished; }
  };
  t.after(() => {
    if (previous === undefined) delete globalThis.CSSAnimation;
    else globalThis.CSSAnimation = previous;
  });
  const control = new EventTarget();
  let keyboard = false, disabled = false, moving = false;
  const passes = [];
  control.matches = selector => selector === ':focus-visible' && keyboard;
  control.closest = () => disabled ? control : null;
  const svg = {
    closest: selector => {
      assert.ok(selector.includes('[role="button"]'), 'the inner model action is its own target');
      return control;
    },
    hasAttribute: () => moving,
    setAttribute: () => { moving = true; },
    removeAttribute: () => { moving = false; },
    getAnimations: options => {
      assert.equal(options.subtree, true);
      const pass = Promise.withResolvers();
      passes.push(pass);
      return [new CSSAnimation(Promise.resolve()), new CSSAnimation(pass.promise)];
    },
  };
  const enter = () => control.dispatchEvent(new Event('pointerenter'));
  const focus = () => control.dispatchEvent(new Event('focus'));
  const finish = async i => {
    passes[i].resolve();
    await new Promise(resolve => setImmediate(resolve));
  };

  const binding = downloadMotion(svg, { reduced: false });
  focus();
  assert.equal(passes.length, 0, 'mouse focus should not trigger a second pass');
  enter();
  control.dispatchEvent(new Event('pointerleave'));
  enter();
  assert.equal(passes.length, 1);
  assert.equal(moving, true);
  await finish(0);
  assert.equal(moving, false);
  keyboard = true;
  focus();
  assert.equal(passes.length, 2);
  binding.update({ reduced: true });
  assert.equal(moving, false, 'turning animations off stops the current pass');
  enter();
  assert.equal(passes.length, 2);
  binding.update({ reduced: false });
  disabled = true;
  enter();
  focus();
  assert.equal(passes.length, 2);
  disabled = false;
  enter();
  await finish(1);
  assert.equal(moving, true, 'the previous pass cannot clear the new animation');
  await finish(2);
  binding.destroy();
  enter();
  assert.equal(passes.length, 3);

  const button = downloadMotion(svg, { hovered: false, reduced: false, trigger: 0 });
  enter();
  assert.equal(passes.length, 3, 'shared Button supplies its own hover state');
  button.update({ hovered: true, reduced: false, trigger: 0 });
  await finish(3);
  button.update({ hovered: true, reduced: false, trigger: 0 });
  assert.equal(passes.length, 4);
  button.update({ hovered: false, reduced: false, trigger: 1 });
  await finish(4);
  assert.equal(passes.length, 5);
  button.destroy();
});

test('Svelte preserves all the download animation selectors on the SVG', () => {
  const filename = 'ArrowDownloadIcon.svelte';
  const source = readFileSync(new URL('../src/renderer/lib/components/Icons/' + filename, import.meta.url), 'utf8');
  const { css, warnings } = compile(source, { filename, generate: 'client', css: 'external' });
  assert.deepEqual(warnings.filter(w => w.code === 'css_unused_selector'), []);
  for (const stroke of ['download-arrow', 'download-shaft', 'download-wing']) {
    assert.ok(css.code.includes('[data-motion] .' + stroke));
  }
});

test('location paths use the same field and Browse is a labeled ghost icon button', () => {
  const source = readFileSync(new URL('../src/renderer/lib/views/SettingsView.svelte', import.meta.url), 'utf8');
  assert.equal(source.match(/class="fluent-path-input"/g)?.length, 2);
  const browse = source.split('<Button ').find(part => part.includes('settingsStore.browseMidiFolder()'));
  assert.match(browse, /variant="ghost" size="icon" icon="FolderLink28"/);
  assert.match(browse, /title=\{t\('settings\.browse'\)\}/);
});

test('source connection keeps a single pair of fixed-size plugs during checks and state changes', () => {
  const connection = readFileSync(new URL('../src/renderer/lib/components/Settings/SourceConnection.svelte', import.meta.url), 'utf8');
  const icon = readFileSync(new URL('../src/renderer/lib/components/Icons/PlugIcon.svelte', import.meta.url), 'utf8');
  assert.doesNotMatch(connection, /\{#key enabled\}|scale\(/);
  assert.match(connection, /enabled \? 'PlugConnected24' : 'PlugDisconnected24'/);
  assert.equal(icon.match(/d=\{shell\}/g)?.length, 2);
  assert.doesNotMatch(icon, /scale\(|\{#if connected\}/);
  assert.match(icon, /prefersReducedMotion\.current/);
});

test('Save lifts the same tab and thickens its rim inward as it shrinks into the slot', () => {
  function measure(frame) {
    const [outer, inner] = [...frame.tabPath.matchAll(/M-([\d.]+) ([\d.]+)H[\d.]+V([\d.]+)a([\d.]+)/g)]
      .map(([, x, top, tangent, radius]) => ({
        width: 2 * Number(x), top: Number(top), height: Number(tangent) + Number(radius) - Number(top)
      }));
    return { width: outer.width, height: outer.height, stroke: inner.top, opening: inner.height };
  }

  const start = saveMotion(0), peak = saveMotion(.29), end = saveMotion(1);
  assert.deepEqual(measure(start), { width: 9, height: 6.5, stroke: 1.5, opening: 3.5 });
  assert.deepEqual(measure(end), { width: 6, height: 5.25, stroke: 2.625, opening: 0 });
  assert.equal(start.lift, 0);
  assert.equal(end.lift, 0);
  assert.ok(peak.lift > 2 && peak.lift < 3, 'the raised tab stays inside the view box');
  assert.equal(peak.body, 0, 'the body remains outlined while the tab rises');
  assert.equal(saveMotion(.64).press, 1);
  assert.equal(end.press, 0);
  assert.equal(end.body, 1);
  assert.ok(measure(peak).opening > 0 && measure(peak).opening < 3.5);

  let last = measure(start);
  for (let i = 1; i <= 100; i++) {
    const next = measure(saveMotion(i / 100));
    assert.ok(next.width <= last.width && next.height <= last.height);
    assert.ok(next.stroke >= last.stroke && next.opening >= 0);
    assert.ok(next.opening <= last.opening && last.opening - next.opening < .1, 'no jump to solid');
    last = next;
  }
});

test('Save uses one lower label contour for the outline and the cutout throughout the crossfade', () => {
  const icon = readFileSync(new URL('../src/renderer/lib/components/Icons/SaveIcon.svelte', import.meta.url), 'utf8');
  assert.match(icon, /d=\{frame\.labelSlot\}/);
  assert.match(icon, /fill-rule="evenodd" d="\{solid\} \{frame\.labelSlot\}"/);
  for (const progress of [0, .4, .5, .6, .7, .8, 1]) {
    const { labelSlot, body } = saveMotion(progress);
    const corners = [...labelSlot.matchAll(/V([\d.]+)a/g)].map(match => Number(match[1]));
    const y = 14.25 + .75 * body;
    assert.deepEqual(corners, [y, y]);
  }
});

test('Folder Link completes a pulse in one opening and replays from its current spread', () => {
  const pulse = folderLinkPulse(0);
  assert.equal(pulse(0), 0);
  assert.equal(pulse(.5), 1);
  assert.equal(pulse(1), 0);
  for (const time of [.1, .3, .5, .7, .9]) {
    const spread = pulse(time);
    const replay = folderLinkPulse(spread);
    assert.equal(replay(0), spread);
    assert.equal(replay(.5), 1);
    assert.equal(replay(1), 0);
  }
});

test('Folder Link keeps the cutout concentric with both moving chain ends', () => {
  for (const spread of [0, .25, .5, .75, 1]) {
    const { bar, badge } = folderLink(spread);
    const [, left, right] = bar.match(/^M([\d.]+) 21\.25H([\d.]+)$/).map(Number);
    const [leftTip, rightTip] = [...badge.matchAll(/M([\d.]+) 18\.25/g)].map(m => Number(m[1]));
    assert.equal(leftTip - .5, left);
    assert.equal(rightTip + .5, right);
    assert.equal(left + right, 41);
    assert.equal(right - left, 5.5 + 3.5 * spread);
    assert.ok(badge.endsWith(bar));
  }
});

test('the folder keeps its full hinge, diagonal cut and smooth lower corner throughout opening', () => {
  for (const progress of [0, 0.25, 0.5, 0.75, 1]) {
    const cover = folderCover(progress);
    assert.ok(cover.startsWith('M12.5 13.5H3.5'));
    const lines = [...cover.matchAll(/L([\d.]+) ([\d.]+)/g)].map(([, x, y]) => [Number(x), Number(y)]);
    const [, notch, top] = lines;
    assert.ok(top[0] > notch[0] && top[1] < notch[1], 'the cut must not flatten');
    // The cover has a half-unit stroke on either side of the path.
    assert.ok(folderBackMaskHeight(progress) < top[1] - 0.5, 'leave a gap all the way to the right');

    // The lower-right curve must continue along the slanted edge without a kink.
    const points = [...cover.matchAll(/([\d.]+) ([\d.]+)/g)].map(([, x, y]) => [Number(x), Number(y)]);
    const [side, bottom, control] = points.slice(-5);
    const cross = (bottom[0] - side[0]) * (control[1] - bottom[1])
      - (bottom[1] - side[1]) * (control[0] - bottom[0]);
    assert.ok(Math.abs(cross) < 1e-8);
  }
});

test('paper arcs into the bin and has no return keyframe while the lid closes', () => {
  const launch = paperPosition(0);
  const peak = paperPosition(0.35);
  const landing = paperPosition(1);
  assert.ok(launch.x < 0 && peak.y < launch.y && peak.x < landing.x);
  assert.equal(landing.x, 12);
  assert.ok(landing.y - 3.6 > 7, 'the entire ball must finish below the rim');
  assert.equal(paperFlight[0].offset, 0);
  assert.equal(paperFlight.at(-1).offset, 1, 'an implicit last frame would move the paper back to the origin');
  assert.ok(paperFlight.at(-1).transform.startsWith('translate(12px, 12px)'));
});

test('the visibility eye finishes blinking before drawing a short upper-right to lower-left strike', () => {
  const numbers = path => path.match(/[\d.]+/g).map(Number);
  const open = visibilityMotion(0);
  const closed = numbers(visibilityMotion(.23).lid);
  assert.equal(closed[7], closed[17], 'upper and lower lids meet at the crown');
  assert.deepEqual(visibilityMotion(.54), open);
  let lastX = 19.5;
  for (let i = 0; i <= 100; i++) {
    const { lid, stroke, opacity } = visibilityMotion(i / 100);
    assert.doesNotMatch(lid, /NaN|undefined/);
    if (i <= 55) assert.equal(opacity, 0);
    const [x, y, endX, endY] = numbers(stroke);
    assert.deepEqual([x, y], [19.5, 4.5]);
    assert.ok(endX <= lastX && endY >= y);
    assert.ok(Math.abs(endX + endY - 24) < 1e-8);
    lastX = endX;
  }
  assert.equal(visibilityMotion(1).opacity, 1);
  assert.deepEqual(numbers(visibilityMotion(1).stroke), [19.5, 4.5, 4.5, 19.5]);
});

test('FluentIcon and EmptyTracksToggle share the animated visibility eye across Eye and EyeOff', () => {
  const seen = [];
  const VisibilityIcon = loadControl('Icons/VisibilityIcon.svelte', { Tween, untrack, visibilityMotion });
  const FluentIcon = loadControl('Icons/FluentIcon.svelte', {
    ICONS,
    VisibilityIcon(payload, props) {
      seen.push(props);
      VisibilityIcon(payload, props);
    },
  });

  const eyeHtml = render(FluentIcon, { props: { name: 'Eye', size: 12 } }).body;
  const offHtml = render(FluentIcon, { props: { name: 'EyeOff', size: 18 } }).body;
  const filledHtml = render(FluentIcon, { props: { name: 'EyeFilled', size: 24 } }).body;

  assert.deepEqual(
    seen.map(({ visible, filled, size }) => ({ visible, filled, size })),
    [
      { visible: true, filled: false, size: 12 },
      { visible: false, filled: false, size: 18 },
      { visible: true, filled: true, size: 24 },
    ]
  );
  assert.match(eyeHtml, /<circle cx="12" cy="12" r="3.26"/);
  assert.match(eyeHtml, /opacity="0"/);
  assert.match(offHtml, /opacity="1"/);
  assert.match(filledHtml, /fill-rule="evenodd"/);

  const uiStore = { showEmptyTracks: false };
  let buttonProps;
  const RealButton = loadControl('Common/Button.svelte', { FluentIcon, tooltip: () => () => {} });
  const EmptyTracksToggle = loadControl('Tracks/EmptyTracksToggle.svelte', {
    uiStore,
    t: key => key,
    Button(payload, props) {
      buttonProps = props;
      RealButton(payload, props);
    },
  });

  assert.match(render(EmptyTracksToggle).body, /opacity="1"/);
  assert.equal(buttonProps.icon, 'EyeOff');
  assert.equal(buttonProps.pressed, false);

  buttonProps.onclick();
  assert.match(render(EmptyTracksToggle).body, /opacity="0"/);
  assert.equal(buttonProps.icon, 'Eye');
  assert.equal(buttonProps.pressed, true);
});
