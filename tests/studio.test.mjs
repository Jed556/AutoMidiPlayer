import test from 'node:test';
import assert from 'node:assert/strict';
import { render } from 'svelte/server';
import { loadControl } from './svelte-harness.mjs';
import { enUS } from '../src/renderer/lib/i18n/locales/en-US.ts';
import { markIncoming, noteGrowth } from '../src/renderer/lib/utils/noteGrowth.ts';
import { appendedNotes, createNoteIndex } from '../src/renderer/lib/utils/noteIndex.ts';
import { PlaybackPositionGate } from '../src/renderer/lib/utils/playbackPosition.ts';
import { getNoteTextColor } from '../src/renderer/lib/utils/noteAppearance.ts';
import { TRACK_COLORS, formatSignedOffset, generateKeyOptions, getKeyNoteName } from '../src/renderer/lib/utils/musicConstants.ts';
import {
  addedNotesOutsideView,
  calculateFitKeyHeight,
  calculateScrollYFromCenter,
  KEY_WIDTH,
  limitRollZoom,
  resizeRollLayer,
  rollResizeScale,
  TimelineNoteWidth,
  visiblePitchRange,
} from '../src/renderer/lib/components/PianoRoll/rollLayout.ts';
import { createDisplayPitch, getDisplayTiming } from '../src/renderer/lib/utils/noteDisplay.ts';
import { studioTrackLayout, trackOffsets, trackRows, trackWindow } from '../src/renderer/lib/utils/trackList.ts';
import { projectNoteTiming } from '../src/renderer/lib/utils/noteTiming.ts';
import { FrameTween } from '../src/renderer/lib/utils/frameTween.ts';
import { TimelineReveal } from '../src/renderer/lib/components/PianoRoll/timelineReveal.ts';
import { PianoKeyWindow } from '../src/renderer/lib/components/PianoRoll/pianoStrikeEffects.ts';
import { PreviewFit, rememberRollView, restoreRollView } from '../src/renderer/lib/components/PianoRoll/rollViewport.ts';

test('returning to the same piano roll restores zoom and follow without overriding a new song fit', () => {
  const preview = { kind: 'preview', transport: {} };
  const studio = { kind: 'song', transport: {}, fitPending: false };
  const size = { width: 838, height: 480, windowWidth: 1230, windowHeight: 760 };
  const view = { key: 'converter:draft', size, zoomX: 78, zoomY: 17.5, locked: false, fittedVersion: 'v1' };
  const song = { key: 'studio:song', size, zoomX: 120, zoomY: 24, locked: true };
  rememberRollView(preview, view);
  rememberRollView(studio, song);
  // Reopening creates a new view component around the existing player.
  const unchanged = { resized: false, scale: { x: 1, y: 1 } };
  assert.deepEqual(restoreRollView({ ...preview }, view.key, size), { ...view, ...unchanged });
  assert.deepEqual(restoreRollView(studio, song.key, { ...size, width: 1118 }), { ...song, ...unchanged });
  assert.equal(restoreRollView(preview, 'converter:other', size), undefined);
  assert.equal(restoreRollView({ ...preview, transport: {} }, view.key, size), undefined);
  assert.equal(restoreRollView({ ...studio, fitPending: true }, song.key, size), undefined);
  const larger = { width: 1618, height: 720, windowWidth: 2010, windowHeight: 1000 };
  const restored = restoreRollView(preview, view.key, larger);
  assert.equal(restored.zoomX, view.zoomX * 2);
  assert.equal(restored.zoomY, view.zoomY * 1.5);
  assert.deepEqual(restored.scale, { x: 2, y: 1.5 });
});

test('returning to a preview waits through reloads and only checks later batches for outlying pitches', () => {
  const tracks = [{ notes: [{ pitch: 62 }, { pitch: 91 }] }];
  const first = new PreviewFit();
  assert.equal(first.update('v1', []), undefined);
  assert.equal(first.update('v1', tracks), 'fit');
  const returned = new PreviewFit(first.version);
  assert.equal(returned.update(undefined, []), undefined);
  assert.equal(returned.update('v1', [{ notes: [] }]), undefined);
  assert.equal(returned.update('v1', tracks), undefined, 'Keep the manual zoom even when some notes are off screen');
  assert.equal(returned.update('v1', tracks), undefined);
  const reloaded = [{ notes: [...tracks[0].notes] }];
  assert.equal(returned.update('v1', reloaded), tracks);
  assert.equal(addedNotesOutsideView(tracks, reloaded, 10, 390, 100), false);
  const extended = [...reloaded, { notes: [{ pitch: 101 }] }];
  assert.equal(returned.update('v1', extended), reloaded);
  assert.equal(addedNotesOutsideView(reloaded, extended, 10, 390, 100), true);
  assert.equal(returned.update('v1', reloaded), 'fit', 'Closing Combine fits the remaining tracks');
  assert.equal(returned.update('v2', reloaded), 'fit', 'A different version still gets an initial fit');
  assert.equal(returned.update(undefined, []), undefined);
  assert.equal(returned.update('v2', tracks), undefined, 'Reloading the same score keeps its zoom');
});

