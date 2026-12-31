import type { RollTrack } from '../../utils/noteIndex';

export const KEY_WIDTH = 58;
const LAYER_STEP = 32;

/** Scale time and pitch independently. The keyboard is outside the time axis. */
export function rollResizeScale(width: number, height: number, nextWidth: number, nextHeight: number) {
  if (width <= KEY_WIDTH || nextWidth <= KEY_WIDTH || height <= 0 || nextHeight <= 0) return { x: 1, y: 1 };
  return { x: (nextWidth - KEY_WIDTH) / (width - KEY_WIDTH), y: nextHeight / height };
}

/** Resizing can carry the view past a manual zoom limit. Let the user step
 * back towards the normal range without snapping to its boundary. */
export function limitRollZoom(target: number, current: number, min: number, max: number) {
  return Math.max(Math.min(current, min), Math.min(Math.max(current, max), target));
}

// Reallocating either dimension clears the whole bitmap. Keep a small margin
// on both axes so diagonal window drags can reuse the same drawing surfaces.
function layerPixels(current: number, size: number, dpr: number) {
  if (current >= size * dpr && current < (size + LAYER_STEP) * dpr) return current;
  // Multiples of 32 CSS pixels align at 125%, 150% and 175% display scaling.
  return Math.ceil(Math.ceil(size / LAYER_STEP) * LAYER_STEP * dpr);
}

/** The viewport can move between paints. Keep each layer at its bitmap's
 * scale and let the viewport clip the right and bottom edges. */
export function resizeRollLayer(ctx: CanvasRenderingContext2D, width: number, height: number, dpr: number) {
  const { canvas } = ctx;
  const targetWidth = layerPixels(canvas.width, width, dpr);
  const targetHeight = layerPixels(canvas.height, height, dpr);
  const changed = canvas.width !== targetWidth || canvas.height !== targetHeight;
  // Assigning even the same bitmap dimensions clears all of its pixels.
  if (canvas.width !== targetWidth) canvas.width = targetWidth;
  if (canvas.height !== targetHeight) canvas.height = targetHeight;
  canvas.style.width = `${targetWidth / dpr}px`;
  canvas.style.height = `${targetHeight / dpr}px`;
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  return changed;
}

/** Only the overview's note bitmap can scale during a drag. Redraw it at
 * the final width once, while the ruler, playhead and hit targets stay live. */
export class TimelineNoteWidth {
  width = 0;
  private timer?: ReturnType<typeof setTimeout>;
  private readonly redraw: () => void;

  constructor(redraw: () => void) {
    this.redraw = redraw;
  }

  resize(width: number, scaleChanged: boolean) {
    this.cancel();
    if (!scaleChanged && width === this.width) return;
    const apply = () => {
      this.timer = undefined;
      this.width = width;
      this.redraw();
    };
    if (!this.width || scaleChanged) apply();
    else this.timer = setTimeout(apply, 100);
  }

  cancel() {
    clearTimeout(this.timer);
    this.timer = undefined;
  }
}

export function visiblePitchRange(
  tracks: readonly Pick<RollTrack, 'muted' | 'notes'>[],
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
  previous: readonly Pick<RollTrack, 'notes' | 'revision'>[],
  current: readonly Pick<RollTrack, 'notes' | 'revision' | 'muted'>[],
  zoomY: number, scrollY: number, height: number, minPitch = 21, maxPitch = 108,
) {
  for (const [index, track] of current.entries()) {
    const prior = previous[index];
    if (track.muted || track === prior) continue;
    // The sorted index is mutated in place and late notes can land anywhere.
    const count = prior?.revision?.count ?? prior?.notes.length ?? 0;
    const delta = track.notes.length - count;
    if (delta <= 0) continue;
    // Rebuilding a preview publishes the full snapshot in arrival order.
    // Only inspect its unseen tail. Fall back to the index for skipped batches.
    const batch = track.revision?.added;
    const notes = batch && batch.length >= delta ? batch : track.notes;
    for (let i = notes === batch ? notes.length - delta : 0; i < notes.length; i++) {
      const note = notes[i];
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
