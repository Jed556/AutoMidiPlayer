import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { groupLicenses, linkedModelLicenses, parseLicenseMarkdown } from '../src/shared/licenses.ts';
import { renderLicenseMarkdown } from '../scripts/license-manifest.mjs';
import { dependencies, transcriberWorkDir } from '../scripts/transcriber-package.mjs';
import { containsPrivatePath } from '../scripts/release-paths.mjs';

const markdown = readFileSync(new URL('../THIRD-PARTY-LICENSES.md', import.meta.url), 'utf8');
const entries = parseLicenseMarkdown(markdown);

test('MuScriptor and dettato weights and the native transcription stack have separate notices', () => {
  for (const size of ['Small', 'Medium', 'Large']) {
    const model = entries.find(entry => entry.name === `MuScriptor ${size} model`);
    assert.equal(model.kind, 'model');
    assert.equal(model.licenseName, 'CC BY-NC 4.0');
    assert.match(model.url, /huggingface\.co\/DamRsn\/muscriptor-gguf\/tree\/[a-f0-9]{40}$/);
    assert.match(model.notice, /Mirelo and Kyutai/);
    assert.match(model.notice, /Damien Ronssin/);
    assert.match(model.licenseText, /NonCommercial/);
    assert.ok(model.licenseText.length > 15000);
  }
  for (const name of ['muscriptor.cpp', 'ggml-static', 'ggml', 'PFFFT', 'llamafile CPU kernels']) {
    const entry = entries.find(entry => entry.name === name);
    assert.equal(entry.kind, 'resource', name);
    assert.ok(entry.licenseText.length > 200, name);
    assert.match(entry.url, /github\.com\/DamRsn\/.*[a-f0-9]{40}/);
  }
  const worker = entries.find(entry => entry.name === 'dettato.cpp');
  assert.equal(worker.kind, 'resource');
  assert.match(worker.url, /^https:\/\/github\.com\/hidude562\/dettato\.cpp\/tree\/[a-f0-9]{40}$/);
  assert.ok(worker.licenseText.includes(worker.url));
  for (const credit of ['KobiMusic', 'pocketfft', 'SciPy', 'ggml-org/ggml']) {
    assert.ok(worker.licenseText.includes(credit), credit);
  }
});

test('the desktop notices track the pinned worker sources and every Default revision', () => {
  const catalog = { models: ['muscriptor', 'dettato'].flatMap(id =>
    JSON.parse(readFileSync(new URL('../src-tauri/src/converter/models/' + id + '-manifest.json', import.meta.url))).models) };
  for (const { name, license, revision } of catalog.models) {
    const notice = entries.find(entry => entry.name === name + ' model');
    assert.ok(notice.url.endsWith('/tree/' + revision), name);
    if (name === 'dettato') {
      assert.equal(license.id, 'Apache-2.0');
      assert.equal(notice.licenseName, license.id);
      assert.equal(notice.notice, license.attribution);
      assert.equal(notice.noticeUrl, license.noticeUrl);
      assert.match(notice.licenseText, /Copyright 2026 KobiMusic/);
      assert.match(notice.licenseText, /Apache License/);
      assert.match(notice.licenseText, /END OF TERMS AND CONDITIONS/);
      assert.match(license.noticeUrl, /kobimusic\/dettato\/blob\/[a-f0-9]{40}\/NOTICE/);
      continue;
    }
    assert.equal(license.noticeUrl, notice.url.replace('/tree/', '/blob/') + '/NOTICE.md');
    assert.ok(notice.licenseText.includes(license.url));
    assert.match(notice.licenseText, /Attribution and conditions of use/);
    assert.match(notice.licenseText, /Specific conditions of use/);
    assert.match(notice.licenseText, /without having all the necessary rights/);
    assert.match(notice.licenseText, /Section 8/);
  }
  for (const [source, label] of [['engine', 'muscriptor.cpp'], ['engine', 'PFFFT'],
    ['ggml-static', 'ggml-static'], ['ggml', 'ggml'], ['ggml', 'llamafile CPU kernels']]) {
    const [repo, revision] = dependencies[source];
    const notice = entries.find(entry => entry.name === label);
    assert.ok(notice.url.startsWith('https://github.com/DamRsn/' + repo + '/'), label);
    assert.ok(notice.url.includes(revision), label);
    assert.equal(notice.version, revision.slice(0, 12), label);
  }
});