test('a rebuilt preview checks only unseen notes even when the time index sorts them first', () => {
  const old = { pitch: 90, startMs: 1200 };
  const previous = [{ notes: [old] }];
  const reloaded = pitch => {
    const late = { pitch, startMs: 500 };
    return [{ notes: [late, old], revision: { count: 2, added: [old, late] } }];
  };
  assert.equal(addedNotesOutsideView(previous, reloaded(65), 10, 360, 100), false);
  assert.equal(addedNotesOutsideView(previous, reloaded(101), 10, 360, 100), true);
});

test('sidebar transitions reveal more of the roll without scaling its bitmap', () => {
  const canvas = { width: 0, height: 0, style: {} };
  const ctx = { canvas, setTransform(...transform) { this.transform = transform; } };
  for (const dpr of [1, 1.25, 1.5, 1.75, 2]) {
    for (const width of [838, 973.53, 1118, 994.75, 838]) {
      resizeRollLayer(ctx, width, 441.33, dpr);
      assert.deepEqual(ctx.transform, [dpr, 0, 0, dpr, 0, 0]);
      assert.ok(canvas.width >= width * dpr && canvas.width < (width + 32) * dpr);
      assert.equal(parseFloat(canvas.style.width) % 1, 0);
      // A note in the overlapping part of both viewports stays under the same pointer.
      const x = 306 * dpr * parseFloat(canvas.style.width) / canvas.width;
      const y = 241 * dpr * parseFloat(canvas.style.height) / canvas.height;
      assert.ok(Math.abs(x - 306) < 1e-6 && Math.abs(y - 241) < 1e-6);
      assert.equal(resizeRollLayer(ctx, width, 441.33, dpr), false);
    }
  }
});

test('small viewport changes and screen scaling can reuse a roll bitmap without clearing its pixels', () => {
  const canvas = Object.freeze({ width: 1248, height: 600, style: {} });
  const ctx = { canvas, setTransform(...transform) { this.transform = transform; } };
  assert.equal(resizeRollLayer(ctx, 1230, 600, 1), false);
  assert.equal(resizeRollLayer(ctx, 1248, 600, 1), false);
  assert.equal(resizeRollLayer(ctx, 832, 400, 1.5), false);
  assert.deepEqual(canvas.style, { width: '832px', height: '400px' });
  assert.deepEqual(ctx.transform, [1.5, 0, 0, 1.5, 0, 0]);
});

test('diagonal window drags reuse roll layers on both axes without uncovering edges or stretching pixels', () => {
  for (const dpr of [1, 1.25, 1.5, 1.75, 2]) {
    const canvas = { width: 0, height: 0, style: {} };
    const ctx = { canvas, setTransform() {} };
    let resets = 0;
    for (let i = 0; i <= 256; i++) {
      const delta = Math.min(i, 256 - i);
      const w = 802.5 + delta, h = 455.25 + delta;
      if (resizeRollLayer(ctx, w, h, dpr)) resets++;
      for (const [size, side] of [[w, 'width'], [h, 'height']]) {
        assert.ok(canvas[side] >= size * dpr && canvas[side] < (size + 32) * dpr);
        assert.equal(parseFloat(canvas.style[side]) * dpr, canvas[side]);
      }
    }
    assert.ok(resets <= 17, `expected at most one reset per 32px per axis, saw ${resets}`);
  }
});

test('timeline reuses the note layer during drags and repaints at the final width or on a scale change', t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const widths = [];
  const notes = new TimelineNoteWidth(() => widths.push(notes.width));
  notes.resize(400, false);
  for (let w = 401; w <= 800; w++) {
    notes.resize(w, false);
    t.mock.timers.tick(8);
  }
  assert.deepEqual(widths, [400]);
  t.mock.timers.tick(100);
  assert.deepEqual(widths, [400, 800]);
  notes.resize(795, false);
  notes.resize(800, false);
  t.mock.timers.tick(100);
  assert.deepEqual(widths, [400, 800]);
  notes.resize(900, false);
  notes.resize(800, true);
  assert.deepEqual(widths, [400, 800, 800]);
  notes.resize(850, false);
  notes.cancel();
  t.mock.timers.tick(200);
  assert.deepEqual(widths, [400, 800, 800]);
});

test('window resizing preserves both time and pitch edges through narrow, wide and restored layouts', () => {
  let w = 838, h = 474.6875;
  let zx = 77.88, zy = 15.5, x = 97, y = 381;
  const edges = () => [x / zx, (x + w - KEY_WIDTH) / zx, y / zy, (y + h) / zy];
  const initial = edges();
  for (const [width, height] of [[1528, 768], [448, 321.5], [448, 655], [1118, 655], [838, 474.6875]]) {
    const scale = rollResizeScale(w, h, width, height);
    zx *= scale.x; x *= scale.x;
    zy *= scale.y; y *= scale.y;
    w = width; h = height;
    edges().forEach((edge, i) => assert.ok(Math.abs(edge - initial[i]) < 1e-10));
  }
  assert.deepEqual(rollResizeScale(0, 0, w, h), { x: 1, y: 1 });
  assert.deepEqual(rollResizeScale(w, h, KEY_WIDTH, 0), { x: 1, y: 1 });
});

