import { api } from '../backend';

const priorities = ['high', 'visible', 'normal'] as const;
export type DiscoveryImagePriority = typeof priorities[number];
type ImageResult = string | null;
interface ImageRequest {
  key: string;
  sourceId: string;
  url: string;
  promise: Promise<ImageResult>;
  resolve: (value: ImageResult) => void;
  consumers: Record<DiscoveryImagePriority, number>;
  queuedAs?: DiscoveryImagePriority;
}

const MAX_CONCURRENT = 4;
const pending = new Map<string, ImageRequest>();
const resolvedCache = new Map<string, string>();
const queues = { high: new Set<ImageRequest>(), visible: new Set<ImageRequest>(), normal: new Set<ImageRequest>() };
let active = 0;

function cacheKey(sourceId: string, url: string) {
  return `${sourceId}\0${url.trim()}`;
}

function pumpQueue() {
  while (active < MAX_CONCURRENT) {
    const priority = priorities.find(p => queues[p].size);
    if (!priority) return;
    const request = queues[priority].values().next().value!;
    queues[priority].delete(request);
    request.queuedAs = undefined;
    active++;
    void fetchWithRetry(request.sourceId, request.url).then(value => {
      if (pending.get(request.key) === request) {
        pending.delete(request.key);
        if (value) resolvedCache.set(request.key, value);
      }
      request.resolve(value);
    }).finally(() => {
      active--;
      pumpQueue();
    });
  }
}

function updateQueue(request: ImageRequest) {
  const next = priorities.find(p => request.consumers[p] > 0);
  if (next === request.queuedAs) return;
  if (request.queuedAs) queues[request.queuedAs].delete(request);
  request.queuedAs = next;
  if (next) queues[next].add(request);
  else {
    pending.delete(request.key);
    request.resolve(null);
  }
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
  options?: { priority?: DiscoveryImagePriority; signal?: AbortSignal },
): Promise<string | null> {
  const trimmed = url?.trim();
  const signal = options?.signal;
  if (!sourceId || !trimmed || signal?.aborted) return Promise.resolve(null);
  const key = cacheKey(sourceId, trimmed);
  const cached = resolvedCache.get(key);
  if (cached) return Promise.resolve(cached);

  let request = pending.get(key);
  if (request && !request.queuedAs) return request.promise;
  if (!request) {
    let resolve!: (value: ImageResult) => void;
    const promise = new Promise<ImageResult>(done => { resolve = done; });
    request = { key, sourceId, url: trimmed, promise, resolve, consumers: { high: 0, visible: 0, normal: 0 } };
    pending.set(key, request);
  }
  const job = request;
  const priority = options?.priority ?? 'normal';
  job.consumers[priority]++;
  updateQueue(job);
  if (signal) {
    const release = () => {
      if (!job.queuedAs) return;
      job.consumers[priority]--;
      updateQueue(job);
    };
    signal.addEventListener('abort', release, { once: true });
    void job.promise.then(() => signal.removeEventListener('abort', release));
  }
  pumpQueue();
  return job.promise;
}

export function invalidateDiscoveryImage(sourceId: string, url?: string | null): void {
  const trimmed = url?.trim();
  if (!sourceId || !trimmed) return;
  const key = cacheKey(sourceId, trimmed);
  const job = pending.get(key);
  if (job?.queuedAs) {
    queues[job.queuedAs].delete(job);
    job.queuedAs = undefined;
    job.resolve(null);
  }
  pending.delete(key);
  resolvedCache.delete(key);
}

export function clearDiscoveryImageCache(): void {
  for (const job of pending.values()) invalidateDiscoveryImage(job.sourceId, job.url);
  resolvedCache.clear();
}

if (typeof window !== 'undefined') {
  window.addEventListener('amp:discover-cache-cleared', clearDiscoveryImageCache);
}
