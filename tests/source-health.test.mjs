import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { compile } from 'svelte/compiler';
import * as server from 'svelte/internal/server';
import { render } from 'svelte/server';
import { MIDI_SOURCE_PRESETS, midiSourceDetails } from '../src/shared/defaults/midiSources.ts';
import { createHealthReader, summarizeHealth } from '../src/renderer/lib/utils/sourceHealth.ts';

test('Settings can display official MIDI sources immediately, including disconnected presets', () => {
  assert.ok(MIDI_SOURCE_PRESETS.length);
  for (const preset of MIDI_SOURCE_PRESETS) {
    const details = midiSourceDetails({ id: preset.id, enabled: false });
    assert.equal(details.name, preset.name);
    assert.equal(details.icon, preset.icon);
    assert.equal(details.manifestUrl, new URL('/manifest.json', preset.origin).href);
    assert.ok(details.official && details.available);
    assert.deepEqual(midiSourceDetails({ id: preset.id, enabled: true }), details);
  }
});

function sourceList(midiSources, { pendingVerification = new Set(), healthErrors = new Map(), wrapped = [] } = {}) {
  const filename = 'MidiSources.svelte';
  const source = readFileSync(new URL(`../src/renderer/lib/components/Settings/${filename}`, import.meta.url), 'utf8');
  const { js } = compile(source, { filename, generate: 'server' });
  const code = js.code.replace(/^import [^;]+;$/gm, '').replace('export default function', 'return function');
  const imports = {
    MIDI_SOURCE_PRESETS, midiSourceDetails, pendingVerification, animationStore: { isOff: true },
    settingsStore: { settings: { midiSources } },
    connectionChecks: new Map(), localFallbacks: new Set(), healthErrors,
    t: (key, params) => params?.name ?? key,
    onDestroy() {}, Button() {}, GradientSweep() {}, DiscoverySourceIcon() {},
    OverflowText() {}, WrappingText(_, { text }) { wrapped.push(text); }, FluentIcon() {}, SourceConnection() {},
  };
  return new Function('$', ...Object.keys(imports), code)(server, ...Object.values(imports));
}

test('MIDI Sources animates wrapping for names, unavailable sources and the empty list', () => {
  const sources = [{ id: 'missing-source', enabled: false }];
  const wrapped = [];
  const MidiSources = sourceList(sources, { wrapped });
  assert.match(render(MidiSources).body, /data-source-id="missing-source"/);
  assert.deepEqual(wrapped, ['missing-source', 'settings.unavailableMidiSource']);
  sources.pop();
  wrapped.length = 0;
  assert.doesNotMatch(render(MidiSources).body, /data-source-id=/);
  assert.deepEqual(wrapped, ['settings.noInstalledMidiSources']);
});

test('MIDI Sources shows the Cloudflare health button only for enabled sources with pending verification', () => {
  const bitmidi = { id: 'bitmidi', enabled: true };
  const pendingVerification = new Set();
  const MidiSources = sourceList([{ id: 'nanomidi', enabled: true }, bitmidi], { pendingVerification });
  const buttons = () => render(MidiSources).body.match(/<button [^>]*aria-haspopup="dialog".*?<\/button>/g) ?? [];
  assert.deepEqual(buttons(), []);
  pendingVerification.add(bitmidi.id);
  const tagged = buttons();
  assert.equal(tagged.length, 1);
  assert.match(tagged[0], /sourceHealth\.verificationRequired.*BitMidi/);
  assert.match(tagged[0], /Cloudflare\.svg/);
  bitmidi.enabled = false;
  assert.deepEqual(buttons(), []);
  bitmidi.enabled = true;
  pendingVerification.clear();
  assert.deepEqual(buttons(), []);
});

test('a source HTTP error is an accessible Health button until the error clears', () => {
  const healthErrors = new Map([['nanomidi', 502]]);
  const MidiSources = sourceList([{ id: 'nanomidi', enabled: true }, { id: 'bitmidi', enabled: true }], { healthErrors });
  const buttons = render(MidiSources).body.match(/<button [^>]*aria-haspopup="dialog".*?<\/button>/g) ?? [];
  assert.equal(buttons.length, 1);
  assert.match(buttons[0], /aria-label="HTTP 502 · nanoMIDI"/);
  assert.match(buttons[0], />HTTP 502</);
  healthErrors.clear();
  assert.doesNotMatch(render(MidiSources).body, /aria-haspopup="dialog"/);
});