test('a window resize keeps an in-flight zoom on the same curve and does not snap at manual limits', () => {
  const zoom = new FrameTween();
  zoom.start(200, 400, 0, 200);
  const mid = zoom.advance(100);
  zoom.rescale(1.5);
  assert.equal(zoom.advance(100).value, mid.value * 1.5);
  assert.equal(zoom.target(0), 600);
  assert.equal(zoom.advance(200).value, 600);
  assert.equal(limitRollZoom(480, 600, 20, 400), 480);
  assert.equal(limitRollZoom(750, 600, 20, 400), 600);
  assert.equal(limitRollZoom(15, 12, 20, 400), 15);
  assert.equal(limitRollZoom(1, 4, 2, 40), 2);
  assert.equal(limitRollZoom(42, 40, 2, 40), 40);
});

test('the piano roll catches taps between frames and keeps short keys visible at any playback speed', () => {
  for (const speed of [0.25, 1, 4]) {
    const keys = new PianoKeyWindow();
    const taps = [note('tap', 105 * speed, 2 * speed), note('zero', 109 * speed, 0),
      note('held', 70 * speed, 200 * speed), note('later', 320 * speed, 10)];
    const index = createNoteIndex(taps);
    function active(ms) {
      const time = ms * speed / 1000;
      keys.update(time, true, speed);
      return [...index.between(keys.from, time)]
        .filter(n => keys.active(n.startMs / 1000, n.lengthMs / 1000)).map(n => n.id);
    }
    assert.deepEqual(active(100), ['held']);
    assert.deepEqual(active(116), ['held', 'tap', 'zero']);
    assert.deepEqual(active(150), ['held', 'tap', 'zero']);
    assert.deepEqual(active(175), ['held']);
    assert.deepEqual(active(271), []);
    assert.deepEqual(active(402), ['later'], 'the next frame catches a missed attack even after a long frame');
    assert.deepEqual(active(418), [], 'no repeated hit after advancing');
    assert.equal(taps[0].lengthMs, 2 * speed);
  }
});

test('the key flash never sweeps through seeks, paused frames, clock jumps or song changes', () => {
  const keys = new PianoKeyWindow();
  keys.update(0.1, true, 1);
  keys.update(0.12, true, 1);
  assert.equal(keys.active(0.105, 0.002), true);
  keys.update(0.12, false, 1);
  assert.equal(keys.active(0.105, 0.002), false);
  assert.equal(keys.active(0.1, 0.2), true, 'still show sustained notes at a paused cursor');
  keys.update(0.13, true, 1);
  assert.equal(keys.active(0.105, 0.002), false);
  keys.reset();
  keys.update(0.18, true, 1);
  assert.equal(keys.active(0.17, 0.001), false);
  keys.update(0.08, true, 1);
  assert.equal(keys.active(0.07, 0.001), false);
  keys.update(1, true, 1);
  assert.equal(keys.active(0.99, 0.001), false);
  keys.update(1.01, true, 4);
  assert.equal(keys.active(0.99, 0.001), false, 'accelerating does not revive a past tap');
  assert.equal(keys.active(1.02, 0.1), false);
});

test('a fast timeline batch preserves the current reveal position and speed', () => {
  const reveal = new TimelineReveal();
  reveal.extend(0.1, 0.5, 0, 400);
  assert.equal(reveal.sample(0).position, 0.1);
  const mid = reveal.sample(200);
  assert.ok(Math.abs(mid.position - 0.3) < 1e-9);
  assert.ok(mid.speed > 0);
  reveal.extend(0.5, 0.9, 200, 400);
  assert.deepEqual(reveal.sample(200), mid);
  let last = mid.position;
  for (let time = 210; time < 600; time += 10) {
    if (time === 370) reveal.extend(0.15, 0.2, time, 400);
    const { position, speed } = reveal.sample(time);
    assert.ok(position >= last && position <= 0.9 && speed > 0);
    last = position;
  }
  assert.ok(last > 0.89);
  assert.equal(reveal.sample(600), undefined);
});

test('timeline reveals leave prior notes visible, reset per version and honor disabled motion', () => {
  const reveal = new TimelineReveal();
  reveal.reset(0.5);
  reveal.extend(0.15, 0.8, 0, 100);
  assert.equal(reveal.sample(0).position, 0.5);
  reveal.finish();
  assert.equal(reveal.sample(40), undefined);
  reveal.extend(0.2, 0.6, 40, 100);
  assert.equal(reveal.sample(50), undefined);
  reveal.reset();
  reveal.extend(0.01, 0.4, 60, 100);
  assert.equal(reveal.sample(60).position, 0.01);
  reveal.extend(0.4, 0.7, 80, 0);
  assert.equal(reveal.sample(80), undefined);
});

