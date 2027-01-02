import test from 'node:test';
import assert from 'node:assert/strict';
import { render } from 'svelte/server';
import { loadControl } from './svelte-harness.mjs';
import { randomSkeletonWidth } from '../src/renderer/lib/components/Text/skeletonWidth.ts';

test('text placeholders vary within the requested width, leaving the layout and final text alone', t => {
  const sample = t.mock.method(Math, 'random', () => 0);
  assert.equal(randomSkeletonWidth(), 0.65);
  sample.mock.mockImplementation(() => 0.9999);
  assert.equal(randomSkeletonWidth(0.84), 0.84);

  const imports = { randomSkeletonWidth: () => 0.8 };
  const Text = loadControl('Text/SkeletonText.svelte', imports);
  const Bar = loadControl('Discovery/DiscoveryBar.svelte', imports);
  for (const control of [Text, Bar]) {
    const show = randomWidth => render(control, { props: {
      loading: true, shape: 'value', width: '65%', randomWidth, children() {},
    } }).body;
    assert.match(show(undefined), /width: 65%; scale: 0\.8 1;/);
    assert.match(show(false), /width: 65%;/);
    assert.doesNotMatch(show(false), /scale:/);
  }
  const loaded = render(Text, { props: { loading: false, children: p => p.push('Ready') } }).body;
  assert.match(loaded, /Ready/);
  assert.doesNotMatch(loaded, /scale:|class="bar /);
});

test('card text widths vary by slot and match the same card during grid reflow', () => {
  let sample = 0;
  const Card = loadControl('Discovery/DiscoveryCardSkeleton.svelte', {
    randomSkeletonWidth: max => max * (0.7 + (sample++ % 10) / 40),
  });
  const shapes = (index, shimmer, randomWidth) => {
    const { body } = render(Card, { props: { index, shimmer, randomWidth } });
    return Array.from(body.matchAll(/<rect data-shape="([^"]+)"[^>]*>/g), ([tag, shape]) => [shape, tag]);
  };
  const first = shapes(0, true);
  assert.deepEqual(shapes(0, false), first);
  const second = shapes(1, true);
  assert.deepEqual(first.filter(([, tag], i) => tag !== second[i][1]).map(([shape]) => shape),
    ['title', 'credit', 'stat']);
  assert.deepEqual(shapes(0, true, false), shapes(1, true, false));
});
