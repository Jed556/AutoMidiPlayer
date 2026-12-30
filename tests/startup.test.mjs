import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { compile } from 'svelte/compiler';
import { prepareConfigurationStartup } from '../src/renderer/lib/backend/configurationStartup.ts';

test('the first splash frame rechecks pending startup work and waits only while the backend is busy', async () => {
  const main = readFileSync(new URL('../src/renderer/main.ts', import.meta.url), 'utf8');
  const source = stripTypeScriptTypes(main.slice(main.indexOf('async function start()'), main.indexOf('void start().catch')))
    .replaceAll('import(', 'load(');
  const launch = new Function('prepareConfigurationStartup', 'load', 'events', `
    const document = { querySelector() {}, getElementById() {} };
    const window = { __TAURI_INTERNALS__: {} };
    const startupProgress = { advanceStartup() {} }, nativeStartupProgress = {};
    const requestAnimationFrame = fn => { events.push('frame'); fn(); };
    const setTimeout = fn => { events.push('wait'); fn(); };
    function bindBootWindowControls() {}
    function stopBootProgress() {}
    function setBackendReady() {}
    ${source}
    return start();
  `);
  for (const [first, later, expected] of [
    [{ ready: true }, [], ['read', 'show', 'frame', 'mount']],
    [{ ready: false }, [true], ['read', 'show', 'frame', 'read', 'mount']],
    [{ ready: false, configurationReviewRequired: null }, [true], ['read', 'show', 'frame', 'read', 'mount']],
    [{ ready: false }, [false, true], ['read', 'show', 'frame', 'read', 'wait', 'read', 'mount']],
  ]) {
    const events = [];
    const statuses = [first, ...later.map(ready => ({ ready }))];
    await launch(prepareConfigurationStartup, async () => ({
      getCurrentWindow: () => ({ show() { events.push('show'); } }),
      invoke: async command => {
        assert.equal(command, 'get_startup_status');
        assert.ok(statuses.length, 'unexpected status read');
        events.push('read');
        return { configurationReviewRequired: false, ...statuses.shift() };
      },
      mountApplication: () => events.push('mount'),
    }), events);
    assert.deepEqual(events, expected);
  }
});

function runtimeHarness(autoCheckUpdates) {
  const app = readFileSync(new URL('../src/renderer/App.svelte', import.meta.url), 'utf8');
  const start = app.indexOf('  async function initializeRuntime()');
  const initialize = stripTypeScriptTypes(app.slice(start, app.indexOf('  async function finishSetup(', start)));
  const calls = [];
  const network = Promise.withResolvers();
  const cleanup = Promise.withResolvers();
  const updateStore = {
    isCheckingUpdate: false,
    async checkForUpdates(manual) {
      calls.push(manual ? 'manual' : 'automatic');
      this.isCheckingUpdate = true;
      await network.promise;
      this.isCheckingUpdate = false;
    },
  };
  const controller = new Function('settingsStore', 'updateStore', 'api', 'calls', 'assert', `
    let startupStatus, startupReady = false;
    const telemetry = { init() {} }, logger = { info() {} }, currentTab = 'converter';
    async function runInAppHotkey() {}
    const playbackStore = {
      async initialize(_onProgress, hotkey) {
        assert.equal(hotkey, runInAppHotkey);
        calls.push('playback');
      },
    };
    const midiInputStore = { init: async () => calls.push('midi') };
    const loadView = async tab => calls.push(tab);
    ${initialize}
    return { initializeRuntime, ready: () => startupReady, status: () => startupStatus };
  `)({ settings: { autoCheckUpdates } }, updateStore, {
    updates: { complete() { calls.push('cleanup'); return cleanup.promise; } },
  }, calls, assert);
  return { ...controller, calls, network, cleanup };
}

test('startup waits for local update cleanup and unlocks while the release check is pending', async () => {
  const app = runtimeHarness(true);
  const starting = app.initializeRuntime();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(app.calls, ['automatic', 'playback', 'midi', 'converter', 'cleanup']);
  assert.equal(app.ready(), false);
  assert.equal(app.status(), 'startup.updates');
  app.cleanup.resolve();
  await starting;
  assert.equal(app.ready(), true);
  app.network.resolve();
});

test('disabling automatic checks still completes a resumed update at launch', async () => {
  const app = runtimeHarness(false);
  app.cleanup.resolve();
  await app.initializeRuntime();
  assert.deepEqual(app.calls, ['playback', 'midi', 'converter', 'cleanup']);
  assert.equal(app.ready(), true);
  assert.equal(app.status(), 'startup.view');
});

test('a release check that already finished does not show a pending update stage', async () => {
  const app = runtimeHarness(true);
  app.network.resolve();
  app.cleanup.resolve();
  await app.initializeRuntime();
  assert.equal(app.status(), 'startup.view');
  assert.equal(app.ready(), true);
});

