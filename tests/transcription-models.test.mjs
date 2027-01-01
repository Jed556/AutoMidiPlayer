import test from 'node:test';
import assert from 'node:assert/strict';
import { render } from 'svelte/server';
import { loadControl } from './svelte-harness.mjs';
import { enUS } from '../src/renderer/lib/i18n/locales/en-US.ts';
import { modelSize } from '../src/renderer/lib/components/Converter/presentation.ts';

function t(key, values = {}) {
  const [group, name] = key.split('.');
  return enUS[group][name].replace(/\{(\w+)\}/g, (_, k) => values[k]);
}

function model(id, name, details = {}) {
  return { entry: { id, name, bytes: 4096 }, ...details };
}

function settings(models, sources = [], hidden = []) {
  const buttons = [], switches = [], actions = [], icons = [];
  const converter = {
    catalog: { choices: models, sources }, orderedModels: models, canDeleteModels: true,
    visibleModels: models.filter(item => !hidden.includes(item.entry.id)), hiddenModels: new Set(hidden),
    publishedSources: new Map(sources.map(s => [s.source, s])), sourceInUse: () => false,
    changeModel: async action => actions.push(action),
    setModelVisible: async (id, visible) => actions.push({ id, visible }),
    scanModels: async manual => actions.push({ scan: manual }),
    refresh: async manual => actions.push({ refresh: manual }),
  };
  const Component = loadControl('Settings/TranscriptionModels.svelte', {
    OrderedSources: loadControl('Settings/OrderedSources.svelte', { onDestroy() {} }),
    Button(_, props) { buttons.push(props); }, ToggleSwitch(_, props) { switches.push(props); },
    DiscoverySourceIcon(_, props) { icons.push(props); }, FluentIcon() {}, onMount() {},
    WrappingText(p, { text }) { p.push(text); },
    OverflowText(p, { text }) { p.push(text); }, t, modelSize, converter,
    unlinkSource(source) { actions.push({ remove: source.source }); },
  });
  return { html: render(Component).body, buttons, switches, actions, icons };
}

test('Settings identifies official models by origin and lets users show a hidden, unavailable add-on', () => {
  const file = 'local:file:medium';
  const { html, switches, buttons, actions, icons } = settings([
    model('medium', 'MuScriptor Medium', { official: {
      url: 'https://github.com/Jed556/amp-model-muscriptor/releases/latest/download/manifest.json', error: 'HTTP 503',
    } }),
    model(file, 'MuScriptor Medium', { local: { source: 'local:file', name: 'Local copy', available: false, error: 'Missing file' } }),
  ], [], [file]);
  assert.deepEqual(icons.map(i => [i.framed, i.size, i.radius]), [[true, 56, 10], [true, 56, 10]]);
  assert.equal((html.match(/Official/g) ?? []).length, 1);
  assert.equal((html.match(/Custom/g) ?? []).length, 1);
  assert.match(html, /github.com\/Jed556\/amp-model-muscriptor/);
  assert.match(html, /Using the saved catalog · HTTP 503/);
  assert.match(html, /Source unavailable · Missing file/);
  assert.equal((html.match(/aria-label="Reorder /g) ?? []).length, 2);
  assert.deepEqual(switches.map(s => s.checked), [true, false]);
  switches[1].onchange(true);
  const retries = buttons.filter(b => b.icon === 'ArrowSync');
  retries[0].onclick();
  retries[1].onclick();
  assert.deepEqual(actions, [{ id: file, visible: true }, { refresh: true }, { scan: true }]);
  assert.equal(buttons.filter(b => b.icon === 'Dismiss').length, 1);
});

test('a source with no usable catalog still has its own error, retry and removal actions', () => {
  const empty = { source: 'published:missing', name: 'Missing', url: 'https://missing.example/manifest.json', count: 0, error: 'HTTP 404' };
  const cached = { source: 'published:cached', name: 'Saved', url: 'https://saved.example/manifest.json', count: 1, error: 'Timeout' };
  const choice = model('published:cached:keys', 'Keys', { published: { source: cached.source, name: cached.name } });
  const { html, buttons, switches, actions } = settings([choice], [empty, cached], [choice.entry.id]);
  assert.match(html, /Turn on a model/);
  assert.match(html, /Catalog unavailable · HTTP 404/);
  assert.match(html, /Using the saved catalog · Timeout/);
  assert.equal(switches.length, 1);
  buttons.find(b => b.title === 'Retry source for Missing').onclick();
  buttons.find(b => b.title === 'Remove source for Missing').onclick();
  assert.deepEqual(actions, [
    { kind: 'refreshPublished', manual: true, source: empty.source }, { remove: empty.source },
  ]);
});

test('the Transcribe dropdown uses the visible order, excludes hidden updates and keeps both entry points', () => {
  const choices = [
    model('medium', 'Medium', { update: true }),
    model('large', 'Large', { official: { url: 'https://example.org/large' } }),
    model('dettato', 'dettato'),
  ];
  const actions = [];
  const converter = {
    catalog: { choices }, visibleModels: [choices[2], choices[1]], selected: choices[2], selectedModel: 'dettato',
    openModelSettings: () => actions.push('settings'),
  };
  let dropdown;
  const Menu = loadControl('Converter/ModelMenu.svelte', {
    Dropdown(_, props) { dropdown = props; }, converter, t, modelSize, addCustom: () => actions.push('dialog'),
  });
  const props = { rollWidth: 600 };
  assert.match(render(Menu, { props }).body, /class="models/);
  assert.deepEqual(dropdown.options.map(o => o.value), ['dettato', 'large', 'add-custom', 'manage-models', 'refresh']);
  assert.match(dropdown.options[1].description, /Official/);
  converter.visibleModels = [];
  assert.match(render(Menu, { props }).body, /class="models/);
  assert.deepEqual(dropdown.options.map(o => o.value), ['add-custom', 'manage-models', 'refresh']);
  dropdown.onchange('add-custom');
  dropdown.onchange('manage-models');
  assert.deepEqual(actions, ['dialog', 'settings']);
});
