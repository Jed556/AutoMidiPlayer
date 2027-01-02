import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';

const script = readFileSync(new URL('../src-tauri/src/discovery/verification.js', import.meta.url), 'utf8');
const cloudflare = 'https://challenges.cloudflare.com';

function landing({ origin = 'https://musescore.com', child = false } = {}) {
  const handlers = {};
  const elements = new Map();
  const document = {
    readyState: 'loading', contentType: 'text/html',
    querySelector: selector => elements.get(selector)
  };
  const window = { addEventListener(type, handler) { handlers[type] = handler; } };
  window.top = child ? {} : window;
  const install = runInNewContext('(' + script + ')', {
    window, document, location: { origin }, getComputedStyle: element => element
  });
  install('https://musescore.com', 'MuseScore');
  const message = (event, overrides = {}) => handlers.message({
    isTrusted: true, origin: cloudflare, data: { source: 'cloudflare-challenge', event }, ...overrides
  });
  return { document, elements, message, state: window.__ampVerification };
}

test('verification stays in the pinned top-level document', () => {
  assert.equal(landing({ child: true }).state, undefined);
  assert.equal(landing({ origin: 'https://musescore.com.example' }).state, undefined);
});

test('ordinary HTML and unfinished catalog pages stay hidden', () => {
  const { document, elements, state } = landing();
  elements.set('.js-page.react-container', {});
  assert.equal(state(true), 'waiting');
  document.readyState = 'interactive';
  assert.equal(state(true), 'ready');
  assert.equal(state(false), 'waiting');
  document.contentType = 'application/json';
  assert.equal(state(false), 'waiting');
  document.readyState = 'complete';
  assert.equal(state(false), 'ready');
  assert.equal(state(true), 'waiting');
});

test('a frame or an automatic check alone never opens the popup', () => {
  const { document, elements, message, state } = landing();
  document.readyState = 'complete';
  const widget = { getClientRects: () => [{}], visibility: 'visible', opacity: '1' };
  elements.set('#turnstile-wrapper', widget);
  assert.equal(state(true), 'waiting');
  message('interactiveBegin', { origin: cloudflare + '.example' });
  message('interactiveBegin', { isTrusted: false });
  message('interactiveBegin', { data: { source: 'other', event: 'interactiveBegin' } });
  message('init');
  assert.equal(state(true), 'waiting');
  widget.visibility = 'hidden';
  message('interactiveBegin');
  assert.equal(state(true), 'waiting');
  widget.visibility = 'visible';
  assert.equal(state(true), 'interactive');
  message('interactiveEnd');
  assert.equal(state(true), 'waiting');
  elements.set('.js-page.react-container', {});
  assert.equal(state(true), 'ready');
});
