export type DiscoveryFilterField = 'artist' | 'arranger' | 'uploader';
export type SourceCompatibilityWarning = 'outdatedAddon' | 'outdatedApp';

export interface SourceConnectionCheck {
  warning: SourceCompatibilityWarning | null;
  hasHealth: boolean;
  serverError: number | null;
}

export interface SourceHealthResponse {
  httpStatus: number;
  elapsedMs: number;
  body: unknown;
  device?: unknown;
  verificationRequired?: boolean;
}

interface SourceVersions {
  templateVersion?: string;
  minAppVersion?: string;
}

export interface DiscoveryDetail {
  label: string;
  value: string;
  avatar?: string;
}

const cardTagNames = ['downloads', 'plays', 'tracks', 'views', 'likes'] as const;
export type DiscoveryCardTag = typeof cardTagNames[number];

/** Original zero-based MIDI track and channel, excluding tracks without notes. */
export interface DiscoveryTrack {
  index: number;
  name: string;
  instrumentName: string;
  channel: number;
  programId: number | null;
  noteCount: number;
}

export interface DiscoverySource extends SourceVersions {
  id: string;
  name: string;
  origin: string;
  icon?: string;
  verified: boolean;
  auth?: SourceAuthentication;
  cloudflare?: { origin: string };
  endpoints: Partial<Record<'browse' | 'search' | 'details' | 'preview' | 'download' | 'health', string>>;
}

export interface SourceAuthentication {
  cookieName: string;
  status: string;
  authorize?: string;
  exchange?: string;
}

export interface SourceAccount {
  state: 'signedOut' | 'active' | 'unverified' | 'expired' | 'restricted' | 'banned' | 'rateLimited' | 'unavailable';
  saved: boolean;
  username?: string;
}

export interface MidiSourceInstallation {
  id: string;
  enabled: boolean;
  custom?: {
    manifestUrl: string;
    manifest: SourceVersions & { id: string; name: string; protocolVersion: number; icon?: string; auth?: SourceAuthentication; endpoints: DiscoverySource['endpoints'] };
  };
}

export interface OnlineMidiItem {
  id: string;
  title: string;
  fileHash?: string;
  artwork?: string;
  tags: string[];
  /** Ordered numeric fields requested by the source for the compact card footer. */
  cardTags?: DiscoveryCardTag[];
  trackCount?: number;
  instruments: string[];
  details: DiscoveryDetail[];
  canPreview: boolean;
  canDownload: boolean;
}

export interface DiscoveryPage {
  items: OnlineMidiItem[];
  nextCursor: string | null;
  stale?: boolean;
  endpoints?: DiscoverySource['endpoints'];
}

export const discoverySorts = ['newest', 'oldest', 'likes', 'views', 'downloads', 'title'] as const;
export const defaultDiscoverySort = discoverySorts[0];
export type DiscoverySort = typeof discoverySorts[number];
type SortableSong = Pick<OnlineMidiItem, 'title' | 'details'>;

function sortMetric(item: SortableSong, sort: Exclude<DiscoverySort, 'title'>) {
  const byDate = sort === 'oldest' || sort === 'newest';
  const field = byDate ? 'uploaded' : sort;
  const raw = item.details.find(d => d.label.toLowerCase() === field)?.value.trim();
  if (!raw) return undefined;
  const value = byDate ? Date.parse(raw) : Number(raw.replaceAll(',', ''));
  return Number.isFinite(value) ? value : undefined;
}

export function availableDiscoverySorts(items: SortableSong[]) {
  return discoverySorts.filter(sort => sort === defaultDiscoverySort || sort === 'title' ||
    items.some(item => sortMetric(item, sort) !== undefined));
}

export function sortDiscoveryItems<T extends SortableSong>(items: T[], sort: DiscoverySort, locale: string): T[] {
  if (sort === 'title') {
    const collator = new Intl.Collator(locale, { numeric: true, sensitivity: 'base' });
    return [...items].sort((a, b) => collator.compare(a.title, b.title));
  }
  const direction = sort === 'oldest' ? 1 : -1;
  return items.map(item => ({ item, metric: sortMetric(item, sort) }))
    .sort((a, b) => a.metric === undefined ? Number(b.metric !== undefined)
      : b.metric === undefined ? -1 : direction * (a.metric - b.metric))
    .map(row => row.item);
}