test('Studio counts visible tracks beside the shared empty-track toggle above the scrolling list', () => {
  const uiStore = { studio: { sidebarTab: 'tracks' }, showEmptyTracks: false };
  const playbackStore = { activeSong: { tracks: [{ index: 0, noteCount: 0 }, { index: 1, notes: [{}] }] } };
  const t = (key, params) => key.split('.').reduce((value, part) => value[part], enUS)
    .replace(/\{(\w+)\}/g, (_, name) => params[name]);
  let toggle;
  const EmptyTracksToggle = loadControl('Tracks/EmptyTracksToggle.svelte', {
    uiStore, t, Button(renderer, props) { toggle = props; renderer.push('toggle'); },
  });
  const Panels = loadControl('Studio/StudioPanels.svelte', {
    uiStore, playbackStore, t, EmptyTracksToggle, trackRows, studioTrackLayout,
    formatSignedOffset, generateKeyOptions, getKeyNoteName, PLAYBACK_SPEED_OPTIONS: [],
    SlidingTabs(renderer) { renderer.push('tabs'); },
    SidebarPanels(renderer, { children, value }) { children(renderer, value); },
    CustomScrollViewer(renderer) { renderer.push('list'); },
  });
  const header = () => render(Panels).body.replace(/<[^>]*>/g, ' ').trim().replace(/\s+/g, ' ');
  assert.equal(header(), 'tabs 1 track toggle list');
  toggle.onclick();
  assert.equal(header(), 'tabs 2 tracks toggle list');
  assert.equal(toggle.pressed, true);
  for (const tab of ['settings', 'markers']) {
    uiStore.studio.sidebarTab = tab;
    assert.equal(header(), 'tabs list');
  }
  uiStore.studio.sidebarTab = 'tracks';
  playbackStore.activeSong.tracks.shift();
  assert.equal(header(), 'tabs 1 track list');
  uiStore.showEmptyTracks = false;
  playbackStore.activeSong.tracks = [{ index: 0, noteCount: 0 }];
  assert.equal(header(), 'tabs 0 tracks toggle list');
  playbackStore.activeSong = null;
  assert.equal(header(), 'tabs list');
});

test('Studio sidebar mounts a bounded range without changing the full scroll height', () => {
  const count = 10000;
  const { height, gap, padding } = studioTrackLayout;
  const step = height + gap;
  const total = count * step - gap + padding;
  const rows = trackRows(Array.from({ length: count }, (_, index) => ({ index, noteCount: index % 3 })));
  const offsets = trackOffsets(rows, step, 0, [], 1);
  assert.equal(offsets.at(-1) + padding - gap, total);
  for (const viewport of [345, 595, 945]) {
    for (const top of [0, 100 * step + 9, total - viewport]) {
      const mounted = trackWindow(offsets, top, viewport, step * 4);
      const first = mounted[0], end = mounted.at(-1) + 1;
      assert.ok(mounted.length <= Math.ceil(viewport / step) + 9);
      assert.ok(first * step <= top);
      assert.ok(end === count || end * step >= top + viewport);
      if (top === total - viewport) assert.equal(end, count);
    }
  }
});

test('a deep sidebar position still renders a shorter song before scroll restoration', () => {
  const step = studioTrackLayout.height + studioTrackLayout.gap;
  const rows = trackRows([1, 0, 2].map((noteCount, index) => ({ index, noteCount })));
  const mounted = list => trackWindow(trackOffsets(list, step, 0, [], 0), 50000, 595, step * 4);
  assert.deepEqual(mounted(rows), [0, 2]);
  assert.deepEqual(mounted([]), []);
});

test('zoom never reverses or extrapolates when a frame predates the latest input', () => {
  const zoom = new FrameTween();
  zoom.start(20, 400, 110, 200);
  assert.deepEqual(zoom.advance(100), { value: 20, easedProgress: 0 });
  assert.equal(zoom.advance(210).value, 352.5);
  assert.equal(zoom.advance(310).value, 400);
  assert.equal(zoom.active, false);
  assert.equal(zoom.advance(400), null);
});

test('repeated zoom requests at a limit finish instead of perpetually restarting', () => {
  const zoom = new FrameTween();
  zoom.start(100, 400, 0, 200);
  for (let now = 10; now < 200; now += 10) {
    const current = zoom.advance(now).value;
    zoom.start(current, 400, now, 200);
  }
  assert.equal(zoom.advance(200).value, 400);
  assert.equal(zoom.active, false);
});

test('rapid zoom reversals settle at the latest target and cancellation discards it', () => {
  const zoom = new FrameTween();
  let current = 100;
  for (let now = 0; now < 1000; now += 5) {
    const target = now % 100 < 50 ? 400 : 20;
    zoom.start(current, target, now, 200);
    const previous = current;
    current = zoom.advance(now + 5).value;
    assert.ok(current >= Math.min(previous, target) && current <= Math.max(previous, target));
    assert.equal(zoom.target(current), target);
  }
  assert.equal(zoom.advance(1200).value, 20);
  zoom.start(20, 100, 1300, 200);
  zoom.cancel();
  assert.equal(zoom.advance(1600), null);
  assert.equal(zoom.target(35), 35, 'A canceled target must not accumulate into the next wheel step');
  zoom.start(35, 50, 1700, 0);
  assert.equal(zoom.advance(1700).value, 50);
});

