import { SvelteSet } from 'svelte/reactivity';
import { api } from '../backend';
import { t } from '../i18n';
import { notificationCenter } from '../ui/notificationCenter.svelte';
import { discoveryPreviewStore } from './discoveryPreviewStore.svelte';
import { playbackStore } from './playbackStore.svelte';
import { uiStore } from './uiStore.svelte';
import type { Draft, PreviewMix, PreviewRequest } from '$shared/types/converter';

const POSITION_INTERVAL_MS = 90;

/** Independent source clock used by the player, waveform and Studio canvases. */
export class OriginalTransport {
  draft = $state.raw<Draft | null>(null);
  originalAvailable = $state(false);
  versionId = $state<string | undefined>();
  // Track levels follow the active version, then these versions in sidebar order.
  extraVersionIds = $state.raw<string[]>([]);
  // Null means a completed version or an original-only draft. Zero is a
  // meaningful boundary while the worker is preparing the first notes.
  confirmedSeconds = $state<number | null>(null);
  available = $derived(this.originalAvailable || !!this.versionId);
  midiPercent = $state(50);
  readonly effectiveMidiPercent = $derived(this.originalAvailable ? this.midiPercent : 100);
  levels = $state.raw<number[]>([]);
  private solo = $state(false);
  unseenGain = $derived(this.confirmedSeconds === null ? undefined : this.solo ? 0 : 1);
  private queuedMix?: PreviewMix;
  currentTimeSeconds = $state(0);
  playbackSpeed = $state(1);
  // A version can be selected before its MIDI is ready for playback.
  private selectedVersion?: string;
  durationSeconds = $derived((this.draft?.durationUs ?? 0) / 1e6);
  activeSong = $derived(this.draft ? { id: this.draft.id, keyMarkers: [] } : null);
  isPlaying = $state(false);
  readonly activeTrackIds = new SvelteSet<number>();
  // The canvases only animate while audio is moving. The buttons stay on
  // Pause between batches until the listener cancels playback.
  private resumeOnData = $state(false);
  readonly playRequested = $derived(this.isPlaying || this.resumeOnData);
  looping = $state(false);
  private limit = $derived(this.versionId && this.effectiveMidiPercent > 0
    ? this.confirmedSeconds : null);
  waiting = $derived(!this.isPlaying && this.needsMidi(this.currentTimeSeconds));
  isScrubbing = $state(false);
  seekRevision = $state(0);
  private clockAt = 0;
  private clockCorrection = 0;
  private previousLimit: number | null = null;
  private resume = false;
  private switching = false;
  private timer?: ReturnType<typeof setTimeout>;
  private revision = 0;
  private requests = Promise.resolve();

  // The roll already finds held notes at the interpolated playhead. Only
  // invalidate cards whose activity changed, including overlapping voices.
  updateActiveTracks(held: ReadonlySet<number>) {
    if (!this.isPlaying || this.isScrubbing || this.switching || !this.versionId) {
      this.activeTrackIds.clear();
      return;
    }
    for (const id of this.activeTrackIds) if (!held.has(id)) this.activeTrackIds.delete(id);
    for (const id of held) this.activeTrackIds.add(id);
  }

  getAnimatedTime(_dragging = false) {
    if (!this.isPlaying || !this.clockAt) return this.currentTimeSeconds;
    const elapsed = performance.now() - this.clockAt;
    const correction = this.clockCorrection * Math.max(0, 1 - elapsed / POSITION_INTERVAL_MS);
    const now = Math.min(this.durationSeconds, this.currentTimeSeconds + Math.min(160, elapsed) * this.playbackSpeed / 1000 + correction);
    return this.limit === null ? now : Math.min(now, Math.max(this.currentTimeSeconds, this.limit));
  }

  private needsMidi(position: number) {
    return this.limit !== null && this.limit < this.durationSeconds && position >= this.limit;
  }

  private waitForMidi(position: number) {
    void this.pause();
    this.currentTimeSeconds = position;
    this.resumeOnData = true;
  }

  attach(draft: Draft | null) {
    this.pause();
    this.switching = false;
    this.originalAvailable = false;
    this.versionId = undefined;
    this.extraVersionIds = [];
    this.confirmedSeconds = null;
    this.levels = [];
    this.currentTimeSeconds = 0;
    this.draft = draft;
    this.selectSpeed();
  }

  selectSpeed(versionId?: string) {
    this.selectedVersion = versionId;
    this.applySpeed(this.draft ? uiStore.transcriptionSpeed(this.draft.id, versionId) : 1);
  }

