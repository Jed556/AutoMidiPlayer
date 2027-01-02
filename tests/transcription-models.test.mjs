import test from 'node:test';
import assert from 'node:assert/strict';
import { parse } from 'svelte/compiler';
import { render } from 'svelte/server';
import { untrack } from 'svelte';
import { Tween } from 'svelte/motion';
import { visibilityMotion } from '../src/renderer/lib/components/Icons/visibilityMotion.ts';
import { loadControl, sourceControls } from './svelte-harness.mjs';
import { enUS } from '../src/renderer/lib/i18n/locales/en-US.ts';
import { modelSize } from '../src/renderer/lib/components/Converter/presentation.ts';

function t(key, values = {}) {
  const [group, name] = key.split('.');
  return enUS[group][name].replace(/\{(\w+)\}/g, (_, k) => values[k]);
}

function model(id, name, details = {}) {
  return { entry: { id, name, bytes: 4096 }, ...details };
}

// Read rendered text nodes only. Error details also appear in aria-label attributes.
function modelListText(html) {
  const rows = [];
  function textContent(node) {
    if (node.type === 'Text') return node.data.trim();
    if (node.type !== 'RegularElement') return '';
    const text = node.fragment.nodes.map(textContent).filter(Boolean).join(' ');
    const classes = node.attributes.find(attr => attr.name === 'class')?.value[0]?.data;
    if (classes?.split(/\s+/).includes('source-tags')) rows.push(text);
    return text;
  }
  const text = parse(html, { modern: true }).fragment.nodes.map(textContent).join(' ');
  return { rows, text };
}

function settings(models, sources = [], hidden = [], artwork = {}) {
  const buttons = [], actions = [], icons = [], glyphs = [];
  const issues = [];
  const SourceIcon = loadControl('Common/Sources/SourceIcon.svelte', { FluentIcon() {} });
  const Button = loadControl('Common/Button.svelte', { FluentIcon() {} });
  const converter = {
    catalog: { choices: models, sources, icons: artwork }, orderedModels: models, canDeleteModels: true,
    visibleModels: models.filter(item => !hidden.includes(item.entry.id)), hiddenModels: new Set(hidden),
    publishedSources: new Map(sources.map(s => [s.source, s])), sourceInUse: () => false,
    changeModel: async action => actions.push(action),
    setModelVisible: async (id, visible) => actions.push({ id, visible }),
    scanModels: async manual => actions.push({ scan: manual }),
    refresh: async manual => actions.push({ refresh: manual }),
  };
  const controls = sourceControls({
    t,
    WrappingText(p, { text }) { p.push(text); },
    OverflowText(p, { text }) { p.push(text); },
    FluentIcon(_, { name }) { glyphs.push(name); },
    SourceIcon(payload, props) { icons.push(props); SourceIcon(payload, props); },
  });
  const Component = loadControl('Settings/TranscriptionModels.svelte', {
    ...controls,
    SourceTag(payload, props) {
      if (props.tone === 'error') issues.push(props);
      controls.SourceTag(payload, props);
    },
    tooltipManager: { hide: immediate => actions.push({ hideTooltip: immediate }) },
    uiStore: { showActionDialog: request => actions.push({ details: request }) },
    Button(payload, props) { buttons.push(props); Button(payload, props); },
    VisibilityIcon: loadControl('Icons/VisibilityIcon.svelte', { Tween, untrack, visibilityMotion }),
    FluentIcon() {}, onMount() {},
    OverflowText(p, { text }) { p.push(text); }, t, modelSize, converter,
    unlinkSource(source) { actions.push({ remove: source.source }); },
    deleteDownload(choice) { actions.push({ delete: choice.entry.id }); },
  });
  const html = render(Component).body;
  const eyes = buttons.filter(button => button.pressed !== undefined);
  return { html, buttons, eyes, actions, icons, glyphs, issues };
}

