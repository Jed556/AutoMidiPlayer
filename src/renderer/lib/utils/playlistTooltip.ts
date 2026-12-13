import type { MidiFile } from '$shared/types/midi';
import type { t } from '../i18n';

export function formatPlaylistTooltip(
  title: string,
  songs: readonly Pick<MidiFile, 'durationSeconds' | 'durationMs'>[],
  translate: typeof t,
): string {
  const count = songs.length < 1000 ? songs.length : `${Math.round(songs.length / 100) / 10}k`;
  const label = translate(songs.length === 1 ? 'nav.playlistSong' : 'nav.playlistSongs', { count });
  const seconds = Math.floor(songs.reduce((sum, song) =>
    sum + (song.durationSeconds ?? (song.durationMs || 0) / 1000), 0));
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor(seconds / 60) % 60;
  const pad = (value: number) => String(value).padStart(2, '0');
  const duration = `${hours ? `${hours}:${pad(minutes)}` : minutes}:${pad(seconds % 60)}`;
  return `${title}\n${label} • ${duration}`;
}