test('fit can animate the vertical center without changing the zoom value', () => {
  const zoom = new FrameTween();
  zoom.start(12, 12, 100, 200);
  const mid = zoom.advance(200);
  assert.equal(mid.value, 12);
  assert.ok(mid.easedProgress > 0 && mid.easedProgress < 1);
  assert.equal(zoom.advance(300).easedProgress, 1);
});

test('Studio projects threshold taps while retaining original duration for the tooltip', () => {
  const settings = { holdNotes: true, thresholdMs: 100, tapMs: 20, speed: 1 };
  const short = note('short', 0, 100);
  const tap = projectNoteTiming(short, settings);
  assert.equal(tap.duration, 0.02);
  assert.equal(tap.lengthMs, 20);
  assert.equal(tap.rawDuration, 0.1);
  assert.equal(tap.tapDurationMs, 20);
  assert.equal(short.lengthMs, 100);
  const held = note('held', 0, 330);
  assert.equal(projectNoteTiming(held, settings), held);
  const converted = projectNoteTiming(held, { ...settings, thresholdMs: 500 });
  assert.equal(converted.rawDuration, 0.33);
  assert.equal(converted.tapDurationMs, 20);
  assert.equal([...createNoteIndex([converted]).between(0.1, 0.2)].length, 0);
});

test('Studio thresholds round to nearest millisecond after applying playback speed', () => {
  const settings = { holdNotes: true, thresholdMs: 460, tapMs: 20, speed: 1 };
  for (const [lengthMs, speed, isTap] of [
    [460, 1, true], [460.4, 1, true], [460.499, 1, true],
    [460.5, 1, false], [461, 1, false],
    [920.998, 2, true], [921, 2, false],
    [230.2, 0.5, true], [230.25, 0.5, false],
  ]) {
    const source = note('rounded', 0, lengthMs);
    const projected = projectNoteTiming(source, { ...settings, speed });
    assert.equal(projected.tapDurationMs === 20, isTap, `${lengthMs}ms at ${speed}x`);
    if (isTap) assert.equal(projected.rawDuration, lengthMs / 1000);
    else assert.equal(projected, source);
  }
  const source = note('boundary', 0, 460.5);
  assert.equal(projectNoteTiming(source, { ...settings, thresholdMs: 461 }).tapDurationMs, 20);
});

test('Studio tap widths preserve wall-clock delay at changed speed and in raw display', () => {
  const source = note('source', 0, 330);
  const settings = { holdNotes: true, thresholdMs: 100, tapMs: 35, speed: 4 };
  const tap = projectNoteTiming(source, settings);
  assert.equal(tap.lengthMs, 140);
  assert.equal(tap.tapDurationMs, 35);
  assert.equal(projectNoteTiming(source), source);
  assert.equal(projectNoteTiming(source, { ...settings, holdNotes: false, speed: 1 }).lengthMs, 35);
  assert.equal(projectNoteTiming(source, { ...settings, thresholdMs: 0, speed: 1 }), source);
  assert.equal(projectNoteTiming(source, { ...settings, holdNotes: false, tapMs: 0 }).lengthMs, 0);
});

const note = (id, startMs, lengthMs) => ({ id, startMs, lengthMs, noteNumber: 60 });
const displaySettings = (overrides = {}) => ({
  mode: 'Auto', keyOffset: 2, transpose: 'Ignore', markersEnabled: true,
  markers: [{ timeMs: 1000, keyOffset: 5 }], playableNotes: [], notes: [], ...overrides,
});

test('Studio modes distinguish raw MIDI, song transposition, and timeline markers', () => {
  const original = { ...note('original', 1500, 500), rawNoteNumber: 60, pitch: 80 };
  assert.equal(createDisplayPitch(displaySettings({ mode: 'SongDefault' }))(original), 60);
  assert.equal(createDisplayPitch(displaySettings({ mode: 'NoteModifiers' }))(original), 60);
  assert.equal(createDisplayPitch(displaySettings({ mode: 'Transpose' }))(original), 62);
  assert.equal(createDisplayPitch(displaySettings())(original), 65);
  assert.equal(original.pitch, 80);
  assert.equal(original.noteNumber, 60);
});

