import type { KeyChangeMarker } from '$shared/types/midi';
import type { OriginalTransport } from '../../state/originalTransport.svelte';
import type { playbackStore } from '../../state/playbackStore.svelte';

type Clock = 'activeSong' | 'durationSeconds' | 'currentTimeSeconds' | 'getAnimatedTime'
  | 'isPlaying' | 'isScrubbing' | 'beginScrub' | 'endScrub' | 'seek' | 'seekRevision';

/** Both roll surfaces follow one clock. Only an editable song supplies marker
 * actions and scrub audition. A preview can append notes during playback. */
export type RollSource = {
  kind: 'song';
  transport: Pick<typeof playbackStore, Clock | 'enginePlaybackSpeed' | 'activeNotes'
    | 'selectedMarkerId' | 'selectMarker' | 'toggleMarker' | 'navigateMarker'
    | 'addKeyMarker' | 'deleteKeyMarker' | 'deleteSelectedMarker'>;
  readonly fitPending: boolean;
  onFit(): void;
  audition(pitch: number): void;
  moveMarker(marker: KeyChangeMarker, timeMs: number): void;
} | {
  kind: 'preview';
  transport: Pick<OriginalTransport, Clock | 'playbackSpeed' | 'versionId'
    | 'confirmedSeconds' | 'activeTrackIds' | 'updateActiveTracks'>;
};

// Both surfaces bracket a drag with beginScrub/endScrub. Passing the player's
// seekbar options to the preview here would end the drag prematurely.
export function seekRoll(source: RollSource, seconds: number, immediate: boolean) {
  if (source.kind === 'preview') source.transport.seek(seconds);
  else void source.transport.seek(seconds, { immediate });
}
