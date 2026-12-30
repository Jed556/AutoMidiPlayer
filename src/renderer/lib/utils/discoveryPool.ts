import type { DiscoveryPage, DiscoverySource, MidiSourceInstallation, OnlineMidiItem } from '$shared/types/onlineMidi';

export type DiscoverySong = OnlineMidiItem & { source: DiscoverySource; key: string };
export type DiscoveryGroup = Pick<DiscoverySong, 'key' | 'fileHash' | 'title' | 'details'> & { variants: DiscoverySong[] };

/** Keep the first occurrence's grid position. Source priority determines the front of a card. */
export function groupDiscoverySongs(items: DiscoverySong[], sources: DiscoverySource[]): DiscoveryGroup[] {
  const priority = new Map(sources.map((source, index) => [source.id, index]));
  const groups = new Map<string, DiscoverySong[]>();
  for (const item of items) {
    const key = item.fileHash || item.key;
    const variants = groups.get(key);
    if (!variants) groups.set(key, [item]);
    else if (!variants.some(entry => entry.source.id === item.source.id)) variants.push(item);
  }
  return Array.from(groups, ([key, variants]) => {
    variants.sort((a, b) => priority.get(a.source.id)! - priority.get(b.source.id)!);
    // Reading every field here would regroup the whole catalog whenever the
    // sidebar fills in one song's details. Only identity affects membership.
    const first = variants[0];
    return {
      key, variants, fileHash: first.fileHash,
      get title() { return first.title; },
      get details() { return first.details; },
    };
  });
}

export function discoveryKey(sourceId: string, itemId: string) {
  return JSON.stringify([sourceId, itemId]);
}

export function discoverySong<T extends OnlineMidiItem>(source: DiscoverySource, item: T) {
  return { ...item, source, key: discoveryKey(source.id, item.id) };
}

export interface DiscoveryFeed {
  source: DiscoverySource;
  items: DiscoverySong[];
  cursor: string | null;
  pages: Map<string | null, { items: DiscoverySong[]; stale: boolean }>;
  stale: boolean;
  error: string;
}

export function countSourcesNeedingAttention(
  installed: MidiSourceInstallation[], sources: DiscoverySource[], feeds: DiscoveryFeed[], pendingVerification: ReadonlySet<string>,
) {
  // A source without a search endpoint is still available when searching.
  const available = new Set(sources.map(source => source.id));
  const issues = new Set(feeds.filter(feed => feed.error || feed.stale).map(feed => feed.source.id));
  return installed.filter(entry => entry.enabled &&
    (!available.has(entry.id) || issues.has(entry.id) || pendingVerification.has(entry.id))).length;
}

export function createDiscoveryFeeds(sources: DiscoverySource[], query: string): DiscoveryFeed[] {
  const endpoint = query ? 'search' : 'browse';
  return sources.filter(source => source.endpoints[endpoint]).map(source => ({
    source,
    items: [],
    cursor: null,
    pages: new Map(),
    stale: false,
    error: '',
  }));
}

// A null cursor is the first page, not the absence of a retry.
export function staleDiscoveryCursor(feed: DiscoveryFeed) {
  for (const [cursor, page] of feed.pages) if (page.stale) return cursor;
}

export function appendDiscoveryPage(feed: DiscoveryFeed, page: DiscoveryPage, cursor = feed.cursor) {
  if (page.endpoints) feed.source.endpoints = page.endpoints;
  // Replacing a cached page in place retains later pages and their pagination cursor.
  if (page.stale && feed.pages.get(cursor)?.stale) return;
  feed.pages.set(cursor, { items: page.items.map(item => discoverySong(feed.source, item)), stale: !!page.stale });
  const songs = new Map<string, DiscoverySong>();
  let last: string | null = null;
  for (const [key, loaded] of feed.pages) {
    last = key;
    for (const song of loaded.items) songs.set(song.id, song);
  }
  feed.items = [...songs.values()];
  if (cursor === last) feed.cursor = page.nextCursor && !feed.pages.has(page.nextCursor) ? page.nextCursor : null;
  feed.stale = staleDiscoveryCursor(feed) !== undefined;
}

/** Keep each catalog's order while giving every source a place in the first rows. */
export function interleaveSources<T>(groups: T[][]): T[] {
  const result: T[] = [];
  const longest = groups.reduce((max, group) => Math.max(max, group.length), 0);
  for (let index = 0; index < longest; index++) {
    for (const group of groups) {
      if (index < group.length) result.push(group[index]);
    }
  }
  return result;
}