test('Note Modifiers previews note timing without song, marker, or instrument pitch adaptation', () => {
  const source = { ...note('source', 1500, 100), noteNumber: 36, rawNoteNumber: 36, pitch: 72 };
  const original = structuredClone(source);
  for (const transpose of ['Ignore', 'Up', 'Down', 'Smart']) {
    const pitch = createDisplayPitch(displaySettings({ mode: 'NoteModifiers', transpose,
      keyOffset: 12, playableNotes: [60, 62, 64], markers: [{ timeMs: 1000, keyOffset: 7, transpose: 1 }] }));
    const settings = { holdNotes: true, thresholdMs: 100, tapMs: 30, speed: 1 };
    // The explicit preview still works when Listen Mode uses the raw synthesizer.
    const timing = getDisplayTiming('NoteModifiers', settings, true);
    const rendered = projectNoteTiming({ ...source, pitch: pitch(source) }, timing);
    assert.equal(rendered.pitch, 36);
    assert.equal(rendered.lengthMs, 30);
    assert.equal(rendered.rawDuration, 0.1);
    assert.equal(rendered.tapDurationMs, 30);
    assert.equal(projectNoteTiming(source, { ...timing, thresholdMs: 99 }), source);
    assert.equal(projectNoteTiming(source, { ...timing, tapMs: 50 }).lengthMs, 50);
    assert.equal(projectNoteTiming(source, { ...timing, speed: 2 }).lengthMs, 60);
  }
  assert.deepEqual(source, original);
});

test('timing previews preserve the existing Auto, Transpose, and Song Default behavior', () => {
  const timing = { holdNotes: false, thresholdMs: 0, tapMs: 20, speed: 1 };
  for (const mode of ['Auto', 'Transpose']) {
    assert.equal(getDisplayTiming(mode, timing, false), timing);
    assert.equal(getDisplayTiming(mode, timing, true), undefined);
  }
  assert.equal(getDisplayTiming('SongDefault', timing, false), undefined);
  assert.equal(getDisplayTiming('SongDefault', timing, true), undefined);
  assert.equal(getDisplayTiming('NoteModifiers', timing, false), timing);
});

test('Auto uses the latest marker at note onset, with song settings before the first marker', () => {
  const pitch = createDisplayPitch(displaySettings({ markers: [
    { timeMs: 2000, keyOffset: -3 }, { timeMs: 1000, keyOffset: 5 },
  ] }));
  assert.equal(pitch(note('before', 989, 5000)), 62);
  assert.equal(pitch(note('boundary', 1000, 5000)), 65);
  assert.equal(pitch(note('between', 1989, 5000)), 65);
  assert.equal(pitch(note('after', 2000, 5000)), 57);
  assert.equal(createDisplayPitch(displaySettings({ markersEnabled: false }))(note('disabled', 2000, 500)), 62);
});

test('Auto matches playback lookahead for rounded, dragged, and saved marker boundaries', () => {
  // Adding a marker used to round this onset up to 105350ms.
  const pitch = createDisplayPitch(displaySettings({ markers: [{ timeMs: 105350, keyOffset: 3 }] }));
  for (const startMs of [105340, 105348, 105348.384, 105350, 105351]) {
    const source = note(`chord-${startMs}`, startMs, 500);
    assert.equal(pitch(source), 63);
    assert.equal(pitch({ ...source, startTime: startMs / 1000 }), 63);
  }
  // A sustained note keeps the offset from its onset, outside the 10ms margin.
  assert.equal(pitch(note('earlier-sustain', 105339.999, 5000)), 62);
  const disabled = createDisplayPitch(displaySettings({ markersEnabled: false,
    markers: [{ timeMs: 105350, keyOffset: 3 }] }));
  assert.equal(disabled(note('disabled', 105348.384, 500)), 62);
});

test('marker transpose overrides use native enum values and inherit when unset', () => {
  const source = { ...note('low', 1000, 500), noteNumber: 36 };
  const settings = displaySettings({ keyOffset: 0, playableNotes: [60, 62, 64, 65, 67, 69, 71, 72],
    markers: [{ timeMs: 1000, keyOffset: 0, transpose: 1 }] });
  assert.equal(createDisplayPitch(settings)(source), 60);
  assert.equal(createDisplayPitch({ ...settings, markers: [{ timeMs: 1000, keyOffset: 0, transpose: 0 }] })(source), 36);
  assert.equal(createDisplayPitch({ ...settings, markers: [{ timeMs: 1000, keyOffset: 0 }] })(source), 36);
  assert.equal(createDisplayPitch({ ...settings, mode: 'Transpose' })(source), 36);
});

test('transposed views fold octaves, snap Smart notes, and retain unmapped notes', () => {
  const settings = displaySettings({ mode: 'Transpose', keyOffset: 0,
    playableNotes: [60, 62, 64, 65, 67, 69, 71, 72] });
  for (const transpose of ['Up', 'Down', 'Smart']) {
    const pitch = createDisplayPitch({ ...settings, transpose });
    assert.equal(pitch({ ...note('low', 0, 500), noteNumber: 36 }), 60);
    assert.equal(pitch({ ...note('high', 0, 500), noteNumber: 96 }), 72);
  }
  assert.equal(createDisplayPitch({ ...settings, transpose: 'Smart' })({ ...note('sharp', 0, 500), noteNumber: 61 }), 60);
  assert.equal(createDisplayPitch({ ...settings, transpose: 'Ignore' })({ ...note('unmapped', 0, 500), noteNumber: 61 }), 61);
});