  setPlaybackSpeed(speed: number) {
    if (!this.draft || !Number.isFinite(speed) || speed < 0.1 || speed > 4) return;
    this.applySpeed(speed);
    uiStore.rememberTranscriptionSpeed(this.draft.id, this.selectedVersion, speed);
  }

  stepSpeed(step: number) {
    if (!this.draft) return;
    const next = Math.max(0.1, Math.min(4, Math.round((this.playbackSpeed + step) * 10) / 10));
    this.setPlaybackSpeed(next);
    notificationCenter.info(t('player.speedTooltip'), `${next.toFixed(1)}x`);
  }

  private applySpeed(speed: number) {
    if (speed === this.playbackSpeed) return;
    if (this.clockAt) {
      this.currentTimeSeconds = this.getAnimatedTime();
      this.clockAt = performance.now();
      this.clockCorrection = 0;
    }
    this.playbackSpeed = speed;
    if (this.isPlaying && !this.switching) this.send({ action: 'speed', speed });
  }

  // Cut the old queue before reading a different version from disk. Keep the
  // shared position fixed while loading and let a user pause cancel resumption.
  beginSwitch() {
    if (this.switching) return;
    this.switching = true;
    this.activeTrackIds.clear();
    this.extraVersionIds = [];
    if (!this.isPlaying) return;
    clearTimeout(this.timer);
    this.currentTimeSeconds = this.getAnimatedTime();
    this.clockAt = 0;
    this.revision++;
    this.queuedMix = undefined;
    this.send({ action: 'stop' });
  }

  // Switching versions changes the voices at the same source position. The
  // song transport and the studio's track settings never participate.
  useVersion(id: string | undefined, levels: number[], original: boolean, throughUs?: number, solo = false,
    extraVersionIds: string[] = []) {
    const extrasChanged = this.extraVersionIds.length !== extraVersionIds.length ||
      extraVersionIds.some((other, i) => other !== this.extraVersionIds[i]);
    const changed = this.versionId !== id || extrasChanged;
    const restart = this.isPlaying && (this.switching || changed || this.originalAvailable !== original);
    this.switching = false;
    if (restart) this.currentTimeSeconds = this.getAnimatedTime();
    this.originalAvailable = original;
    this.versionId = id;
    if (extrasChanged) this.extraVersionIds = [...extraVersionIds];
    this.solo = solo;
    this.levels = levels;
    this.confirm(throughUs);
    if (!this.available) this.pause();
    else if (restart) {
      this.clockAt = 0;
      this.start();
    }
  }

  confirm(throughUs?: number) {
    const next = throughUs === undefined ? null : throughUs / 1e6;
    // A batch can arrive before the last position reply from the previous queue.
    if (this.isPlaying && this.limit !== next) this.previousLimit ??= this.limit;
    this.confirmedSeconds = next;
    this.resumeIfReady();
  }

  private resumeIfReady() {
    if (!this.resumeOnData || this.waiting || this.switching || !this.available) return;
    if (playbackStore.isPlaying || discoveryPreviewStore.isPlaying) void this.pause();
    else this.start();
  }

  private mix(): PreviewMix {
    return { midiPercent: this.effectiveMidiPercent, levels: this.levels,
      ...(this.unseenGain !== undefined && { unseenGain: this.unseenGain }) };
  }

  setMix(midiPercent: number, levels = this.levels, solo = this.solo) {
    const position = this.getAnimatedTime();
    const oldLimit = this.limit;
    this.midiPercent = Math.min(100, Math.max(0, Math.round(midiPercent)));
    this.solo = solo;
    this.levels = levels;
    if (this.resumeOnData) return this.resumeIfReady();
    if (!this.isPlaying || this.switching || !this.versionId) return;
    // Only enabling MIDI can make an already playing position unavailable.
    // A new track's levels must not interrupt a queue that is still playing.
    if (oldLimit === null && this.needsMidi(position)) return this.waitForMidi(position);
    if (this.limit === null) this.previousLimit ??= oldLimit;
    // Replace superseded drag events while waiting on the native player.
    const pending = this.queuedMix;
    this.queuedMix = this.mix();
    if (!pending) this.send({ action: 'mix', mix: this.queuedMix });
  }

