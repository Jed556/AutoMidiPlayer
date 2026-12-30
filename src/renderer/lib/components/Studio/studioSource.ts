import { api } from '../../backend';
import { playbackStore } from '../../state/playbackStore.svelte';
import { uiStore } from '../../state/uiStore.svelte';
import type { RollSource } from '../PianoRoll/rollSource';

export const studioSource = {
  kind: 'song',
  transport: playbackStore,
  get fitPending() {
    return uiStore.studioFitSongId === playbackStore.activeSong?.id;
  },
  onFit() {
    uiStore.studioFitSongId = null;
  },
  audition(pitch) {
    // Scrubbing must never send keystrokes to a game.
    api.games.tapNotePreview(pitch, true).catch(console.error);
  },
  moveMarker(marker, timeMs) {
    const markers = playbackStore.activeSong?.keyMarkers;
    if (!markers) return;
    marker.timeMs = timeMs;
    marker.time = timeMs / 1000;
    markers.sort((a, b) => a.timeMs - b.timeMs);
    void api.playback.setKeyMarkers(markers);
    playbackStore.scheduleAutoSaveSongSettings();
  },
} satisfies RollSource;
