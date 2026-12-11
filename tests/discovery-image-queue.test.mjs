import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import test from 'node:test';

function imageQueue() {
  const source = readFileSync(new URL('../src/renderer/lib/utils/discoveryImage.ts', import.meta.url), 'utf8')
    .replace("import { api } from '../backend';", '').replace(/^export /gm, '');
  const started = [];
  const completions = [];
  const api = { onlineMidi: { image: (_sourceId, url) => {
    started.push(url);
    return new Promise(resolve => completions.push(resolve));
  } } };
  const { resolveDiscoveryImage, peekDiscoveryImage, clearDiscoveryImageCache } = new Function('api',
    stripTypeScriptTypes(source, { mode: 'transform' }) +
    '\nreturn { resolveDiscoveryImage, peekDiscoveryImage, clearDiscoveryImageCache };')(api);
  return {
    started,
    load: (url, priority = 'normal', signal) => resolveDiscoveryImage('source', url, { priority, signal }),
    peek: url => peekDiscoveryImage('source', url),
    clear: clearDiscoveryImageCache,
    async complete(index, value = started[index]) {
      completions[index](value);
      await new Promise(resolve => setImmediate(resolve));
    },
  };
}

test('visible covers pass background work and cancelled cards release their queued requests', async () => {
  const q = imageQueue();
  const busy = ['a', 'b', 'c', 'd'].map(url => q.load(url));
  const gone = new AbortController();
  const skipped = q.load('gone', 'normal', gone.signal);
  const background = q.load('background');
  const visible = q.load('visible');
  assert.equal(q.load('visible', 'visible'), visible, 'promote the shared request in place');
  const detail = q.load('detail', 'high');
  gone.abort();
  assert.equal(await skipped, null);
  assert.deepEqual(q.started, ['a', 'b', 'c', 'd']);
  for (let i = 0; i < 7; i++) await q.complete(i);
  assert.deepEqual(q.started, ['a', 'b', 'c', 'd', 'detail', 'visible', 'background']);
  assert.deepEqual(await Promise.all([...busy, detail, visible, background]), q.started);
  assert.equal(await q.load('visible'), 'visible');
  assert.equal(q.started.length, 7);
});

test('leaving one recycled card preserves other consumers and restores their priority', async () => {
  const q = imageQueue();
  for (const url of ['a', 'b', 'c', 'd']) void q.load(url);
  const old = new AbortController();
  const shared = q.load('shared', 'visible', old.signal);
  assert.equal(q.load('shared'), shared);
  const onScreen = q.load('on-screen', 'visible');
  old.abort();
  await q.complete(0);
  assert.equal(q.started[4], 'on-screen');
  await q.complete(1);
  assert.equal(q.started[5], 'shared');
  await q.complete(4);
  await q.complete(5);
  assert.deepEqual(await Promise.all([shared, onScreen]), ['shared', 'on-screen']);
});

test('clearing the image cache settles queued callers and ignores stale in-flight completions', async () => {
  const q = imageQueue();
  for (const url of ['a', 'b', 'c', 'd']) void q.load(url);
  const controller = new AbortController();
  const waiting = q.load('queued', 'visible', controller.signal);
  q.clear();
  assert.equal(await waiting, null);
  const retry = q.load('a');
  controller.abort();
  await q.complete(0, 'old');
  assert.equal(q.peek('a'), null);
  await q.complete(4, 'new');
  assert.equal(await retry, 'new');
  assert.equal(q.peek('a'), 'new');
});