test('Settings identifies official models by origin and lets users show a hidden, unavailable add-on', () => {
  const file = 'local:file:medium';
  const { html, eyes, buttons, actions, icons } = settings([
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
  assert.deepEqual(eyes.map(button => button.pressed), [true, false]);
  assert.deepEqual(eyes.map(button => button.title), [
    'Hide MuScriptor Medium from Transcribe', 'Show MuScriptor Medium in Transcribe',
  ]);
  assert.match(html, /aria-pressed="true"/);
  assert.match(html, /aria-pressed="false"/);
  assert.equal((html.match(/<circle cx="12" cy="12" r="3.26"/g) ?? []).length, 2);
  assert.equal(new Set([...html.matchAll(/<mask id="([^"]+)"/g)].map(match => match[1])).size, 2);
  eyes[0].onclick();
  eyes[1].onclick();
  const retries = buttons.filter(b => b.icon === 'ArrowSync');
  retries[0].onclick();
  retries[1].onclick();
  assert.deepEqual(actions, [{ id: 'medium', visible: false }, { id: file, visible: true }, { refresh: true }, { scan: true }]);
  assert.equal(buttons.filter(b => b.icon === 'Dismiss').length, 1);
});

test('model errors share the status tags and expose full details outside the row text', () => {
  const incompatible = 'Incompatible muscriptor model catalog.';
  const http = 'Catalog update unavailable (HTTP 404).';
  const missing = 'Instruments > Keys: Missing file';
  const { html, issues, actions } = settings([
    model('medium', 'MuScriptor Medium', {
      official: { error: incompatible }, installed: { model: { bytes: 618442496 } },
    }),
    model('dettato', 'dettato', { official: { error: http }, inUse: true }),
    model('local:demo:keys', 'Keys', { local: { source: 'local:demo', error: missing } }),
  ]);
  const { rows, text } = modelListText(html);
  assert.equal(rows.length, 3);
  assert.match(rows[0], /Official.*618 MB.*Installed.*Incompatible/);
  assert.match(rows[1], /Official.*In use by a draft.*HTTP 404/);
  assert.match(rows[2], /Custom.*Unavailable/);
  assert.doesNotMatch(text, /Using the saved catalog|Missing file|Catalog update unavailable|muscriptor model catalog/);
  assert.deepEqual(issues.map(issue => issue.title), [
    `Using the saved catalog · ${incompatible}`, `Using the saved catalog · ${http}`, `Source unavailable · ${missing}`,
  ]);
  assert.ok(issues.every(issue => issue.status && issue.icon === 'ErrorCircle' && issue.actionLabel.includes(issue.title)));
  issues[1].onopen();
  assert.deepEqual(actions[0], { hideTooltip: true });
  assert.equal(actions[1].details.title, 'dettato');
  assert.equal(actions[1].details.body, issues[1].title);
});

test('Settings shares embedded artwork by source and keeps the framed fallback for unsafe or absent icons', () => {
  const url = 'https://github.com/Jed556/amp-model-muscriptor/releases/latest/download/manifest.json';
  const local = { source: 'local:demo', name: 'My model' };
  const published = { source: 'published:demo', name: 'Another model' };
  const images = {
    [url]: 'data:image/png;base64,iVBORw0KGgo=',
    [local.source]: 'data:image/jpeg;base64,/9j/',
    [published.source]: 'data:image/webp;base64,UklGRgAAAABXRUJQ',
    'local:untrusted': 'https://invalid.example/track',
    'local:unsupported': 'data:image/svg+xml;base64,PHN2Zy8+',
  };
  const { html, icons } = settings([
    model('small', 'MuScriptor Small', { official: { url } }),
    model('medium', 'MuScriptor Medium', { official: { url } }),
    model('local:demo:key', 'Local', { local }),
    model('published:demo:key', 'Hosted', { published }),
    model('local:untrusted:key', 'Custom', { local: { ...local, source: 'local:untrusted' } }),
    model('local:unsupported:key', 'SVG', { local: { ...local, source: 'local:unsupported' } }),
    model('dettato', 'dettato', { official: { url: 'https://example.org/other' } }),
  ], [{ ...published, url: 'https://studio.example/manifest.json', count: 1 }], ['medium'], images);
  assert.deepEqual([...html.matchAll(/<img [^>]*src="([^"]+)"[^>]*width="56" height="56"/g)].map(m => m[1]),
    [images[url], images[url], images[local.source], images[published.source]]);
  assert.doesNotMatch(html, /invalid\.example|svg\+xml/);
  assert.deepEqual(icons.slice(-3).map(i => i.fallback), ['Document', 'Document', 'Layer']);
});

test('model status tags show the size, checkmark and draft pencil without repeating the location', () => {
  const installed = { model: { bytes: 65536 }, managed: true };
  const { html, glyphs } = settings([
    model('medium', 'MuScriptor Medium', { installed }),
    model('dettato', 'dettato', { installed, inUse: true }),
    model('large', 'MuScriptor Large', { installed, needsWorker: true }),
  ]);
  assert.doesNotMatch(html, /On this device/);
  assert.equal((html.match(/>Installed</g) ?? []).length, 1);
  assert.match(html, /In use by a draft/);
  assert.deepEqual(glyphs.filter(name => name !== 'AddSquare24'),
    ['DocumentDatabase24', 'Checkmark', 'DocumentDatabase24', 'Edit', 'DocumentDatabase24']);
});

test('Settings offers trash only for AMP downloads and protects models used by drafts', () => {
  const installed = { model: { bytes: 65536 }, managed: true };
  const { buttons, actions } = settings([
    model('medium', 'MuScriptor Medium', { installed: { ...installed, managed: false } }),
    model('large', 'MuScriptor Large', { installed, inUse: true }),
    model('dettato', 'dettato', { installed }),
    model('small', 'MuScriptor Small'),
  ]);
  const trash = buttons.filter(button => button.icon === 'Delete');
  assert.deepEqual(trash.map(button => [button.title, !!button.disabled]), [
    ['Delete MuScriptor Large', true],
    ['Delete dettato', false],
  ]);
  trash[1].onclick();
  assert.deepEqual(actions, [{ delete: 'dettato' }]);
});

test('a source with no usable catalog still has its own error, retry and removal actions', () => {
  const empty = { source: 'published:missing', name: 'Missing', url: 'https://missing.example/manifest.json', count: 0, error: 'HTTP 404' };
  const cached = { source: 'published:cached', name: 'Saved', url: 'https://saved.example/manifest.json', count: 1, error: 'Timeout' };
  const choice = model('published:cached:keys', 'Keys', { published: { source: cached.source, name: cached.name } });
  const { html, buttons, eyes, actions, issues } = settings([choice], [empty, cached], [choice.entry.id]);
  assert.match(html, /Select an eye icon/);
  assert.deepEqual(issues.map(issue => issue.label), ['Refresh failed', 'HTTP 404']);
  assert.match(html, /Catalog unavailable · HTTP 404/);
  assert.match(html, /Using the saved catalog · Timeout/);
  assert.equal(eyes.length, 1);
  buttons.find(b => b.title === 'Retry source for Missing').onclick();
  buttons.find(b => b.title === 'Remove source for Missing').onclick();
  assert.deepEqual(actions, [
    { kind: 'refreshPublished', manual: true, source: empty.source }, { remove: empty.source },
  ]);
});

test('the Transcribe dropdown uses the visible order, excludes hidden updates and keeps both entry points', () => {
  const choices = [
    model('medium', 'Medium', { update: true }),
    model('large', 'Large', { official: { url: 'https://example.org/large' }, installed: { managed: true, model: { bytes: 1024 } } }),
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
  assert.match(dropdown.options[1].description, /Official.*Installed/);
  assert.doesNotMatch(dropdown.options[1].description, /On this device/);
  converter.visibleModels = [];
  assert.match(render(Menu, { props }).body, /class="models/);
  assert.deepEqual(dropdown.options.map(o => o.value), ['add-custom', 'manage-models', 'refresh']);
  dropdown.onchange('add-custom');
  dropdown.onchange('manage-models');
  assert.deepEqual(actions, ['dialog', 'settings']);
});
