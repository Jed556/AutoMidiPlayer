import type { MidiTrack } from '$shared/types/midi';
import { formatTime } from '../../utils/formatTime.ts';
import { getKeyNoteName } from '../../utils/musicConstants.ts';

type TrackMetadata = Partial<MidiTrack> & {
  startMs?: number;
  durationMs?: number;
  timeStartRatio?: number;
  timeDurationRatio?: number;
};

export function trackSummary(width: number, drawerExpanded: boolean) {
  return {
    volume: drawerExpanded ? width >= 860 : width > 830,
    frequent: drawerExpanded ? width >= 860 : width > 710,
    duration: width > (drawerExpanded ? 630 : 610),
    blackKeys: width > (drawerExpanded ? 520 : 500),
  };
}

function noteName(pitch: number) {
  const midi = Math.max(0, Math.min(127, Math.round(pitch)));
  return getKeyNoteName(midi) + (Math.floor(midi / 12) - 1);
}

function range(start: number, end: number, total: number) {
  const left = Math.max(0, Math.min(1, start / total));
  const width = Math.max(0.015, Math.min(1 - left, (end - start) / total));
  return { startPct: +(left * 100).toFixed(2), widthPct: +(width * 100).toFixed(2) };
}

/** Prefer the parser's metadata. A track that lacks it needs at most one
 * pass over its notes, regardless of which ranges are missing. */
export function trackDetails(track: TrackMetadata, duration: number) {
  const notes = track.notes;
  let start = 0;
  let end = duration;
  let scanTime = false;
  if (track.startMs !== undefined && track.durationMs !== undefined && track.durationMs > 0) {
    start = track.startMs / 1000;
    end = (track.startMs + track.durationMs) / 1000;
  } else if (track.timeStartMs !== undefined && track.timeDurationMs !== undefined) {
    start = track.timeStartMs / 1000;
    end = (track.timeStartMs + track.timeDurationMs) / 1000;
  } else if (notes?.length) {
    scanTime = true;
    start = Infinity;
    end = -Infinity;
  } else if (track.timeStartRatio !== undefined && track.timeDurationRatio !== undefined) {
    start = track.timeStartRatio * duration;
    end = (track.timeStartRatio + track.timeDurationRatio) * duration;
  }

  let low = track.minPitch ?? track.pitchMin;
  let high = track.maxPitch ?? track.pitchMax;
  let average = track.avgPitch;
  const scanPitch = low === undefined || high === undefined;
  if (notes?.length && (scanTime || scanPitch)) {
    let minimum = Infinity, maximum = -Infinity, sum = 0;
    for (const note of notes) {
      if (scanTime) {
        const at = note.startTime ?? (note.startMs || 0) / 1000;
        const length = note.duration ?? (note.lengthMs ? note.lengthMs / 1000 : 0.25);
        start = Math.min(start, at);
        end = Math.max(end, at + length);
      }
      if (scanPitch) {
        const pitch = note.pitch ?? note.noteNumber ?? 60;
        minimum = Math.min(minimum, pitch);
        maximum = Math.max(maximum, pitch);
        sum += pitch;
      }
    }
    if (scanPitch) {
      low = minimum;
      high = maximum;
      average = Math.round(sum / notes.length);
    }
  }

  low ??= 36;
  high ??= 72;
  average ??= Math.round((low + high) / 2);
  return {
    timing: {
      ...range(start, end, duration > 0 ? duration : Math.max(1, end)),
      display: `${formatTime(start)} - ${formatTime(end)}`,
    },
    pitch: {
      ...range(low, high, 127),
      display: `${noteName(low)} - ${noteName(high)}`,
      avgDisplay: noteName(average),
    },
  };
}