test('display pitches handle missing instruments, narrow ranges, and MIDI boundaries', () => {
  assert.equal(createDisplayPitch(displaySettings({ transpose: 'Smart' }))(note('no-instrument', 0, 500)), 62);
  assert.equal(createDisplayPitch(displaySettings({ transpose: 'Up', playableNotes: [65] }))(note('narrow', 0, 500)), 65);
  assert.equal(createDisplayPitch(displaySettings({ keyOffset: -100 }))(note('bottom', 0, 500)), 0);
  assert.equal(createDisplayPitch(displaySettings({ keyOffset: 100 }))(note('top', 0, 500)), 127);
});

test('bright notes use dark text, and dark notes use light text', () => {
  assert.equal(getNoteTextColor('#FFB703'), '#000000');
  assert.equal(getNoteTextColor('#06D6A0'), '#000000');
  assert.equal(getNoteTextColor('#8338EC'), '#ffffff');
  assert.equal(getNoteTextColor('#fff'), '#000000');
  assert.equal(getNoteTextColor('#000'), '#ffffff');
  assert.equal(getNoteTextColor('rgb(255, 183, 3)'), '#000000');
});

test('every track palette color has at least 4.5:1 text contrast', () => {
  for (const color of TRACK_COLORS) {
    const channels = [1, 3, 5].map(start => parseInt(color.slice(start, start + 2), 16) / 255)
      .map(value => value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4);
    const luminance = channels[0] * 0.2126 + channels[1] * 0.7152 + channels[2] * 0.0722;
    const contrast = getNoteTextColor(color) === '#000000'
      ? (luminance + 0.05) / 0.05 : 1.05 / (luminance + 0.05);
    assert.ok(contrast >= 4.5, `${color} has insufficient text contrast: ${contrast}`);
  }
});

test('note queries retain sustained notes that start before the viewport', () => {
  const index = createNoteIndex([note('later', 9000, 100), note('sustain', 0, 10000), note('short', 500, 50)]);
  assert.deepEqual([...index.between(5, 6)].map(n => n.id), ['sustain']);
  assert.equal([...index.between(11, 12)].length, 0);
});

test('incremental note indexes keep stable ties, sustained notes and block boundaries after late inserts', () => {
  const all = [note('hold', 20, 35_000)];
  const index = createNoteIndex(all);
  const reference = index.notes;
  for (let batch = 0; batch < 16; batch++) {
    const added = Array.from({ length: 129 }, (_, i) =>
      note(batch + '-' + i, Math.max(0, batch * 2000 - (i * 33) % 2700), 100 + i));
    all.push(...added);
    index.append(added);
    index.append([]);
    assert.equal(index.notes, reference);
    const rebuilt = createNoteIndex(all);
    assert.deepEqual(index.notes, rebuilt.notes);
    for (const time of [0, 2.4, 7.8, 12, 19.8, 30.5, 35]) {
      assert.equal(index.lastStartedAt(time), rebuilt.lastStartedAt(time));
      assert.deepEqual([...index.between(time, time + 0.125)], [...rebuilt.between(time, time + 0.125)]);
    }
  }
});

test('cached roll and timeline layers skip old notes and rebuild when a frame was missed', () => {
  const makeLayer = (notes, added = notes) => ({
    notes, color: '#abc', muted: false, revision: { count: notes.length, added },
  });
  const piano = makeLayer([note('long', 0, 8000)]);
  const drums = makeLayer([note('kick', 1000, 100)]);
  const strings = makeLayer([note('violin', 1200, 1000)]);
  const late = note('late', 500, 500);
  const last = note('last', 1400, 200);
  drums.notes.unshift(late);
  const next = makeLayer(drums.notes, [late]);
  assert.deepEqual(appendedNotes([piano, drums], [piano, next, strings]), [[], [late], strings.notes]);
  drums.notes.push(last);
  const final = makeLayer(drums.notes, [last]);
  assert.equal(appendedNotes([piano, drums], [piano, final]), null);
  assert.equal(appendedNotes([piano, next], [piano, { ...final, color: '#def' }]), null);
  assert.equal(appendedNotes([piano, next], [final, piano]), null);
  assert.equal(appendedNotes([piano, next], [piano]), null);
  assert.equal(appendedNotes([piano], [makeLayer(piano.notes.slice())]), null);
  assert.deepEqual(appendedNotes([piano, next], [piano, final]), [[], [last]]);
});

test('incoming bars grow in time order, leaving existing notes and reduced motion at full width', () => {
  const early = note('early', 0, 600);
  const late = note('late', 800, 600);
  const still = note('still', 1000, 600);
  markIncoming([late, early], 500);
  assert.equal(noteGrowth(still, 500, 200), 1);
  assert.equal(noteGrowth(early, 500, 200), 0);
  assert.equal(noteGrowth(early, 600, 200), 0.875);
  assert.equal(noteGrowth(late, 600, 200), 0);
  assert.equal(noteGrowth(early, 700, 200), 1);
  assert.equal(noteGrowth(late, 700, 0), 1);
  assert.equal(noteGrowth(late, 700, 200), 1);
  assert.equal(early.lengthMs, 600);
});