test('custom source details come from the saved manifest and missing presets stay unavailable', () => {
  const custom = {
    manifestUrl: 'https://example.org/catalog/manifest.json',
    manifest: { id: 'custom', name: 'Local catalog', icon: '/logo.png', endpoints: { browse: '/browse' } },
  };
  const details = midiSourceDetails({ id: MIDI_SOURCE_PRESETS[0].id, enabled: true, custom });
  assert.equal(details.official, false);
  assert.equal(details.available, true);
  assert.equal(details.name, custom.manifest.name);
  assert.equal(details.icon, custom.manifest.icon);
  assert.equal(details.manifestUrl, custom.manifestUrl);
  const missing = midiSourceDetails({ id: 'removed', enabled: true });
  assert.equal(missing.available, false);
  assert.equal(missing.name, 'removed');
  assert.equal(missing.manifestUrl, '');
});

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
  }, (id, code) => changes.push([id, code]), new Set());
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
  }, (_, code) => changes.push(code), new Set());
  await assert.rejects(read('custom'), /Offline/);
  await read('custom');
  assert.deepEqual(changes, [null]);
});

test('verification uses a native flag and preserves both device and add-on health', () => {
  const blocked = snapshot(200, { reachable: false, httpStatus: 403, verificationRequired: true }, 'unavailable');
  assert.equal(summarizeHealth(blocked).verificationRequired, false);
  assert.equal(summarizeHealth({ ...blocked, verificationRequired: true }).verificationRequired, true);
  const device = { reachable: true, httpStatus: 200, latencyMs: 25 };
  const available = summarizeHealth({ ...blocked, device });
  assert.equal(available.status, 'operational');
  assert.equal(available.upstreamStatus, 200);
  assert.equal(available.upstreamMs, 25);
  assert.equal(available.upstreamDown, false);
  assert.equal(summarizeHealth({ ...blocked, httpStatus: 502, device }).serverError, 502);
  assert.equal(summarizeHealth({ ...snapshot(200, { httpStatus: 503 }), device }).serverError, 503);
});

test('the health indicator shows local fallback only for a working device connection', () => {
  const hosted = snapshot(200, { httpStatus: 200, reachable: true });
  const device = { mode: 'device', httpStatus: 200, reachable: true };
  assert.equal(summarizeHealth(hosted).statusLabel, 'operational');
  assert.equal(summarizeHealth({ ...hosted, device }).statusLabel, 'localFallback');
  const blocked = snapshot(200, { httpStatus: 403, reachable: false }, 'unavailable');
  assert.equal(summarizeHealth({ ...blocked, device }).statusLabel, 'localFallback');
  const offline = { reachable: false, httpStatus: 403 };
  assert.equal(summarizeHealth({ ...blocked, device: offline }).statusLabel, 'upstreamDown');
  assert.equal(summarizeHealth({ ...blocked, device: { ...offline, verificationRequired: true } }).statusLabel, 'verificationRequired');
});

test('pending verification survives cancellation and clears when local or hosted access succeeds', async () => {
  const pending = new Set();
  const blocked = snapshot(200, { reachable: false, httpStatus: 403 }, 'unavailable');
  let response = { ...blocked, verificationRequired: true };
  const fallback = [];
  const read = createHealthReader(async () => response, (_, __, local) => fallback.push(local), pending);
  await read('bitmidi');
  assert.ok(pending.has('bitmidi'));
  response = { ...blocked, device: { reachable: false, error: 'Verification cancelled' } };
  await read('bitmidi', true);
  assert.ok(pending.has('bitmidi'));
  response = { ...blocked, device: { reachable: true, httpStatus: 200 } };
  await read('bitmidi', true);
  assert.equal(pending.size, 0);
  response = { ...blocked, device: { reachable: false, verificationRequired: true } };
  await read('bitmidi');
  assert.ok(pending.has('bitmidi'));
  response = snapshot(200, { reachable: true });
  await read('bitmidi');
  assert.equal(pending.size, 0);
  assert.deepEqual(fallback, [false, false, true, false, false]);
});

test('a delayed background challenge cannot overwrite a successful verification', async () => {
  for (const verifyFirst of [true, false]) {
    const pending = new Set(['bitmidi']);
    const background = Promise.withResolvers();
    const read = createHealthReader(async (_, interactive) => interactive
      ? snapshot(200, { reachable: true }) : background.promise, () => {}, pending);
    const first = read('bitmidi', verifyFirst);
    const second = read('bitmidi', !verifyFirst);
    await (verifyFirst ? first : second);
    background.resolve({ ...snapshot(403, {}), verificationRequired: true });
    await Promise.all([first, second]);
    assert.equal(pending.size, 0);
  }
});

test('background health cannot start or consume an interactive request', async () => {
  const calls = [];
  const read = createHealthReader(async (id, interactive) => {
    calls.push([id, interactive]);
    return snapshot(200, {});
  }, () => {}, new Set());
  const background = read('bitmidi');
  const verify = read('bitmidi', true);
  assert.equal(verify, read('bitmidi', true));
  assert.notEqual(background, verify);
  await Promise.all([background, verify]);
  assert.deepEqual(calls, [['bitmidi', false], ['bitmidi', true]]);
});
