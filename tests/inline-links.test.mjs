import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { compile } from 'svelte/compiler';
import * as server from 'svelte/internal/server';
import { render } from 'svelte/server';
import { ABOUT_LINKS } from '../src/renderer/lib/data/aboutData.ts';

const read = file => readFileSync(new URL(`../src/renderer/lib/${file}`, import.meta.url), 'utf8');

function component(name, imports = {}) {
  const filename = `${name}.svelte`;
  const { js } = compile(read(`components/Common/${filename}`), { filename, generate: 'server' });
  const code = js.code.replace(/^import .*;$/gm, '').replace('export default function', 'return function');
  return new Function('$', ...Object.keys(imports), code)(server, ...Object.values(imports));
}

test('empty-state links are buttons that navigate within the app', () => {
  const InlineLink = component('InlineLink');
  const actions = [];
  const libraryStore = { selectedPlaylistId: 'liked-songs' };
  const uiStore = { activeTab: 'queue', openMidiSourceSettings: test.mock.fn() };
  const ViewEmptyState = component('ViewEmptyState', {
    FluentIcon() {}, t: key => key, libraryStore, uiStore, ALL_SONGS_PLAYLIST_ID: 'songs',
    InlineLink(renderer, props) {
      actions.push(props.onclick);
      InlineLink(renderer, props);
    },
  });
  const { body } = render(ViewEmptyState, { props: { description: '{songs} / {discover} / {sources}' } });
  assert.equal(body.match(/<button type="button"/g)?.length, 3);
  assert.doesNotMatch(body, /<a\b/);
  const [songs, discover, sources] = actions;
  songs();
  assert.equal(uiStore.activeTab, 'songs');
  assert.equal(libraryStore.selectedPlaylistId, 'songs');
  discover();
  assert.equal(uiStore.activeTab, 'discover');
  sources();
  assert.equal(uiStore.openMidiSourceSettings.mock.callCount(), 1);
});

function externalClick(isTauri, openUrl, error = assert.fail) {
  const code = stripTypeScriptTypes(read('utils/openExternalLink.ts'))
    .replace(/^import .*;$/gm, '').replace('export async function', 'return async function');
  const click = new Function('isTauri', 'api', 'notificationCenter', 't', code)(
    isTauri, { settings: { openUrl } }, { error }, key => key);
  return async url => {
    const event = new Event('click', { cancelable: true });
    Object.defineProperty(event, 'currentTarget', { value: new URL(url) });
    await click(event);
    return event.defaultPrevented;
  };
}

test('About opens each external link once through the desktop browser command', async () => {
  assert.match(read('views/AboutView.svelte'), /href=\{item\.url\}\s+onclick=\{openExternalLink\}/);
  assert.match(read('components/Common/InlineLink.svelte'), /onclick=\{openExternalLink\}/);
  const calls = [];
  const click = externalClick(true, async url => calls.push(url));
  for (const name of ['Website', 'Report a bug', 'Feature request', 'Wiki']) {
    assert.ok(await click(ABOUT_LINKS.find(item => item.name === name).url));
  }
  assert.deepEqual(calls, [
    'https://jed556.github.io/AutoMidiPlayer/',
    'https://github.com/Jed556/AutoMidiPlayer/issues/new?template=bug_report.yml',
    'https://github.com/Jed556/AutoMidiPlayer/issues/new?template=feature_request.yml',
    'https://github.com/Jed556/AutoMidiPlayer/wiki',
  ]);
});

test('external links preserve browser navigation, block non-web protocols on desktop and report launch errors', async () => {
  const wiki = ABOUT_LINKS.find(item => item.name === 'Wiki').url;
  assert.equal(await externalClick(false, assert.fail)(wiki), false);
  assert.equal(await externalClick(true, assert.fail)('file:///local'), true);

  const errors = [];
  const click = externalClick(true, async () => { throw new Error('Browser unavailable'); },
    (_, message) => errors.push(message));
  assert.ok(await click(wiki));
  assert.deepEqual(errors, ['Error: Browser unavailable']);
});