// Run against the actual pinned checkouts after building the release worker.
// A renderer-only checkout has no third-party source tree.
test('manual notices match the C++ sources used by the worker', {
  skip: process.env.AMP_VERIFY_TRANSCRIBER_NOTICES !== '1',
}, () => {
  const sources = new URL('../' + transcriberWorkDir() + '/', import.meta.url);
  const source = path => readFileSync(new URL(path, sources), 'utf8')
    .replaceAll('\r', '').trim();
  const check = (name, text) => assert.equal(entries.find(entry => entry.name === name)?.licenseText, text, name);
  check('muscriptor.cpp', source('engine/LICENSE'));
  check('ggml-static', source('ggml-static/LICENSE'));
  check('ggml', source('ggml/LICENSE'));
  const pffft = source('engine/cpp/third_party/pffft/pffft.c');
  check('PFFFT', pffft.match(/^\/\* ([\s\S]*?\n +SOFTWARE\.)\n/)?.[1]);
  const sgemm = source('ggml/src/ggml-cpu/llamafile/sgemm.cpp');
  check('llamafile CPU kernels', sgemm.match(/^(?:\/\/.*\n)*?\/\/ SOFTWARE\./)?.[0].replace(/^\/\/ ?/gm, ''));
});

test('About groups the offline AI notices in catalog order without duplicating software credits', () => {
  const [models, software] = groupLicenses(entries);
  assert.equal(models.title, 'about.aiModels');
  assert.equal(models.isModelGroup, true);
  const catalog = { models: ['muscriptor', 'dettato'].flatMap(id =>
    JSON.parse(readFileSync(new URL('../src-tauri/src/converter/models/' + id + '-manifest.json', import.meta.url))).models) };
  assert.deepEqual(models.entries.map(item => item.name), catalog.models.map(m => `${m.name} model`));
  assert.equal(software.title, 'about.openSourceLicenses');
  assert.equal(software.isModelGroup, false);
  assert.ok(software.entries.some(item => item.name === 'muscriptor.cpp'));
  for (const name of ['Vulkan-Headers', 'SPIRV-Headers']) {
    const notice = software.entries.find(item => item.name === name);
    assert.equal(notice.licenseName, 'MIT');
    assert.match(notice.licenseText, /The Khronos Group Inc/);
    assert.match(notice.licenseText, /Permission is hereby granted/);
  }
  assert.equal(new Set([...models.entries, ...software.entries]).size, entries.length);
  assert.equal(software.entries.length + models.entries.length, entries.length);
  assert.deepEqual(groupLicenses(software.entries), [software]);
});

test('the consolidated notices cover the current app stack and omit obsolete WPF libraries', () => {
  for (const name of ['svelte', '@tauri-apps/api', '@fluentui/svg-icons', 'tauri', 'midly', 'enigo', 'rustysynth', 'rodio', 'rusqlite', 'sentry', 'GeneralUser GS SoundFont', 'GenshinLyreMidiPlayer']) {
    assert.ok(entries.some(entry => entry.name === name && entry.licenseText.length > 200 && entry.url.startsWith('https://')), name);
  }
  for (const name of ['DryWetMIDI', '.NET Foundation', 'Fody', 'Stylet', 'WPF UI', 'JetBrains.Annotations']) assert.ok(!entries.some(entry => entry.name === name), name);
  for (const name of ['is-reference', 'locate-character']) {
    const entry = entries.find(entry => entry.name === name);
    assert.match(entry.licenseText, /Rich Harris/);
    assert.doesNotMatch(entry.licenseText, /<year> <copyright holders>/);
  }
  assert.equal(containsPrivatePath(markdown), false, 'License notices must omit private build paths');
});

