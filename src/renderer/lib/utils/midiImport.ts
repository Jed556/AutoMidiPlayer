export const GUITAR_PRO_EXTENSIONS = ['gp', 'gpx', 'gp5', 'gp4', 'gp3'] as const;
export const SUPPORTED_SONG_EXTENSIONS = ['mid', 'midi', 'gp', 'gpx', 'gp5', 'gp4', 'gp3'] as const;

export const AUDIO_EXTENSIONS = ['mp3', 'wav', 'aif', 'aiff', 'flac', 'ogg', 'oga', 'aac', 'm4a', 'opus', 'webm'] as const;

export function filterAudioPaths(paths: readonly string[] | null | undefined): string[] {
  const supported: readonly string[] = AUDIO_EXTENSIONS;
  return [...new Set((paths ?? []).filter(path => typeof path === 'string')
    .map(path => path.trim())
    .filter(path => supported.includes(/\.([^.\\/]+)$/.exec(path)?.[1].toLowerCase() ?? '')))];
}

// Windows may deliver a drop through both the native and WebView listeners.
// Match across those listeners only. Consecutive intentional drops still work.
export function createDropRouter() {
  const recent = new Map<string, { origin: 'native' | 'webview'; at: number }>();
  return (paths: readonly string[] | undefined, origin: 'native' | 'webview', now = performance.now()) => {
    for (const [path, event] of recent) if (now - event.at > 1000) recent.delete(path);
    const once = (path: string) => {
      const event = recent.get(path);
      if (event && event.origin !== origin) {
        recent.delete(path);
        return false;
      }
      recent.set(path, { origin, at: now });
      return true;
    };
    return { songs: filterMidiFilePaths(paths).filter(once), audio: filterAudioPaths(paths).filter(once) };
  };
}

export function isGuitarProFilePath(path: string): boolean {
  return /\.gp(?:x|[345])?$/i.test(path.trim());
}

export function isSupportedSongFilePath(path: string): boolean {
  return /\.(?:midi?|gp(?:x|[345])?)$/i.test(path.trim());
}

export function isMidiFilePath(path: string): boolean {
  return isSupportedSongFilePath(path);
}

export function filterMidiFilePaths(paths: readonly string[] | null | undefined): string[] {
  if (!paths?.length) return [];
  const seen = new Set<string>();
  const result: string[] = [];
  for (const path of paths) {
    if (typeof path !== 'string') continue;
    const trimmed = path.trim();
    if (!trimmed || !isMidiFilePath(trimmed) || seen.has(trimmed)) continue;
    seen.add(trimmed);
    result.push(trimmed);
  }
  return result;
}

export function normalizeTargetPlaylistId(playlistId: string | null | undefined): string | null {
  if (!playlistId || playlistId === 'songs' || playlistId === 'all-songs') {
    return null;
  }
  return playlistId;
}

export function resolveDropTargetPlaylistId(options: {
  activeTab: string;
  selectedPlaylistId: string | null | undefined;
  hoveredPlaylistId?: string | null;
}): string | null {
  if (options.hoveredPlaylistId) {
    return normalizeTargetPlaylistId(options.hoveredPlaylistId);
  }
  if ((options.activeTab || '').toLowerCase() === 'songs') {
    return normalizeTargetPlaylistId(options.selectedPlaylistId);
  }
  return null;
}