function setupHarness({ failCommit = false } = {}) {
  const app = readFileSync(new URL('../src/renderer/App.svelte', import.meta.url), 'utf8');
  const start = app.indexOf('  async function finishSetup(');
  const end = app.indexOf('  // Native media sessions', start);
  const finish = stripTypeScriptTypes(app.slice(start, end));
  const calls = [];
  let readyNative;
  const native = new Promise(resolve => { readyNative = resolve; });
  const settingsStore = {
    settings: {},
    suspendHotkeys: () => calls.push('suspend'),
    refreshAutoCorrectLayouts: async () => calls.push('layouts'),
    resumeHotkeys: () => calls.push('resume'),
  };
  const controller = new Function('startRuntime', 'settingsStore', 'startupProgress', 'initializeRuntime', `
    let finishingSetup = false, startingNativeRuntime = false, showStartup = false;
    let showOnboarding = true, onboardingReady = true, startupStatus, splashEntered;
    const nativeStartupProgress = {}, libraryStore = {}, uiStore = {};
    ${finish}
    return { finishSetup, enter: () => splashEntered(),
      state: () => ({ finishingSetup, showStartup, showOnboarding, onboardingReady }) };
  `)(async () => { calls.push('native'); await native; }, settingsStore,
    { beginStartup: () => calls.push('reset'), advanceStartup: () => {} },
    async () => calls.push('player'));
  return { ...controller, calls, readyNative,
    commit: async () => { calls.push('commit'); if (failCommit) throw new Error('Scan failed'); } };
}

test('Finish waits for splash entry and native readiness before committing setup and loading the player', async () => {
  const h = setupHarness();
  const finishing = h.finishSetup(h.commit);
  assert.deepEqual(h.calls, ['reset']);
  assert.equal(h.state().showStartup, true);
  h.enter();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(h.calls, ['reset', 'native']);
  h.readyNative();
  await finishing;
  assert.deepEqual(h.calls, ['reset', 'native', 'suspend', 'layouts', 'commit', 'player', 'resume']);
  assert.equal(h.state().showOnboarding, false);
});

test('a failed setup commit returns to onboarding without loading the player', async () => {
  const h = setupHarness({ failCommit: true });
  const finishing = h.finishSetup(h.commit);
  h.enter();
  h.readyNative();
  await assert.rejects(finishing, /Scan failed/);
  assert.equal(h.calls.includes('player'), false);
  assert.deepEqual(h.state(), { finishingSetup: false, showStartup: false, showOnboarding: true, onboardingReady: true });
});

const source = stripTypeScriptTypes(readFileSync(new URL('../src/renderer/lib/backend/startupProgress.ts', import.meta.url), 'utf8'));
const { createStartupProgress } = await import(`data:text/javascript;base64,${Buffer.from(source).toString('base64')}`);

