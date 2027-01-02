import test from 'node:test';
import assert from 'node:assert/strict';
import { playDiscoveryReveal } from '../src/renderer/lib/utils/discoveryReveal.ts';

function surface() {
  const animations = [];
  return {
    animations,
    animate(frames, timing) {
      const animation = { frames, timing, cancelled: false, cancel() { this.cancelled = true; } };
      animations.push(animation);
      return animation;
    },
  };
}

function observeLabels(t) {
  const original = globalThis.ResizeObserver;
  const observed = new Set();
  let notify;
  globalThis.ResizeObserver = class {
    constructor(callback) { notify = callback; }
    observe(target) { observed.add(target); }
    disconnect() { observed.clear(); }
  };
  t.after(() => {
    if (original) globalThis.ResizeObserver = original;
    else delete globalThis.ResizeObserver;
  });
  return { observed, resize: (target, width) => notify([{ target, contentRect: { width } }]) };
}

test('Discover bars grow and shrink on the title line throughout the card crossfade', t => {
  const { observed } = observeLabels(t);
  const skeleton = surface(), title = surface(), credit = surface(), artwork = surface();
  const line = (y, width) => ({ x: 71, y, width, height: 21 });
  const cover = { x: 16, y: 14, width: 44, height: 44 };
  const stop = playDiscoveryReveal(skeleton, [
    { bar: title, target: { dataset: { shape: 'title' } }, from: line(15.5, 100), to: line(15.5, 150) },
    { bar: credit, target: { dataset: { shape: 'credit' } }, from: line(39.5, 100), to: line(39.5, 50) },
    { bar: artwork, target: { dataset: { shape: 'artwork' } }, from: cover, to: cover },
  ], 200, () => {});

  const [fade] = skeleton.animations;
  assert.deepEqual(fade.frames, [{ opacity: 1 }, { opacity: 0 }]);
  assert.equal(fade.timing.delay ?? 0, 0);
  assert.equal(fade.timing.duration, 400);
  for (const [bar, scale] of [[title, 1.5], [credit, 0.5]]) {
    const [resize] = bar.animations;
    assert.equal(resize.timing.delay ?? 0, 0);
    assert.equal(resize.timing.duration, fade.timing.duration);
    assert.equal(resize.frames[1].transform, `translate(0px, 0px) scaleX(${scale})`);
  }
  assert.equal(artwork.animations.length, 0);
  assert.equal(observed.size, 2);
  stop();
  assert.equal(observed.size, 0);
  assert.equal(fade.onfinish, null);
  assert.ok([fade, ...title.animations, ...credit.animations].every(a => a.cancelled));
});

test('a reused card redirects its title bar from the visible width without restarting the fade', t => {
  const { resize } = observeLabels(t);
  const skeleton = surface(), bar = surface();
  const target = { dataset: { shape: 'title' } };
  const rect = width => ({ x: 71, y: 15.5, width, height: 21 });
  bar.getBBox = () => rect(100);
  bar.getBoundingClientRect = () => rect(130);
  const stop = playDiscoveryReveal(skeleton, [{ bar, target, from: rect(100), to: rect(180) }], 200, () => {});
  const [fade] = skeleton.animations;
  fade.currentTime = 150;
  resize(target, 180);
  assert.equal(bar.animations.length, 1, 'the first observer notification leaves the animation alone');
  resize(target, 70);
  const [first, replacement] = bar.animations;
  assert.ok(first.cancelled);
  assert.deepEqual(replacement.frames, [{ transform: 'scaleX(1.3)' }, { transform: 'scaleX(0.7)' }]);
  assert.equal(replacement.timing.duration, 250);
  assert.equal(skeleton.animations.length, 1);
  assert.equal(fade.currentTime, 150);
  stop();
  assert.ok(replacement.cancelled);
});

test('details resize from their column edges without moving matching rows', () => {
  const skeleton = surface(), label = surface(), value = surface();
  const rect = (x, width) => ({ x, y: 30, width, height: 18 });
  playDiscoveryReveal(skeleton, [
    { bar: label, target: { dataset: { shape: 'label' } }, from: rect(0, 50), to: rect(0, 60) },
    { bar: value, target: { dataset: { shape: 'value' } }, from: rect(120, 80), to: rect(160, 40) },
  ], 200, () => {}, { host: surface(), content: surface(), startHeight: 240, endHeight: 240 });
  assert.equal(label.animations[0].frames[1].transform, 'translate(0px, 0px) scaleX(1.2)');
  assert.equal(value.animations[0].frames[1].transform, 'translate(0px, 0px) scaleX(0.5)');
  assert.equal(skeleton.animations.length, 1, 'only the crossfade runs when the catalog has the right number of fields');
});

test('the Discover sidebar still resizes before fading in its details', () => {
  const skeleton = surface(), host = surface(), content = surface();
  let done = false;
  playDiscoveryReveal(skeleton, [], 150, () => { done = true; }, {
    host, content, startHeight: 90, endHeight: 180,
  });
  const [resize, fade] = skeleton.animations;
  assert.deepEqual(resize.frames, [{ height: '90px' }, { height: '180px' }]);
  assert.deepEqual(host.animations[0].frames, resize.frames);
  assert.equal(fade.timing.delay, resize.timing.duration);
  assert.deepEqual(content.animations[0].timing, fade.timing);
  assert.deepEqual(content.animations[0].frames, [{ opacity: 0 }, { opacity: 1 }]);
  fade.onfinish();
  assert.equal(done, true);
});
