import type { KeyChangeMarker, RollNote, TransposeMode } from '$shared/types/midi';
import type { StudioPreferences } from '$shared/types/settings';
import type { NoteTimingSettings } from '../../utils/noteTiming';
import type { StudioRenderTrack } from './studioNotes';

export type StudioDisplayMode = StudioPreferences['displayMode'];

export const studioTrackLayout = { height: 47, gap: 6, padding: 10 } as const;

/** Explicit timing previews apply even when the synthesizer plays raw MIDI. */
export function getDisplayTiming(mode: StudioDisplayMode, timing: NoteTimingSettings, rawSynth: boolean) {
  return mode === 'NoteModifiers' || (mode !== 'SongDefault' && !rawSynth) ? timing : undefined;
}

interface DisplaySettings {
  mode: StudioDisplayMode;
  keyOffset: number;
  transpose: TransposeMode;
  markersEnabled: boolean;
  markers: readonly KeyChangeMarker[];
  playableNotes: readonly number[];
}

const MODES = [
  [0, 2, 4, 5, 7, 9, 11], [0, 2, 3, 5, 7, 9, 10],
  [0, 1, 3, 5, 7, 8, 10], [0, 2, 4, 6, 7, 9, 11],
  [0, 2, 4, 5, 7, 9, 10], [0, 2, 3, 5, 7, 8, 10],
  [0, 1, 3, 5, 6, 8, 10],
];
const rawPitch = (note: RollNote) => note.rawNoteNumber ?? note.noteNumber ?? note.pitch!;
const clampPitch = (pitch: number) => Math.max(0, Math.min(127, pitch));

/** Match legacy Smart's instrument scale, weighted around the folded target. */
function smartCandidates(playable: readonly number[], target: number): readonly number[] {
  const histogram = Array<number>(12).fill(0);
  for (const pitch of playable) {
    histogram[pitch % 12] += 1 / (1 + Math.abs(pitch - target));
  }
  let scale = MODES[0];
  let bestScore = -Infinity;
  for (let tonic = 0; tonic < 12; tonic++) {
    for (const mode of MODES) {
      const pitches = mode.map(interval => (tonic + interval) % 12);
      const score = pitches.reduce((sum, pitch) => sum + histogram[pitch], 0);
      if (score > bestScore) {
        bestScore = score;
        scale = pitches;
      }
    }
  }
  const candidates = playable.filter(pitch => scale.includes(pitch % 12));
  return candidates.length ? candidates : playable;
}

/** Match amp-core's pitch adaptation without changing source MIDI. */
export function createDisplayPitch(settings: DisplaySettings): (note: RollNote) => number {
  if (settings.mode === 'SongDefault' || settings.mode === 'NoteModifiers') return rawPitch;

  const playable = [...new Set(settings.playableNotes)].sort((a, b) => a - b);
  const playableSet = new Set(playable);
  const min = playable[0];
  const max = playable[playable.length - 1];
  const markers = settings.mode === 'Auto' && settings.markersEnabled
    ? [...settings.markers].sort((a, b) => a.timeMs - b.timeMs) : [];
  const transposeModes: TransposeMode[] = ['Ignore', 'Smart', 'Up', 'Down'];
  const cache = new Map<string, number>();

  return note => {
    // Match amp-core's 10ms lookahead, including existing rounded markers and
    // markers dragged onto its 10ms grid.
    const timeMs = note.startMs + 10;
    let lo = 0;
    let hi = markers.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (markers[mid].timeMs <= timeMs) lo = mid + 1;
      else hi = mid;
    }
    const marker = markers[lo - 1];
    const shifted = rawPitch(note) + (marker?.keyOffset ?? settings.keyOffset);
    const transpose = marker?.transpose != null
      ? transposeModes[marker.transpose] ?? settings.transpose : settings.transpose;
    const key = `${shifted}:${transpose}`;
    const cached = cache.get(key);
    if (cached !== undefined) return cached;

    let pitch = shifted;
    if (playable.length && transpose !== 'Ignore') {
      while (pitch < min) pitch += 12;
      while (pitch > max) pitch -= 12;
      if (pitch < min) pitch = Math.abs(pitch - min) <= Math.abs(pitch - max) ? min : max;
      if (transpose === 'Smart' && !playableSet.has(pitch)) {
        const candidates = smartCandidates(playable, pitch);
        let score = Infinity;
        let best = candidates[0];
        for (const candidate of candidates) {
          const distance = Math.abs(candidate - pitch) + Math.abs(Math.floor(candidate / 12) - Math.floor(pitch / 12)) * 0.15;
          if (distance < score || (Math.abs(distance - score) < 0.000001
            && Math.abs(candidate - pitch) < Math.abs(best - pitch))) {
            score = distance;
            best = candidate;
          }
        }
        pitch = best;
      }
    }
    // Keep unmapped notes visible for editing, as in the original Studio.
    pitch = clampPitch(pitch);
    cache.set(key, pitch);
    return pitch;
  };
}

