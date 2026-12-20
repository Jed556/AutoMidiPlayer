import { SvelteMap, SvelteSet } from 'svelte/reactivity';
import { api } from '../backend';
import { createHealthReader } from '../utils/sourceHealth';

// Keep verification state across navigation between Discover and Settings.
export const pendingVerification = new SvelteSet<string>();
export const localFallbacks = new SvelteSet<string>();
export const healthErrors = new SvelteMap<string, number>();
export const readHealth = createHealthReader(
  (id, interactive) => api.onlineMidi.health(id, interactive),
  (id, code, localFallback) => {
    if (localFallback) localFallbacks.add(id);
    else localFallbacks.delete(id);
    if (code == null) healthErrors.delete(id);
    else healthErrors.set(id, code);
  },
  pendingVerification,
);
