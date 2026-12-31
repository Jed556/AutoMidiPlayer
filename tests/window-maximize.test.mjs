import test from 'node:test';
import assert from 'node:assert/strict';
import { createMaximizeControl } from '../src/renderer/lib/backend/windowMaximize.ts';

test('the title bar reads the initial state once and follows system maximize and restore notifications', async () => {
  let notify, reads = 0;
  const icons = [];
  const control = createMaximizeControl({
    isMaximized: async () => { reads++; return false; },
    maximize: async () => true,
    onMaximizedChanged(callback) {
      notify = callback;
      return () => { notify = undefined; };
    },
  }, value => icons.push(value));
  const stop = control.mount();
  await Promise.resolve();
  notify(true);
  notify(false);
  await control.toggle();
  stop();
  assert.equal(reads, 1);
  assert.deepEqual(icons, [false, true, false, true]);
  assert.equal(notify, undefined);
});

test('system actions and screen changes take priority over late maximize replies', async () => {
  const initial = Promise.withResolvers();
  const toggle = Promise.withResolvers();
  let notify;
  const icons = [];
  const control = createMaximizeControl({
    isMaximized: () => initial.promise,
    maximize: () => toggle.promise,
    onMaximizedChanged(callback) { notify = callback; return () => {}; },
  }, value => icons.push(value));
  const stop = control.mount();
  notify(true);
  initial.resolve(false);
  await Promise.resolve();
  assert.deepEqual(icons, [true]);
  const changing = control.toggle();
  stop();
  toggle.resolve(false);
  await changing;
  assert.deepEqual(icons, [true]);
});
