import assert from 'node:assert/strict';
import test from 'node:test';
import { findSettings, optionText } from '../src/renderer/lib/components/Settings/settingsSearch.ts';
import { enUS } from '../src/renderer/lib/i18n/locales/en-US.ts';
import { zhCN } from '../src/renderer/lib/i18n/locales/zh-CN.ts';

test('settings search ranks a label ahead of a description and keeps the scope of each shortcut', () => {
  const entries = [
    { section: 'Player', label: 'Other', details: 'Use play or pause.' },
    { section: 'Hotkeys · In-app', label: 'Play / Pause', details: 'Space' },
    { section: 'Hotkeys · Global', label: 'Play / Pause', details: 'Ctrl Alt Space' },
    { section: 'Hotkeys', label: 'Hotkeys', details: 'Use a key on its own.' },
  ];
  assert.deepEqual(findSettings(entries, ' PLAY pause '), [entries[1], entries[2], entries[0]]);
  assert.deepEqual(findSettings(entries, 'in app space'), [entries[1]]);
  assert.deepEqual(findSettings(entries, 'global pause'), [entries[2]]);
  assert.deepEqual(findSettings(entries, 'hotkeys'), [entries[3]]);
  assert.deepEqual(findSettings(entries, 'unknown'), []);
  assert.deepEqual(findSettings(entries, '  '), []);
});

test('settings search includes localized hints and choices even before opening dropdowns', () => {
  for (const { converter } of [enUS, zhCN]) {
    const entries = [{
      section: converter.settings, label: converter.keepLoaded,
      details: optionText([{ label: converter.adaptive, description: converter.adaptiveHint }, { label: converter.unloadNow }]),
    }];
    assert.deepEqual(findSettings(entries, converter.adaptiveHint), entries);
    assert.deepEqual(findSettings(entries, converter.unloadNow), entries);
  }
});
