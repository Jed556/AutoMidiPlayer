import { revealEnd, revealGrowth, type Reveal } from '../../utils/noteGrowth.ts';

export type Peak = [number, number];
export type WaveView = 'original' | 'midi' | 'both';
// Each view contributes one pair of endpoints. Tweening the weights also lets
// a direct Song ↔ MIDI change interpolate without passing through a split view.
export const WAVE_BLEND = {
  original: { song: 1, midi: 0, both: 0 },
  midi: { song: 0, midi: 1, both: 0 },
  both: { song: 0, midi: 0, both: 1 },
};
export const BIN_US = 10_000;
export const TILE_BINS = 800;
export const TILE_SECONDS = BIN_US * TILE_BINS / 1e6;
export const BAR_WIDTH = 3;
export const WAVE_HEIGHT = 60;
const CENTER = WAVE_HEIGHT / 2;
const AMPLITUDE = CENTER - 4; // 1 unit at the center and 3 units of headroom.

/** Keep the gaps between strokes at a constant contrast as the viewport moves.
 * Snap the full scroll before rebasing the path, since one bar can span a
 * fractional number of device pixels. The transport keeps its exact position. */
export function waveformPosition(scrollX: number, pixelRatio: number) {
  const left = Math.round(scrollX * pixelRatio) / pixelRatio;
  const offset = Math.floor(left / BAR_WIDTH) * BAR_WIDTH;
  return { offset, shift: offset - left };
}

/** Hiding the last waveform switches to the other source so the seek area stays visible. */
export function toggleWaveform(view: WaveView, source: 'original' | 'midi'): WaveView {
  if (view !== 'both' && view !== source) return 'both';
  return source === 'original' ? 'midi' : 'original';
}

interface PeakBar {
  up: number;
  down: number;
  magnitude: number;
  sourceMs: number;
  growth?: Reveal;
}

/** Anchor the sweep to source time so panning and zooming do not restart it. */
export function visibleReveal(fromMs: number, throughMs: number, offset: number, zoom: number, width: number, at: number): Reveal | undefined {
  if (zoom <= 0 || width <= 0) return;
  const firstMs = Math.max(fromMs, offset * 1000 / zoom);
  const lastMs = Math.min(throughMs, (offset + width) * 1000 / zoom);
  if (lastMs <= firstMs) return;
  return { at, firstMs, lastMs };
}

const BIN_MS = BIN_US / 1000;
const MAX_PEAK_WAIT_MS = 1000;
type WaveTiles = ReadonlyMap<number, Peak[]>;
type Sweep = { first: number; end: number; reveal: Reveal; waiting: boolean };

/** A batch of live notes may cross a tile boundary, or several batches may
 * arrive in one tile. Keep their clocks independent of synthesis requests. */
export class WaveformReveals {
  private sweeps: Sweep[] = [];
  private cold?: Reveal;

  // A seek or toggle may cancel a request before it returns. Release the
  // corresponding notes immediately when those tiles are no longer requested.
  visible(firstTile: number, lastTile: number, now: number) {
    let released: Reveal | undefined;
    for (const sweep of this.sweeps) {
      if (!sweep.waiting || (sweep.first >= firstTile * TILE_BINS && sweep.end <= (lastTile + 1) * TILE_BINS)) continue;
      sweep.waiting = false;
      sweep.reveal.at = Math.min(sweep.reveal.at, now);
      released = sweep.reveal;
    }
    return released;
  }

  reset(now: number) {
    this.visible(0, -1, now);
    this.sweeps = [];
    this.cold = undefined;
  }

  // The roll already holds this same reveal. Synchronize only its visual
  // start, with a deadline so a stalled renderer can never hide the notes.
  pair(notes: Reveal, span: Reveal, tiles: WaveTiles) {
    const first = Math.floor(Math.round(span.firstMs * 1000) / BIN_US);
    const end = Math.ceil(Math.round(span.lastMs * 1000) / BIN_US);
    const sweep = { first, end, reveal: notes, waiting: true };
    sweep.waiting = !this.ready(sweep, tiles);
    Object.assign(notes, span);
    if (sweep.waiting) notes.at += MAX_PEAK_WAIT_MS;
    this.sweeps.push(sweep);
  }