  // Serialize starts and stops so a slow seek cannot start a previous draft
  // after navigation. Drop stale queued seeks before they reach the decoder.
  private send(request: PreviewRequest) {
    const id = this.draft?.id;
    if (!id) return;
    const token = this.revision;
    this.requests = this.requests.then(async () => {
      if (token !== this.revision && request.action !== 'stop') return;
      if (request.action === 'mix') {
        request.mix = this.queuedMix ?? request.mix;
        this.queuedMix = undefined;
      }
      const status = await api.converter.preview(id, request);
      if (token !== this.revision || (request.action !== 'play' && request.action !== 'position')) return;
      const time = Math.min(this.durationSeconds, status.positionUs / 1e6);
      // The audio cursor advances in 10 ms blocks. Ease small discrepancies
      // over the next poll without delaying seeks, stops or real clock jumps.
      const correction = request.action === 'position' && status.playing ? this.getAnimatedTime() - time : 0;
      this.clockCorrection = Math.abs(correction) <= 0.03 * Math.max(1, this.playbackSpeed) ? correction : 0;
      this.currentTimeSeconds = time;
      this.isPlaying = status.playing;
      if (!status.playing) this.activeTrackIds.clear();
      this.clockAt = status.playing ? performance.now() : 0;
      if (status.playing) {
        if (this.previousLimit !== null && time > this.previousLimit) this.previousLimit = null;
        this.timer = setTimeout(() => this.send({ action: 'position' }), POSITION_INTERVAL_MS);
        return;
      }
      if (request.action !== 'position') return;
      // The final audio sample can fall a fraction of a frame before the boundary.
      const near = (end: number) => Math.abs(end - time) < 0.001;
      if (near(this.durationSeconds)) {
        this.currentTimeSeconds = this.durationSeconds;
        if (this.looping && this.durationSeconds > 0) this.start();
      } else if (time > 0 && (this.previousLimit !== null || (this.limit !== null && time >= this.limit - 0.001))) {
        if (this.limit !== null && near(this.limit)) this.currentTimeSeconds = this.limit;
        else if (this.previousLimit !== null && near(this.previousLimit)) this.currentTimeSeconds = this.previousLimit;
        this.resumeOnData = true;
        this.resumeIfReady();
      }
    }).catch((error) => {
      if (token !== this.revision) return;
      this.pause();
      notificationCenter.error(t('converter.previewError'), String(error));
    });
  }

  setVolume(volume: number) {
    if (this.isPlaying && !this.switching) this.send({ action: 'volume', volume });
  }

  private start() {
    if (!this.available || !this.draft) return;
    this.activeTrackIds.clear();
    this.previousLimit = null;
    this.resumeOnData = false;
    if (this.switching) {
      this.isPlaying = true;
      return;
    }
    if (this.currentTimeSeconds >= this.durationSeconds) this.currentTimeSeconds = 0;
    if (this.needsMidi(this.currentTimeSeconds)) return this.waitForMidi(this.currentTimeSeconds);
    clearTimeout(this.timer);
    this.revision++;
    this.queuedMix = undefined;
    this.clockAt = 0;
    this.isPlaying = true;
    this.send({ action: 'play', startUs: Math.round(this.currentTimeSeconds * 1e6), volume: playbackStore.volume, speed: this.playbackSpeed,
      ...(this.versionId && this.extraVersionIds.length && { extraVersionIds: this.extraVersionIds }),
      ...(this.versionId && { versionId: this.versionId, mix: this.mix(), midiOnly: !this.originalAvailable }) });
  }

  pause() {
    clearTimeout(this.timer);
    this.activeTrackIds.clear();
    this.currentTimeSeconds = this.getAnimatedTime();
    this.clockAt = 0;
    this.revision++;
    this.queuedMix = undefined;
    if (this.isPlaying && !this.switching) this.send({ action: 'stop' });
    this.isPlaying = this.resumeOnData = this.isScrubbing = this.resume = false;
    return this.requests;
  }

  async togglePlay() {
    if (this.playRequested) return this.pause();
    if (!this.available) return;
    const token = this.revision;
    discoveryPreviewStore.stop();
    if (playbackStore.isPlaying) await playbackStore.pause();
    if (token === this.revision) this.start();
  }

  beginScrub() {
    if (this.isScrubbing) return;
    const playing = this.playRequested;
    this.pause();
    this.resume = playing;
    this.isScrubbing = true;
  }

  seek(seconds: number, options?: { immediate?: boolean }) {
    this.seekRevision++;
    if (options?.immediate === false) this.beginScrub();
    this.currentTimeSeconds = Math.max(0, Math.min(this.durationSeconds, seconds));
    this.clockAt = 0;
    // The Studio canvases bracket a drag with beginScrub/endScrub. The
    // player seekbar instead sends immediate=false until its final event.
    if (this.isScrubbing) {
      if (options?.immediate) this.endScrub();
    } else if (this.playRequested) {
      if (this.currentTimeSeconds >= this.durationSeconds) this.pause();
      else this.start();
    }
  }

  endScrub() {
    this.isScrubbing = false;
    if (this.resume && this.currentTimeSeconds < this.durationSeconds) this.start();
    this.resume = false;
  }
}
