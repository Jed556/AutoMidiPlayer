import presets from '../../../src-tauri/resources/discovery_sources.json' with { type: 'json' };
import type { DiscoverySource, MidiSourceInstallation } from '../types/onlineMidi.js';

// The native directory uses this same bundled file and marks only these presets as verified.
export const MIDI_SOURCE_PRESETS: readonly DiscoverySource[] = presets.map(source => ({
  ...source, verified: true,
}));

/** Source identity is available before the first connection check, even while offline. */
export function midiSourceDetails({ id, custom }: MidiSourceInstallation) {
  const preset = custom ? undefined : MIDI_SOURCE_PRESETS.find(source => source.id === id);
  const manifest = custom?.manifest ?? preset;
  return {
    name: manifest?.name ?? id,
    icon: manifest?.icon,
    auth: manifest?.auth,
    available: !!manifest,
    official: !!preset,
    manifestUrl: custom?.manifestUrl ?? (preset ? new URL('/manifest.json', preset.origin).href : ''),
  };
}