function strings(value: unknown): string[] {
  return Array.isArray(value)
    ? [...new Set(value.filter((v): v is string => typeof v === 'string' && !!v.trim()))]
    : [];
}

export function discoveryCardStats(item: OnlineMidiItem, parsedTracks?: number) {
  return (item.cardTags ?? []).flatMap(tag => {
    const field = item.details.find(d => d.label.trim().toLowerCase() === tag);
    const raw = field?.value.trim() ?? '';
    const reported = /^(?:\d+|\d{1,3}(?:,\d{3})+)$/.test(raw) ? Number(raw.replaceAll(',', '')) : NaN;
    const count = tag === 'tracks' ? parsedTracks ?? item.trackCount ?? reported : reported;
    return Number.isSafeInteger(count) && count >= 0 ? [{ tag, count }] : [];
  });
}

export function discoveryItem(value: unknown): OnlineMidiItem {
  if (!value || typeof value !== 'object') throw Error('Invalid Discovery item');
  const v = value as Record<string, unknown>;
  if (typeof v.id !== 'string' || !v.id || typeof v.title !== 'string' || !v.title.trim())
    throw Error('Missing Discovery item identity');
  const artwork = typeof v.artwork === 'string' && v.artwork.trim() ? v.artwork.trim() : undefined;
  const hash = v.fileHash ?? v.sha256;
  const fileHash = typeof hash === 'string' && /^[\da-f]{64}$/i.test(hash) ? hash.toLowerCase() : undefined;
  const cardTags = strings(v.cardTags)
    .filter((tag): tag is DiscoveryCardTag => cardTagNames.some(name => name === tag))
    .slice(0, 2);
  const details: DiscoveryDetail[] = Array.isArray(v.details)
    ? v.details.flatMap((d) => {
        if (!d || typeof d.label !== 'string' || typeof d.value !== 'string' || !d.value.trim()) return [];
        const avatar = typeof d.avatar === 'string' && d.avatar.trim() ? d.avatar.trim() : undefined;
        return [{ label: d.label, value: d.value, ...(avatar ? { avatar } : {}) }];
      })
    : [];
  for (const [key, label, avatarKey] of [
    ['artist', 'Artist', 'artistAvatar'],
    ['arranger', 'Arranger', 'arrangerAvatar'],
    ['uploader', 'Uploader', 'uploaderAvatar'],
  ] as const) {
    const avatar = typeof v[avatarKey] === 'string' && v[avatarKey].trim() ? v[avatarKey].trim() : undefined;
    const existing = details.find((d) => d.label.toLowerCase() === key);
    if (existing) {
      if (avatar && !existing.avatar) existing.avatar = avatar;
    } else if (typeof v[key] === 'string' && v[key].trim()) {
      details.push({ label, value: v[key].trim(), ...(avatar ? { avatar } : {}) });
    }
  }
  if (typeof v.album === 'string' && v.album.trim() && !details.some(d => d.label.trim().toLowerCase() === 'album')) {
    details.push({ label: 'Album', value: v.album.trim() });
  }
  return {
    id: v.id,
    title: v.title,
    ...(fileHash ? { fileHash } : {}),
    ...(artwork ? { artwork } : {}),
    ...(v.cardTags !== undefined ? { cardTags } : {}),
    ...(typeof v.trackCount === 'number' && Number.isSafeInteger(v.trackCount) && v.trackCount >= 0
      ? { trackCount: v.trackCount } : {}),
    details,
    tags: strings(v.tags),
    instruments: strings(v.instruments),
    canPreview: v.canPreview === true,
    canDownload: v.canDownload === true,
  };
}

export function discoveryPage(value: unknown): DiscoveryPage {
  const page = value as DiscoveryPage;
  if (!Array.isArray(page?.items) || !(page.nextCursor == null || typeof page.nextCursor === 'string'))
    throw Error('Invalid Discovery page');
  return { items: page.items.map(discoveryItem), nextCursor: page.nextCursor || null };
}