test('scoped splash animations complete startup and update transitions without handling child animations', () => {
  const component = readFileSync(new URL('../src/renderer/lib/components/Setup/StartupScreen.svelte', import.meta.url), 'utf8');
  const { css } = compile(component, { filename: 'StartupScreen.svelte', generate: 'client' });
  const names = [...css.code.matchAll(/@keyframes\s+([^\s{]+)/g)].map(match => match[1]);
  const handler = component.match(/function onFadeEnd\(event: AnimationEvent\) \{([\s\S]*?)\n  \}/)[1];
  assert.match(component, /on\(splash, 'animationend', onFadeEnd\)/);
  assert.match(css.code, /#boot-screen\.finished\s*\{\s*animation: \S+startup-out 320ms ease-in-out/);
  assert.match(css.code, /#boot-screen\.entering:not\(\.finished\)\s*\{\s*animation: \S+startup-in 320ms ease-in-out/);
  const dispatch = new Function('event', 'finished', 'entering', 'onentered', 'onfinished', handler);
  const screen = {};
  let entered = 0;
  let finished = 0;
  for (const [suffix, isFinished, isEntering] of [['startup-out', true, false], ['startup-in', false, true]]) {
    const animationName = names.find(name => name.endsWith(suffix));
    assert.ok(animationName);
    assert.notEqual(animationName, suffix, 'Exercise the actual Svelte-scoped animation name');
    dispatch({ target: screen, currentTarget: screen, animationName }, isFinished, isEntering,
      () => entered++, () => finished++);
  }
  assert.equal(entered, 1);
  assert.equal(finished, 1);
  dispatch({ target: {}, currentTarget: screen, animationName: names[0] }, true, false,
    () => entered++, () => finished++);
  assert.equal(finished, 1, 'Logo and text animations must not dismiss the screen');
});

test('one pulsing logo survives the handoff from the HTML splash to app controls', () => {
  const read = path => readFileSync(new URL('../src/renderer/' + path, import.meta.url), 'utf8');
  const html = read('index.html');
  const component = read('lib/components/Setup/StartupScreen.svelte');
  assert.equal((html + component).match(/<img\b[^>]*logo-fill\.svg/g)?.length, 1);
  assert.match(html, /#splash-logo\s*\{[^}]*animation: boot-pulse 1800ms [^;]+ infinite;/);
  assert.match(html, /prefers-reduced-motion: reduce[^{]*\{\s*#splash-logo\s*\{\s*animation: none;/);
  assert.match(html, /#boot-screen\[hidden\] \{ display: none;/);
  assert.match(component, /\{@attach node => portal\(node, splash\)\}/);
  assert.doesNotMatch(read('bootstrap.ts'), /\.decode\(|\.remove\(/);
  assert.doesNotMatch(component, /@keyframes .*pulse/);
});

function harness() {
  let now = 0;
  let nextFrame = 0;
  const frames = new Map();
  const progress = createStartupProgress({
    now: () => now,
    frame: callback => { frames.set(++nextFrame, callback); return nextFrame; },
    cancel: id => frames.delete(id),
  });
  return { progress, step(ms) {
    now += ms;
    const pending = [...frames.values()];
    frames.clear();
    for (const frame of pending) frame(now);
  } };
}

test('progress eases between milestones and never retreats on stale or repeated stages', () => {
  const { progress, step } = harness();
  progress.advance(40);
  step(30);
  assert.ok(progress.current > 10 && progress.current < 40);
  step(30);
  assert.equal(progress.current, 35);
  progress.advance(48);
  step(20);
  const beforeStaleStage = progress.current;
  progress.advance(8);
  progress.advance(48);
  step(60);
  assert.equal(progress.current, 48);
  assert.ok(progress.current > beforeStaleStage);
});

test('HTML and Svelte subscribers inherit the same in-flight value without resetting', () => {
  const { progress, step } = harness();
  const html = [];
  const svelte = [];
  const stopHtml = progress.subscribe(value => html.push(value));
  progress.advance(40);
  step(60);
  progress.subscribe(value => svelte.push(value));
  assert.equal(svelte[0], html.at(-1));
  step(30);
  assert.equal(svelte.at(-1), html.at(-1));
  stopHtml();
  progress.advance(94);
  step(220);
  assert.equal(svelte.at(-1), 94);
  progress.advance(100);
  step(40);
  assert.ok(svelte.at(-1) > 94 && svelte.at(-1) < 100);
  step(40);
  assert.equal(svelte.at(-1), 100);
  assert.ok(svelte.every((value, index) => index === 0 || value >= svelte[index - 1]));
});

test('rapid loading reports move on the next frame and settle without a long final wait', () => {
  const { progress, step } = harness();
  for (const milestone of [8, 40, 48, 62, 94, 100]) progress.advance(milestone);
  step(16);
  assert.ok(progress.current > 10 && progress.current < 100);
  step(104);
  assert.equal(progress.current, 100);
});

test('a new destination cancels the old movement without restarting the waiting period', () => {
  const { progress, step } = harness();
  const samples = [];
  progress.subscribe(value => samples.push(value));
  progress.advance(40);
  step(60);
  assert.equal(progress.current, 35);
  progress.advance(76);
  progress.advance(100);
  step(16);
  assert.ok(progress.current > 40);
  const sampleCount = samples.length;
  step(44);
  assert.equal(progress.current, 100);
  assert.equal(samples.length, sampleCount + 1);
});

test('updating starts a new bar after launch and startup continues in its reserved range', () => {
  const { progress, step } = harness();
  progress.advanceStartup(100);
  step(120);
  assert.equal(progress.current, 100);
  progress.beginUpdate();
  assert.equal(progress.current, 0);
  const samples = [];
  progress.subscribe(value => samples.push(value));
  for (const milestone of [4, 8, 35, 55, 58, 63, 70, 75]) {
    progress.advance(milestone);
    step(120);
  }
  progress.advanceStartup(2);
  step(120);
  assert.equal(progress.current, 75.5);
  progress.advanceStartup(48);
  step(120);
  assert.equal(progress.current, 87);
  progress.advanceStartup(100);
  step(120);
  assert.equal(progress.current, 100);
  assert.ok(samples.every((value, index) => index === 0 || value >= samples[index - 1]));
});

test('a restarted process restores the update bar before its first startup frame', () => {
  const { progress, step } = harness();
  progress.advance(2); // A boot frame may already be pending when IPC resolves.
  progress.resumeUpdate(75);
  const samples = [];
  progress.subscribe(value => samples.push(value));
  assert.equal(samples[0], 75);
  step(16);
  assert.equal(progress.current, 75);
  for (const stage of [8, 27, 24, 40, 48, 62, 97, 100]) {
    progress.advanceStartup(stage);
    step(120);
  }
  assert.equal(progress.current, 100);
  assert.ok(samples.every((value, index) => index === 0 || value >= samples[index - 1]));
});
