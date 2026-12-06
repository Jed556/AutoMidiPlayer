import { api } from '../backend';

export type DiscoveryImagePriority = 'high' | 'normal';

const MAX_CONCURRENT = 4;
const cache = new Map<string, Promise<string | null>>();
const resolvedCache = new Map<string, string>();
const queue: Array<() => void> = [];
let active = 0;

function cacheKey(sourceId: string, url: string) {
  return `${sourceId}\0${url.trim()}`;
}

function pumpQueue() {
  while (active < MAX_CONCURRENT && queue.length) {
    const run = queue.shift()!;
    active++;
    run();
  }
}

function schedule(task: () => Promise<string | null>, priority: DiscoveryImagePriority): Promise<string | null> {
  return new Promise((resolve) => {
    const run = () => {
      void task()
        .then(resolve)
        .finally(() => {
          active--;
          pumpQueue();
        });
    };
    if (priority === 'high') queue.unshift(run);
    else queue.push(run);
    pumpQueue();
  });
}

async function fetchWithRetry(sourceId: string, url: string): Promise<string | null> {
  for (let attempt = 0; attempt < 2; attempt++) {
    try {
      const src = await api.onlineMidi.image(sourceId, url);
      if (src) return src;
    } catch {
      // Retry once after a transient error.
    }
    if (attempt === 0) await new Promise((resolve) => setTimeout(resolve, 500));
  }
  return null;
}

export function peekDiscoveryImage(sourceId: string, url?: string | null): string | null {
  const trimmed = url?.trim();
  if (!sourceId || !trimmed) return null;
  return resolvedCache.get(cacheKey(sourceId, trimmed)) ?? null;
}

export function resolveDiscoveryImage(
  sourceId: string,
  url?: string | null,
  options?: { priority?: DiscoveryImagePriority },
): Promise<string | null> {
  const trimmed = url?.trim();
  if (!sourceId || !trimmed) return Promise.resolve(null);
  const key = cacheKey(sourceId, trimmed);
  const cached = resolvedCache.get(key);
  if (cached) return Promise.resolve(cached);

  let pending = cache.get(key);
  if (!pending) {
    pending = schedule(() => fetchWithRetry(sourceId, trimmed), options?.priority ?? 'normal')
      .then((value) => {
        if (cache.get(key) === pending) {
          if (value) {
            resolvedCache.set(key, value);
          } else {
            cache.delete(key);
          }
        }
        return value;
      });
    cache.set(key, pending);
  }
  return pending;
}

export function invalidateDiscoveryImage(sourceId: string, url?: string | null): void {
  const trimmed = url?.trim();
  if (!sourceId || !trimmed) return;
  const key = cacheKey(sourceId, trimmed);
  cache.delete(key);
  resolvedCache.delete(key);
}

export function clearDiscoveryImageCache(): void {
  cache.clear();
  resolvedCache.clear();
}

if (typeof window !== 'undefined') {
  window.addEventListener('amp:discover-cache-cleared', clearDiscoveryImageCache);
}
