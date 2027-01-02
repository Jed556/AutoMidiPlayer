import type { DiscoverySource, OnlineMidiItem } from '$shared/types/onlineMidi';
import { api } from '../backend';
import { t } from '../i18n';
import { notificationCenter } from '../ui/notificationCenter.svelte';

/** Chunks queued on the WebAudio clock; extra lookahead absorbs UI and IPC stalls. */
const PREVIEW_QUEUE_DEPTH = 4;

interface ScheduledChunk {
  player: AudioBufferSourceNode;
  /** Audio-clock time the chunk starts. */
  start: number;
  /** Preview position (seconds) at the start of the chunk. */
  offset: number;
  duration: number;
  done: Promise<void>;
}

class DiscoveryPreviewStore {
  sourceId = $state('');
  sourceName = $state('');
  item = $state<OnlineMidiItem | null>(null);
  paused = $state(false);
  /** Seconds into the preview, refreshed while audio is running. */
  position = $state(0);
  /** Rendered length in seconds; 0 until the session opens. */
  duration = $state(0);

  hasPreview = $derived(!!this.item);
  isPlaying = $derived(!!this.item && !this.paused);
  credit = $derived(
    ['Artist', 'Arranger', 'Uploader']
      .map((label) => this.item?.details.find((d) => d.label === label)?.value)
      .find(Boolean) || this.sourceName
  );

  private previewRevision = 0;
  private context: AudioContext | undefined;
  private previewAbort: AbortController | undefined;
  private chunks: ScheduledChunk[] = [];
  private pendingSeek: number | null = null;
  /** Wakes the streaming loop when it is waiting on a queued chunk. */
  private wake: (() => void) | null = null;
  private frame: number | undefined;

  stop() {
    this.previewRevision++;
    this.item = null;
    this.sourceId = '';
    this.sourceName = '';
    this.paused = false;
    this.position = 0;
    this.duration = 0;
    this.pendingSeek = null;
    this.chunks = [];
    this.stopTracking();
    this.previewAbort?.abort();
    this.previewAbort = undefined;
    if (this.context) void this.context.close().catch(() => {});
    this.context = undefined;
  }

  mergeItem(sourceId: string, detail: OnlineMidiItem) {
    if (this.sourceId === sourceId && this.item?.id === detail.id) {
      this.item = detail;
    }
  }

  async togglePlayPause() {
    if (!this.item || !this.context) return;
    const audio = this.context;
    this.paused = !this.paused;
    if (this.paused) this.stopTracking();
    else this.startTracking();
    try {
      if (this.paused) await audio.suspend();
      else await audio.resume();
    } catch (e) {
      if (this.context === audio) {
        this.stop();
        notificationCenter.error(t('discover.previewTitle'), String(e));
      }
    }
  }

  /** Jump within the active preview. Rapid calls while scrubbing collapse into the latest one. */
  seek(seconds: number) {
    if (!this.item || !this.context || !Number.isFinite(seconds)) return;
    const target = Math.max(0, this.duration ? Math.min(this.duration, seconds) : seconds);
    this.pendingSeek = target;
    this.position = target;
    // Silence queued audio now; the streaming loop renders from the new position.
    for (const chunk of this.chunks) {
      try { chunk.player.stop(); } catch { /* Not started yet. */ }
    }
    this.wake?.();
  }

  private currentPosition(audio: AudioContext): number {
    const now = audio.currentTime;
    let chunk: ScheduledChunk | undefined;
    for (const candidate of this.chunks) {
      if (candidate.start <= now) chunk = candidate;
      else break;
    }
    if (!chunk) return this.position;
    return Math.min(chunk.offset + Math.min(now - chunk.start, chunk.duration), this.duration || Infinity);
  }

  private startTracking() {
    if (this.frame !== undefined || typeof requestAnimationFrame === 'undefined') return;
    const tick = () => {
      this.frame = undefined;
      const audio = this.context;
      if (!audio || this.paused || !this.item) return;
      if (this.pendingSeek === null) {
        const next = this.currentPosition(audio);
        if (Math.abs(next - this.position) >= 0.03) this.position = next;
      }
      this.frame = requestAnimationFrame(tick);
    };
    this.frame = requestAnimationFrame(tick);
  }