test('indexed queries match a full scan across a dense song', () => {
  const notes = Array.from({ length: 100000 }, (_, i) => note(String(i), i * 10, 20 + i % 500));
  notes.unshift(note('long-sustain', 0, 1000000));
  const index = createNoteIndex(notes);
  for (const start of [0, 10, 250.25, 900, 999.9]) {
    const expected = notes.filter(n => n.startMs / 1000 <= start + 1 && (n.startMs + n.lengthMs) / 1000 >= start);
    assert.deepEqual([...index.between(start, start + 1)], expected);
  }
});

test('seeks reject queued old playback positions and accept engine acknowledgement', () => {
  const gate = new PlaybackPositionGate();
  assert.equal(gate.accepts({ timeMs: 50, seekId: 0 }), true);
  const first = gate.requestSeek();
  const latest = gate.requestSeek();
  assert.equal(gate.accepts({ timeMs: 10000, seekId: first }), false);
  assert.equal(gate.accepts({ timeMs: 500, seekId: latest }), true);
  assert.equal(gate.accepts({ timeMs: 520, seekId: latest }), true);
  gate.cancelRequest(first);
  assert.equal(gate.accepts({ timeMs: 10000, seekId: first }), false);
  gate.reset();
  assert.equal(gate.accepts({ timeMs: 0, seekId: latest }), true);
});

test('Studio fits projected pitches from unmuted tracks within the keyboard range', () => {
  const tracks = [
    { muted: true, notes: [{ noteNumber: 21 }, { noteNumber: 108 }] },
    { muted: false, notes: [{ noteNumber: 48, pitch: 72 }, { noteNumber: 120 }] },
    { muted: false, notes: [{ noteNumber: 60 }, { noteNumber: 15 }] },
  ];
  assert.deepEqual(visiblePitchRange(tracks, 21, 108), { lowest: 60, highest: 72 });
  assert.equal(visiblePitchRange([tracks[0]], 21, 108), null);
});

test('live additions refit only pitches crossing the top or bottom of the visible keyboard', () => {
  // Ten complete rows from 72 down to 63.
  const outside = (...notes) => addedNotesOutsideView([], [{ notes }], 10, 360, 100);
  assert.equal(outside({ pitch: 72 }, { noteNumber: 63 }), false);
  assert.equal(outside({ pitch: 73 }), true);
  assert.equal(outside({ pitch: 62 }), true);
  assert.equal(outside({ pitch: 19 }, { pitch: 109 }), false);
  assert.equal(addedNotesOutsideView([], [{ muted: true, notes: [{ pitch: 80 }] }], 10, 360, 100), false);
  assert.equal(addedNotesOutsideView([], [{ notes: [{ pitch: 72 }] }], 10, 362, 100), true);
});

test('late transcription notes and new layers use published batches without refitting for old notes', () => {
  const index = createNoteIndex([{ startMs: 500, lengthMs: 30, pitch: 90 }]);
  const publish = (...added) => {
    index.append(added);
    return { notes: index.notes, revision: { count: index.notes.length, added } };
  };
  const initial = publish();
  const inside = publish({ startMs: 600, lengthMs: 30, pitch: 66 });
  assert.equal(addedNotesOutsideView([initial], [inside], 10, 360, 100), false);
  const late = publish({ startMs: 100, lengthMs: 30, pitch: 48 });
  assert.equal(addedNotesOutsideView([inside], [late], 10, 360, 100), true);
  assert.equal(addedNotesOutsideView([late], [{ ...late, color: 'red' }], 10, 360, 100), false);
  const final = publish({ startMs: 800, lengthMs: 30, pitch: 68 });
  assert.equal(addedNotesOutsideView([inside], [final], 10, 360, 100), true);
  assert.equal(addedNotesOutsideView([late], [final], 10, 360, 100), false);
  assert.equal(addedNotesOutsideView([final], [final, { notes: [{ pitch: 88 }] }], 10, 360, 100), true);
});

test('fit to height centers the padded note range and clamps scrolling to the piano', () => {
  const { targetZoom, targetCenterFromTop } = calculateFitKeyHeight(400, { lowest: 48, highest: 72 });
  assert.equal(targetZoom, 400 / 31);
  assert.equal(targetCenterFromTop, 48.5);
  assert.equal(calculateScrollYFromCenter(targetCenterFromTop, targetZoom, 400), 48.5 * targetZoom - 200);
  assert.equal(calculateScrollYFromCenter(0, 15, 400), 0);
  assert.equal(calculateScrollYFromCenter(88, 15, 400), 88 * 15 - 400);

  const fallback = calculateFitKeyHeight(400, null);
  assert.equal(fallback.targetCenterFromTop, 108 - (48 + 83) / 2 + 0.5);
});
