import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import test from 'node:test';
import { setImmediate as turn } from 'node:timers/promises';
import { connectDeepLinks } from '../src/renderer/lib/backend/deepLinks.ts';

function harness(takePending) {
  const batches = [], errors = [];
  let wake, stopped = false;
  const dispose = connectDeepLinks({
    takePending,
    onPending(callback) { wake = callback; return () => { stopped = true; }; },
  }, batch => batches.push(batch), error => errors.push(error));
  return { wake, dispose, batches, errors, stopped: () => stopped };
}

test('a link arriving during the startup drain is delivered in order without parallel reads', async () => {
  const startup = Promise.withResolvers();
  const first = {kind: 'addSource', url: 'https://source.example/manifest.json'};
  const second = {kind: 'addModel', url: 'https://catalog.example/manifest.json', model: 'piano'};
  let calls = 0;
  const h = harness(async () => ++calls === 1 ? startup.promise : [second]);
  h.wake();
  h.wake();
  h.wake();
  assert.equal(calls, 1);
  startup.resolve([first]);
  await turn();
  assert.equal(calls, 2);
  assert.deepEqual(h.batches, [[first], [second]]);
  assert.deepEqual(h.errors, []);
  h.dispose();
  assert.equal(h.stopped(), true);
  h.wake();
  assert.equal(calls, 2);
});

test('a failed read does not lose a later wakeup, and shutdown ignores pending replies', async () => {
  const late = Promise.withResolvers();
  const error = Error('IPC offline');
  const link = { kind: 'selectModel', model: 'large' };
  let calls = 0;
  const h = harness(async () => {
    if (++calls === 1) throw error;
    return calls === 2 ? [link] : late.promise;
  });
  h.wake();
  h.wake();
  await turn();
  assert.deepEqual(h.errors, [error]);
  assert.deepEqual(h.batches, [[link]]);
  h.wake();
  h.dispose();
  late.resolve([link]);
  await turn();
  assert.equal(h.batches.length, 1);
});

test('launch arguments are drained once the native listener is ready, including late teardown', async () => {
  const code = stripTypeScriptTypes(readFileSync(new URL('../src/renderer/lib/backend/runtime.ts', import.meta.url), 'utf8'))
    .replace("import { waitForBackendReady } from './startupGate';", 'const waitForBackendReady = async () => {};')
    .replaceAll("import('@tauri-apps/api/event')", 'Promise.resolve({ listen })')
    .replaceAll('export ', '');
  const calls = [];
  const registration = Promise.withResolvers();
  const runtime = new Function('window', 'listen', 'console', code + '\nreturn listenTauri;');
  const desktop = { __TAURI_INTERNALS__: {} };
  const subscribe = runtime(desktop, async () => registration.promise, console);
  const stop = subscribe('deep-link:pending', () => {}, () => calls.push('ready'));
  const abandoned = subscribe('deep-link:pending', () => {}, () => calls.push('stale'));
  abandoned();
  await turn();
  assert.deepEqual(calls, []);
  registration.resolve(() => calls.push('stopped'));
  await turn();
  // The two listener registrations settle independently.
  assert.deepEqual(calls.toSorted(), ['ready', 'stopped']);
  stop();
  assert.deepEqual(calls.toSorted(), ['ready', 'stopped', 'stopped']);
  const offline = runtime(desktop, async () => { throw Error('no events'); }, { error() {} });
  const remove = offline('deep-link:pending', () => {}, () => calls.push('launch only'));
  await turn();
  assert.equal(calls.at(-1), 'launch only');
  remove();
});