test('shared notices preserve complete texts and distinct versions through serialization', () => {
  const text = 'MIT notice\nCopyright Example\n```\nembedded backticks\n```';
  const input = ['1.0.0', '2.0.0'].map(version => ({ name: 'example', version, licenseName: 'MIT', url: 'https://github.com/example/library', kind: 'javascript', licenseText: text }));
  const rendered = renderLicenseMarkdown(input);
  assert.equal([...rendered.matchAll(/amp-license-text:/g)].length, 1);
  assert.deepEqual(parseLicenseMarkdown(rendered), input);
  assert.deepEqual(parseLicenseMarkdown(rendered.replaceAll('\n', '\r\n')), input);
  assert.deepEqual(parseLicenseMarkdown(renderLicenseMarkdown(entries)), entries);
});

test('missing notices, unsafe links and duplicate entries are rejected', () => {
  const sample = { name: 'example', version: '1.0.0', licenseName: 'MIT', url: 'https://github.com/example/library', kind: 'javascript', licenseText: 'Full license text' };
  const rendered = renderLicenseMarkdown([sample]);
  assert.throws(() => parseLicenseMarkdown(rendered.replace(/amp-license-text:/, 'missing-text:')), /Invalid license/);
  assert.throws(() => parseLicenseMarkdown(rendered.replaceAll('https://github.com/example/library', 'javascript:alert(1)')), /Invalid license/);
  assert.throws(() => parseLicenseMarkdown(renderLicenseMarkdown([sample, sample])), /Duplicate/);
});

test('About and its dialog share the Markdown-derived library list and current app version', () => {
  const source = readFileSync(new URL('../src/renderer/lib/data/licenseData.ts', import.meta.url), 'utf8');
  assert.match(source, /THIRD-PARTY-LICENSES\.md\?raw/);
  assert.match(source, /parseLicenseMarkdown\(licenseMarkdown\)/);
  assert.match(source, /import \{ version, dependencies \} from .*package\.json/);
  assert.doesNotMatch(source, /DryWetMIDI|WPF UI|version: '7\./);
  const about = readFileSync(new URL('../src/renderer/lib/data/aboutData.ts', import.meta.url), 'utf8');
  assert.match(about, /await import\('\.\/licenseData'\)/);
});


test('cached custom model notices are listed under AI Models without duplicating a linked catalog', () => {
  const choice = {
    local: { name: 'Pitch examples' },
    entry: { name: 'Pitch', revision: 'v1', license: {
      id: 'CC0-1.0', url: 'https://example.com/terms', attribution: 'Test author',
      noticeUrl: 'https://example.com/notice',
    } },
  };
  const models = linkedModelLicenses([choice, choice, { local: choice.local, entry: { license: null } }]);
  assert.equal(models.length, 1);
  assert.equal(models[0].notice, 'Test author');
  assert.equal(models[0].url, choice.entry.license.url);
  assert.equal(models[0].noticeUrl, choice.entry.license.noticeUrl);
  assert.equal(groupLicenses(models)[0].isModelGroup, true);
});

test('published downloads and hosted services list cached attribution with local add-ons', () => {
  const entry = {
    name: 'Solo', revision: '2026.12.1',
    license: { id:'LicenseRef-Example', url:'https://example.org/license',
      attribution:'Example authors', noticeUrl:'https://example.org/notice' },
  };
  const provider = { name:'Studio', endpoint:'https://example.org/api', error:'Offline' };
  const models = linkedModelLicenses([
    { published:provider, entry },
    { published:{ ...provider, endpoint:null }, entry },
    { local:{ name:'Studio' }, entry },
    { published:{ name:'Other' }, entry:{ ...entry, license:{ ...entry.license, attribution:'Other authors' } } },
  ]);
  assert.deepEqual(models.map(item => item.name), ['Studio · Solo', 'Other · Solo']);
  assert.equal(models[0].noticeUrl, entry.license.noticeUrl);
  assert.deepEqual(groupLicenses(models).map(group => group.title), ['about.aiModels']);
});