export function visiblePitchRange(
  tracks: readonly Pick<StudioRenderTrack, 'muted' | 'notes'>[],
  minPitch: number,
  maxPitch: number,
) {
  let lowest = Infinity;
  let highest = -Infinity;
  for (const track of tracks) {
    if (track.muted) continue;
    for (const note of track.notes) {
      const pitch = note.pitch ?? note.noteNumber;
      if (pitch < minPitch || pitch > maxPitch) continue;
      lowest = Math.min(lowest, pitch);
      highest = Math.max(highest, pitch);
    }
  }
  return Number.isFinite(lowest) ? { lowest, highest } : null;
}

/** Only incoming notes should move a manually positioned transcription view. */
export function addedNotesOutsideView(
  previous: readonly Pick<StudioRenderTrack, 'notes' | 'revision'>[],
  current: readonly Pick<StudioRenderTrack, 'notes' | 'revision' | 'muted'>[],
  zoomY: number, scrollY: number, height: number, minPitch = 21, maxPitch = 108,
) {
  for (const [index, track] of current.entries()) {
    const prior = previous[index];
    if (track.muted || track === prior) continue;
    // The sorted index is mutated in place and late notes can land anywhere.
    // Use the published count, falling back to the full track after skipped batches.
    const count = prior?.revision?.count ?? prior?.notes.length ?? 0;
    const delta = track.notes.length - count;
    if (delta <= 0) continue;
    const notes = track.revision?.added.length === delta ? track.revision.added : track.notes;
    for (const note of notes) {
      const pitch = note.pitch ?? note.noteNumber;
      if (pitch < minPitch || pitch > maxPitch) continue;
      const top = (maxPitch - pitch) * zoomY - scrollY;
      if (top < -0.01 || top + zoomY > height + 0.01) return true;
    }
  }
  return false;
}

/** Fit to height parameters: target zoom and vertical center in pitch units from top. */
export function calculateFitKeyHeight(
  containerH: number,
  notesRange: { lowest: number; highest: number } | null,
  minPitch = 21,
  maxPitch = 108,
) {
  let lowest = notesRange?.lowest ?? 48;
  let highest = notesRange?.highest ?? 83;
  if (!Number.isFinite(lowest) || !Number.isFinite(highest)) {
    lowest = 48;
    highest = 83;
  }
  const paddedLow = Math.max(minPitch, lowest - 3);
  const paddedHigh = Math.min(maxPitch, highest + 3);
  const targetZoom = Math.max(2, Math.min(40, containerH / (paddedHigh - paddedLow + 1)));
  const targetCenterFromTop = maxPitch - (lowest + highest) / 2 + 0.5;
  return { targetZoom, targetCenterFromTop };
}

/** Calculate clamped scrollY for a given center in pitch units from the top. */
export function calculateScrollYFromCenter(
  centerFromTop: number,
  zoomY: number,
  containerH: number,
  totalPitches = 88,
): number {
  const maxScrollY = Math.max(0, totalPitches * zoomY - containerH);
  return Math.max(0, Math.min(maxScrollY, centerFromTop * zoomY - containerH / 2));
}

/** Smoothly interpolate both zoom level and viewport center position. */
export function interpolateZoomAndCenterScroll(
  zoomFrom: number,
  zoomTo: number,
  centerFrom: number,
  centerTo: number,
  easedProgress: number,
  containerH: number,
  totalPitches = 88,
): { zoomY: number; scrollY: number } {
  const currentZoom = zoomFrom + (zoomTo - zoomFrom) * easedProgress;
  const currentCenter = centerFrom + (centerTo - centerFrom) * easedProgress;
  const currentScrollY = calculateScrollYFromCenter(currentCenter, currentZoom, containerH, totalPitches);
  return { zoomY: currentZoom, scrollY: currentScrollY };
}