  private stopTracking() {
    if (this.frame !== undefined) cancelAnimationFrame(this.frame);
    this.frame = undefined;
  }

  async preview(
    source: DiscoverySource,
    item: OnlineMidiItem,
    onStarted?: (sourceId: string, item: OnlineMidiItem) => void
  ) {
    if (this.sourceId === source.id && this.item?.id === item.id && this.context) {
      await this.togglePlayPause();
      return;
    }

    this.stop();
    const request = this.previewRevision;
    this.sourceId = source.id;
    this.sourceName = source.name;
    this.item = item;
    this.paused = false;

    const controller = new AbortController();
    this.previewAbort = controller;
    let session: number | undefined;
    try {
      const audio = new AudioContext();
      this.context = audio;
      await audio.resume();
      if (controller.signal.aborted) return;
      const handle = await api.onlineMidi.openPreview(source.id, item.id);
      session = handle.session;
      if (controller.signal.aborted) return;
      this.duration = Number.isFinite(handle.duration) ? handle.duration : 0;
      this.startTracking();

      let nextTime = audio.currentTime + 0.025;
      let offset = 0;
      let started = false;
      while (!controller.signal.aborted) {
        if (this.pendingSeek !== null) {
          const target = this.pendingSeek;
          this.pendingSeek = null;
          await api.onlineMidi.seekPreview(session, target);
          if (controller.signal.aborted) break;
          // Another seek arrived while the backend was repositioning.
          if (this.pendingSeek !== null) continue;
          this.chunks = [];
          offset = target;
          nextTime = audio.currentTime + 0.025;
        }
        const pcm = await api.onlineMidi.readPreview(session);
        if (controller.signal.aborted) break;
        if (this.pendingSeek !== null) continue;
        if (!pcm.byteLength) {
          // Wait for queued audio to finish, unless the user seeks back first.
          await Promise.race([
            Promise.all(this.chunks.map((chunk) => chunk.done)),
            new Promise<void>((resolve) => { this.wake = resolve; }),
          ]);
          this.wake = null;
          if (this.pendingSeek !== null) continue;
          break;
        }
        const samples = new Float32Array(pcm);
        const buffer = audio.createBuffer(2, samples.length / 2, handle.sampleRate);
        const left = buffer.getChannelData(0);
        const right = buffer.getChannelData(1);
        for (let i = 0; i < buffer.length; i++) {
          left[i] = samples[i * 2];
          right[i] = samples[i * 2 + 1];
        }
        const player = audio.createBufferSource();
        player.buffer = buffer;
        player.connect(audio.destination);
        const done = new Promise<void>((resolve) => {
          const finish = () => {
            controller.signal.removeEventListener('abort', finish);
            player.onended = null;
            player.disconnect();
            resolve();
          };
          player.onended = finish;
          controller.signal.addEventListener('abort', finish, { once: true });
        });
        const start = nextTime < audio.currentTime ? audio.currentTime + 0.01 : nextTime;
        player.start(start);
        this.chunks.push({ player, start, offset, duration: buffer.duration, done });
        nextTime = start + buffer.duration;
        offset += buffer.duration;
        if (!started) {
          started = true;
          onStarted?.(source.id, { ...item, fileHash: item.fileHash ?? handle.fileHash, trackCount: handle.trackCount });
        }
        // Drop finished chunks, then wait while the lookahead is full.
        while (this.chunks.length > PREVIEW_QUEUE_DEPTH && this.chunks[0].start + this.chunks[0].duration <= audio.currentTime) {
          this.chunks.shift();
        }
        const pending = this.chunks.filter((chunk) => chunk.start + chunk.duration > audio.currentTime);
        if (pending.length >= PREVIEW_QUEUE_DEPTH) {
          await Promise.race([
            pending[0].done,
            new Promise<void>((resolve) => { this.wake = resolve; }),
          ]);
          this.wake = null;
        }
      }
      if (request === this.previewRevision && !controller.signal.aborted) this.stop();
    } catch (e) {
      if (request === this.previewRevision) {
        this.stop();
        notificationCenter.error(t('discover.previewTitle'), String(e));
      }
    } finally {
      if (session !== undefined) await api.onlineMidi.closePreview(session).catch(console.error);
    }
  }
}

export const discoveryPreviewStore = new DiscoveryPreviewStore();
