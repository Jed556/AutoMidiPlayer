import type { MidiFile } from '$shared/types/midi';

function normalize(text: string): string {
  return text.toLowerCase().replace(/[\s_-]+/g, ' ').trim();
}

export function createSearch(query: string) {
  const term = normalize(query);
  const matches = (text?: string | null) => !term || normalize(text ?? '').includes(term);
  const matchesSong = (song: Pick<MidiFile, 'title' | 'artist' | 'album'>) =>
    matches(song.title) || matches(song.artist) || matches(song.album);

  return { active: !!term, matches, matchesSong };
}
