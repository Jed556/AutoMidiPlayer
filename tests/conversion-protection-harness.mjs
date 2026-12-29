import { stripTypeScriptTypes } from 'node:module';
import { readFileSync } from 'node:fs';
import { DEFAULT_APP_SETTINGS } from '../src/shared/defaults/settings.ts';

const source = stripTypeScriptTypes(readFileSync(
  new URL('../src/renderer/lib/state/conversionProtection.ts', import.meta.url), 'utf8',
)).replace(/^import .*;$/gm, '').replace(/^export /gm, '');
const factory = new Function('api', 'gameStore', 'uiStore', 'settingsStore', 'notificationCenter',
  't', 'ConversionDecision', source + '\nreturn { conversionProtection, policy };');

export function createProtection({ api = {}, gameStore = {}, uiStore = {}, settingsStore = {},
  notify = { error() {}, warning() {} } } = {}) {
  api.converter ??= { progress: async () => null };
  api.midiInput ??= { getState: async () => ({ active: false }) };
  settingsStore.settings ??= {};
  settingsStore.settings.midiTranscription ??= structuredClone(DEFAULT_APP_SETTINGS.midiTranscription);
  return factory(api, gameStore, uiStore, settingsStore, notify, key => key, () => {});
}
