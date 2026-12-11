import type { DiscoveryPage, DiscoverySource, OnlineMidiItem } from '$shared/types/onlineMidi';

export type DiscoverySong = OnlineMidiItem & { source: DiscoverySource; key: string };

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
  seenCursors: Set<string>;
  stale: boolean;
  error: string;
}

export function createDiscoveryFeeds(sources: DiscoverySource[], query: string): DiscoveryFeed[] {
  const endpoint = query ? 'search' : 'browse';
  return sources.filter(source => source.endpoints[endpoint]).map(source => ({
    source,
    items: [],
    cursor: null,
    seenCursors: new Set<string>(),
    stale: false,
    error: '',
  }));
}

export function appendDiscoveryPage(feed: DiscoveryFeed, page: DiscoveryPage) {
  if (page.endpoints) feed.source.endpoints = page.endpoints;
  const songs = new Map(feed.items.map(song => [song.id, song]));
  for (const item of page.items) songs.set(item.id, discoverySong(feed.source, item));
  feed.items = [...songs.values()];
  if (feed.cursor) feed.seenCursors.add(feed.cursor);
  feed.cursor = page.nextCursor && !feed.seenCursors.has(page.nextCursor) ? page.nextCursor : null;
  feed.stale ||= !!page.stale;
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