  private ready(sweep: Sweep, tiles: WaveTiles) {
    for (let i = sweep.first; i < sweep.end;) {
      const tile = Math.floor(i / TILE_BINS);
      const end = Math.min(sweep.end, (tile + 1) * TILE_BINS);
      if ((tiles.get(tile)?.length ?? 0) < end - tile * TILE_BINS) return false;
      i = end;
    }
    return true;
  }

  update(previous: WaveTiles, next: WaveTiles, viewport: Reveal, durationMs: number) {
    const now = viewport.at;
    // A response that misses the entire note animation gets its own sweep.
    this.sweeps = this.sweeps.filter(s => revealEnd(s.reveal, durationMs) > now);
    let latest: Reveal | undefined;
    for (const sweep of this.sweeps) {
      if (!sweep.waiting || !this.ready(sweep, next)) continue;
      sweep.waiting = false;
      sweep.reveal.at = Math.min(sweep.reveal.at, now);
      latest = sweep.reveal;
    }

    // A cold load, a seek, or a silent batch has no accompanying note clock.
    // Reuse the visible sweep across tiles until its leading edge has passed.
    for (const [tile, peaks] of next) {
      const from = previous.get(tile)?.length ?? 0;
      if (peaks.length <= from) continue;
      const first = tile * TILE_BINS + from;
      const end = tile * TILE_BINS + peaks.length;
      const firstMs = Math.max(viewport.firstMs, first * BIN_MS);
      const lastMs = Math.min(viewport.lastMs, end * BIN_MS);
      if (firstMs >= lastMs || this.sweeps.some(s => s.first * BIN_MS <= firstMs && s.end * BIN_MS >= lastMs)) continue;
      if (!this.cold || firstMs < this.cold.firstMs || firstMs >= this.cold.lastMs ||
          revealGrowth(this.cold, firstMs, now, durationMs) > 0) {
        this.cold = { ...viewport, firstMs };
      }
      this.sweeps.push({ first, end, reveal: this.cold, waiting: false });
      latest = this.cold;
    }
    return latest;
  }

  at(bin: number) {
    return this.sweeps.find(s => bin >= s.first && bin < s.end)?.reveal;
  }
}

/** Sample only when the peaks or viewport change, independently of the vertical animation. */
export function peakBars(
  durationUs: number, binUs: number,
  offset: number, zoom: number, width: number, read: (index: number) => Peak | undefined,
  growth?: (index: number) => Reveal | undefined,
) {
  const bars: (PeakBar | undefined)[] = [];
  if (width <= 0 || zoom <= 0 || binUs <= 0) return bars;
  const binsPerPixel = 1e6 / (zoom * binUs);
  const end = Math.min(offset + width + BAR_WIDTH, durationUs * zoom / 1e6);
  for (let x = offset; x < end; x += BAR_WIDTH) {
    let min = 0, max = 0, first = -1;
    const limit = Math.ceil((x + BAR_WIDTH) * binsPerPixel);
    for (let i = Math.floor(x * binsPerPixel); i < limit; i++) {
      const peak = read(i);
      if (!peak) continue;
      min = Math.min(min, peak[0]);
      max = Math.max(max, peak[1]);
      if (first < 0) first = i;
    }
    if (first < 0) continue;
    // Preserve near-full-scale differences until the final SVG coordinates.
    const up = 1 + Math.min(1, max) * AMPLITUDE;
    const down = 1 + Math.min(1, -min) * AMPLITUDE;
    // Keep the column index even when a MIDI tile is still loading.
    // Leave one visible unit on each side of the split gap even in silence.
    const magnitude = Math.max(2, up, down);
    bars[(x - offset) / BAR_WIDTH] = { up, down, magnitude, sourceMs: x * 1000 / zoom, growth: growth?.(first) };
  }
  return bars;
}

