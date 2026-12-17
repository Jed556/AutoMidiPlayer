import test from 'node:test';
import assert from 'node:assert/strict';
import { createHealthReader, summarizeHealth } from '../src/renderer/lib/utils/sourceHealth.ts';

const snapshot = (httpStatus, upstream, status = 'operational') => ({
  httpStatus, elapsedMs: 12,
  body: { status, service: { upstream, uptimeSeconds: 0 }, traffic: { totalRequests: 0, responses: { serverError: 7 } } },
});

test('source cards show current server errors, including nested errors on HTTP 200', () => {
  for (const code of [500, 503, 599]) {
    const summary = summarizeHealth(snapshot(200, { httpStatus: code }));
    assert.equal(summary.serverError, code);
    assert.equal(summary.status, 'unavailable');
    assert.equal(summary.upstreamDown, true);
  }
  assert.equal(summarizeHealth(snapshot(502, { httpStatus: 503 })).serverError, 502);
  assert.equal(summarizeHealth(snapshot(502, { httpStatus: 503 })).upstreamDown, false);
  assert.equal(summarizeHealth({ httpStatus: 504, body: 'Gateway timeout' }).serverError, 504);
  assert.equal(summarizeHealth(snapshot(200, { httpStatus: 200 })).serverError, null);
  for (const code of [404, 499, 500.1, 600, null, '503', {}]) {
    assert.equal(summarizeHealth(snapshot(200, { httpStatus: code })).serverError, null);
  }
});

test('summaries preserve zero values and treat unrecognized responses as unknown', () => {
  const report = summarizeHealth(snapshot(200, { httpStatus: 200, latencyMs: 0 }, 'degraded'));
  assert.equal(report.status, 'degraded');
  assert.equal(report.uptimeSeconds, 0);
  assert.equal(report.requests, 0);
  assert.equal(report.upstreamMs, 0);
  assert.equal(summarizeHealth(snapshot(200, { reachable: false })).status, 'unavailable');
  for (const body of [null, {}, [], 'bad gateway', { status: 1, service: { upstream: [] } }]) {
    assert.equal(summarizeHealth({ httpStatus: 200, body }).status, 'unknown');
  }
});

test('simultaneous checks share only the current request and refresh clears the correct failure', async () => {
  const calls = [], changes = [];
  const read = createHealthReader(async id => {
    calls.push(id);
    return snapshot(calls.length === 1 ? 503 : 200, {});
  }, (id, code) => changes.push([id, code]));
  const first = read('a');
  assert.equal(first, read('a'));
  await Promise.all([first, read('b')]);
  await read('a');
  assert.deepEqual(calls, ['a', 'b', 'a']);
  assert.deepEqual(changes, [['a', 503], ['b', null], ['a', null]]);
});

test('transport failures do not invent HTTP errors or prevent retries', async () => {
  let calls = 0;
  const changes = [];
  const read = createHealthReader(async () => {
    if (!calls++) throw Error('Offline');
    return snapshot(200, { httpStatus: 200 });
  }, (_, code) => changes.push(code));
  await assert.rejects(read('custom'), /Offline/);
  await read('custom');
  assert.deepEqual(changes, [null]);
});
