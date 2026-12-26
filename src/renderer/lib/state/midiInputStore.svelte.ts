import type { MidiInputState } from '$shared/types/midiInput';
import { api } from '../backend';
import { notificationCenter } from '../ui/notificationCenter.svelte';
import { t } from '../i18n';
import { isAccessibilityError } from '../utils/accessibility.js';
import { settingsStore } from './settingsStore.svelte.js';
import { playbackStore } from './playbackStore.svelte.js';

/** The connection belongs to the native runtime, never to a mounted view. */
export class MidiInputStore {
  state = $state<MidiInputState>({ ports: [], selectedPortId: null, connected: false,
    active: false, starting: false, listenMode: false, outputAvailable: false,
    requiresSession: false, status: 'idle', pitches: [], error: null });
  busy = $state(false);
  refreshing = $state(false);
  private unlisten?: () => void;
  private revision = 0;

  private accept = (state: MidiInputState) => {
    this.revision++;
    if (state.error && state.error !== this.state.error) {
      void this.notifyError(state.error, state.listenMode);
    }
    this.state = state;
  };

  async init() {
    if (this.unlisten) return;
    this.unlisten = api.midiInput.onStateChanged(this.accept);
    const revision = this.revision;
    try {
      const state = await api.midiInput.getState();
      if (revision === this.revision) this.accept(state);
      await this.startSelected();
    } catch (error) { this.report(error); }
  }

  private async notifyError(message: string, listenMode: boolean) {
    if (settingsStore.isMacOS && !listenMode && await isAccessibilityError(api.system, message)) {
      if (this.state.error === message) await playbackStore.handleAccessibilityFailure();
      return;
    }
    notificationCenter.error(t('instrument.midiInput'), message);
  }

  private report(error: unknown) {
    const message = error instanceof Error ? error.message : String(error);
    if (message !== this.state.error) void this.notifyError(message, this.state.listenMode);
    this.state = { ...this.state, status: 'error', error: message };
  }

  private async run(action: () => Promise<MidiInputState>) {
    if (this.busy) return;
    this.busy = true;
    try { this.accept(await action()); }
    catch (error) { this.report(error); }
    finally { this.busy = false; }
  }
  select(portId: string | null) {
    return this.run(async () => {
      const state = await api.midiInput.selectPort(portId);
      // Keep the selection visible even if opening the device fails.
      this.accept(state);
      return portId ? api.midiInput.start() : state;
    });
  }
  private startSelected() {
    if (this.state.selectedPortId && !this.state.active && !this.state.starting
      && this.state.ports.some(port => port.id === this.state.selectedPortId)) {
      return this.start();
    }
  }
  start() {
    return this.run(() => {
      // A new attempt can fail with the exact same permission message.
      if (settingsStore.isMacOS && this.state.error) this.state.error = null;
      return api.midiInput.start();
    });
  }
  stop() { return this.run(() => api.midiInput.stop()); }
  async refresh() {
    this.refreshing = true;
    try {
      await this.run(() => api.midiInput.refreshPorts());
      await this.startSelected();
    }
    finally { this.refreshing = false; }
  }
}

export const midiInputStore = new MidiInputStore();