/** One stroke per time column. The two halves always meet at the fixed center line. */
export function peakPath(
  songBars: readonly (PeakBar | undefined)[], midiBars: readonly (PeakBar | undefined)[],
  blend: typeof WAVE_BLEND.both,
  now = 0, durationMs = 0,
) {
  const path: string[] = [];
  const count = Math.max(songBars.length, midiBars.length);
  for (let i = 0; i < count; i++) {
    const song = songBars[i], midi = midiBars[i];
    const songScale = song?.growth ? revealGrowth(song.growth, song.sourceMs, now, durationMs) : 1;
    const midiScale = midi?.growth ? revealGrowth(midi.growth, midi.sourceMs, now, durationMs) : 1;
    const up = songScale * (blend.both * (song?.magnitude ?? 0) + blend.song * (song?.up ?? 0)) +
      midiScale * blend.midi * (midi?.up ?? 0);
    const down = midiScale * (blend.both * (midi?.magnitude ?? 0) + blend.midi * (midi?.down ?? 0)) +
      songScale * blend.song * (song?.down ?? 0);
    if (!up && !down) continue;
    path.push(`M${i * BAR_WIDTH + 1} ${Math.round((CENTER - up) * 100) / 100}V${Math.round((CENTER + down) * 100) / 100}`);
  }
  return path.join('');
}

/** Fetch only visible tiles, one at a time. A jump replaces pending work
 * immediately. Drop distant tiles instead of retaining entire MIDI renders. */
export class WaveformTiles {
  private first = 0;
  private last = -1;
  private running = false;
  private generation = 0;
  private loading?: number;
  private throughUs = 0;
  private fetch?: (tile: number) => Promise<Peak[]>;
  private tiles = new Map<number, Peak[]>();
  private stale = new Set<number>();
  private display: (tiles: ReadonlyMap<number, Peak[]>) => void;
  private fail: (error: unknown) => void;

  constructor(display: (tiles: ReadonlyMap<number, Peak[]>) => void, fail: (error: unknown) => void) {
    this.display = display;
    this.fail = fail;
  }

  source(fetch?: (tile: number) => Promise<Peak[]>) {
    this.generation++;
    this.fetch = fetch;
    // Refresh in place so a fader adjustment cannot erase and regrow the other tiles.
    this.stale.clear();
    if (fetch) for (const tile of this.tiles.keys()) this.stale.add(tile);
    if (!fetch) {
      this.tiles.clear();
      this.throughUs = 0;
      this.display(new Map());
    }
    void this.load();
  }

  // Reopen the previous partial tile, plus any earlier tiles touched by
  // late attacks. Ignore obsolete replies without cancelling unrelated work.
  advance(throughUs: number, affected: readonly [number, number][]) {
    const tileUs = BIN_US * TILE_BINS;
    const previous = this.throughUs;
    this.throughUs = throughUs;
    const stale = (tile: number) => {
      const start = tile * tileUs;
      const end = start + tileUs;
      return (throughUs < previous && end > throughUs) ||
        (throughUs > previous && start <= previous && previous < end) ||
        // ReviewSynth retains the dry voice for up to one second of release.
        affected.some(([from, to]) => from < end && to + 1_000_000 > start);
    };
    if (this.loading !== undefined && stale(this.loading)) this.generation++;
    for (const tile of this.tiles.keys()) if (stale(tile)) this.stale.add(tile);
    // Keep the old bars visible during a refresh, clipped at the new boundary.
    void this.load();
  }

  visible(first: number, last: number) {
    this.first = first;
    this.last = last;
    void this.load();
  }

  private async load() {
    if (this.running) return;
    this.running = true;
    try {
      while (this.fetch) {
        let index = this.first;
        while (index <= this.last && this.tiles.has(index) && !this.stale.has(index)) index++;
        if (index > this.last) break;
        const generation = this.generation;
        try {
          this.loading = index;
          const peaks = await this.fetch(index);
          if (generation !== this.generation || index < this.first || index > this.last) continue;
          this.tiles.set(index, peaks);
          this.stale.delete(index);
          for (const i of this.tiles.keys()) {
            if (i < this.first - 1 || i > this.last + 1) {
              this.tiles.delete(i);
              this.stale.delete(i);
            }
          }
          this.display(new Map(this.tiles));
        } catch (error) {
          if (generation !== this.generation || index < this.first || index > this.last) continue;
          this.fetch = undefined;
          this.fail(error);
        }
      }
    } finally {
      this.loading = undefined;
      this.running = false;
    }
  }
}
