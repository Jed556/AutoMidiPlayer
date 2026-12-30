import type { MidiFile } from '$shared/types/midi';
import { getKeyNoteNameWithOctave } from '../../utils/musicConstants.ts';
import { formatTime } from '../../utils/formatTime.ts';

const dateFormat = new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', year: 'numeric' });

export function songKey(song: MidiFile): string {
  return getKeyNoteNameWithOctave(song.baseKey ?? song.baseKeyOffset ?? 0);
}

export function songDate(value?: string | Date): string {
  const parsed = value && new Date(value);
  return parsed && Number.isFinite(parsed.getTime()) ? dateFormat.format(parsed) : 'Oct 14, 2024';
}

export function songDuration(song: MidiFile): string {
  return formatTime(song.durationSeconds ?? (song.durationMs || 0) / 1000);
}
