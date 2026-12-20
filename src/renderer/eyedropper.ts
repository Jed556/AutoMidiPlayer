import { invoke } from '@tauri-apps/api/core';
import { chamber, liquidY, silhouette, tip } from './lib/components/Icons/eyedropperGlyph';
import { PillAxis, pillPosition } from './lib/utils/eyedropperPill';
import { prepareEyedropperToast } from './lib/utils/eyedropperToast';
import type { ColorFormat, EyedropperToast } from '../shared/types/system';
import './lib/styles/toastCard.css';
import { formatSample, rgbToHex, type Rgb } from './lib/utils/accentColor';

declare global {
  interface Window {
    eyedropper: {
      format: ColorFormat;
      durationMs: number;
      toast: EyedropperToast | null;
      multiple: boolean;
    };
  }
}

const canvas = document.querySelector('canvas')!;
const overlay = document.getElementById('overlay')!;
const cursor = document.getElementById('cursor')!;
const pill = document.getElementById('pill')!;
const value = document.getElementById('value')!;
// Keep one vector cursor mounted. Rebuilding a native SVG cursor for each
// color would repeatedly encode and decode images during pointer movement.
const cursorLiquidLevel = 70;
document.getElementById('rim')!.setAttribute('d', silhouette);
document.getElementById('body')!.setAttribute('d', silhouette + chamber);
document.getElementById('chamber')!.setAttribute('d', chamber);
document.getElementById('liquid')!.setAttribute('y', String(liquidY(cursorLiquidLevel)));

type Display = { live: true; width: number; height: number }
  | { live?: false; rawWidth: number; crop: [number, number, number, number] | null };
type PointerPoint = Pick<PointerEvent, 'clientX' | 'clientY'>;

async function loadFrame({ rawWidth, crop }: Extract<Display, { rawWidth: number }>) {
  const buffer = await invoke<ArrayBuffer>('eyedropper_frame');
  const ctx = canvas.getContext('2d', { alpha: false, willReadFrequently: true })!;
  if (rawWidth) {
    // GDI and X11 both supply top-down BGRX. Convert in place once.
    const bytes = new Uint8ClampedArray(buffer);
    for (let i = 0; i < bytes.length; i += 4) {
      const b = bytes[i];
      bytes[i] = bytes[i + 2];
      bytes[i + 2] = b;
      bytes[i + 3] = 255;
    }
    canvas.width = rawWidth;
    canvas.height = bytes.length / (4 * rawWidth);
    ctx.putImageData(new ImageData(bytes, rawWidth), 0, 0);
    return bytes;
  }

  const image = await createImageBitmap(new Blob([buffer], { type: 'image/png' }));
  const [x, y, w, h] = crop ?? [0, 0, 1, 1];
  canvas.width = Math.round(image.width * w);
  canvas.height = Math.round(image.height * h);
  ctx.drawImage(image, -Math.round(image.width * x), -Math.round(image.height * y));
  image.close();
  return ctx.getImageData(0, 0, canvas.width, canvas.height).data;
}

let finished = false;
let toast: ReturnType<typeof prepareEyedropperToast> = null;

async function dismiss() {
  finished = true;
  overlay.style.visibility = 'hidden';
  await toast?.dismiss().catch(() => {});
}

async function finish(rgb: Rgb | null, failed = false) {
  if (finished) return;
  finished = true;
  if (toast && !failed) {
    if (window.eyedropper.multiple) void invoke('eyedropper_dismissing').catch(() => {});
    await dismiss();
  }
  void invoke('eyedropper_finish', { rgb, failed });
}

async function start() {
  const { format, durationMs, toast: notice, multiple } = window.eyedropper;
  const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
  const horizontal = new PillAxis();
  const vertical = new PillAxis();
  // Measure the widest value once, before the window becomes visible.
  value.textContent = { hex: '#FFFFFF', rgb: 'rgb(255, 255, 255)', hsl: 'hsl(360, 100%, 100%)' }[format];
  const bounds = pill.getBoundingClientRect();
  if (notice) {
    const card = document.getElementById('toast');
    try {
      if (card) toast = prepareEyedropperToast(card, notice, durationMs, bounds);
    } catch {
      if (card) card.hidden = true;
    }
  }
  const display = await invoke<Display>('eyedropper_prepare', { fits: !notice || !!toast });
  const pixels = display.live ? null : await loadFrame(display);
  const { width, height } = display.live ? display : canvas;
  let frame: number | null = null;
  let pointer: PointerPoint | null = null;
  let painted: PointerPoint | null = null;
  let ready = false;
  let pointerSeen = false;
  let visit = 0;
  let previous = '';
  let reading = false;
  let selecting = false;
  let lastRead = -Infinity;

  // Pointer coordinates already refer to the cursor's tip. Scale them once
  // to the captured physical pixels, without adding a cursor offset.
  function point(x: number, y: number) {
    const column = Math.max(0, Math.min(width - 1, Math.floor(x * width / innerWidth)));
    const row = Math.max(0, Math.min(height - 1, Math.floor(y * height / innerHeight)));
    return { x: column, y: row };
  }

  function snapshotPixel(x: number, y: number): Rgb {
    const pos = point(x, y);
    const i = (pos.y * width + pos.x) * 4;
    return [pixels![i], pixels![i + 1], pixels![i + 2]];
  }

  function updateColor(rgb: Rgb) {
    const hex = rgbToHex(rgb);
    if (hex === previous) return;
    overlay.style.setProperty('--sample', hex);
    value.textContent = formatSample(rgb, format);
    previous = hex;
  }

  async function readLive(x: number, y: number) {
    reading = true;
    const currentVisit = visit;
    try {
      const rgb = await invoke<Rgb>('eyedropper_pixel', point(x, y));
      if (pointer && currentVisit === visit && !finished && !selecting) updateColor(rgb);
    } catch {
      if (pointer && currentVisit === visit && !selecting) void finish(null, true);
    } finally {
      reading = false;
    }
  }

  async function choose(e: PointerPoint) {
    if (finished || selecting) return;
    selecting = true;
    const { clientX: x, clientY: y } = e;
    try {
      // Sample the exact click, even if an older hover read is in flight.
      const rgb = pixels ? snapshotPixel(x, y) : await invoke<Rgb>('eyedropper_pixel', point(x, y));
      void finish(rgb);
    } catch {
      void finish(null, true);
    }
  }

  function paint(now: number) {
    frame = null;
    if (!pointer || finished || selecting) return;
    const { clientX: x, clientY: y } = pointer;
    const w = innerWidth, h = innerHeight;
    const duration = !painted || reducedMotion.matches ? 0 : durationMs;
    const moved = painted !== pointer;
    if (moved) {
      if (pixels) updateColor(snapshotPixel(x, y));
      // Keep the live desktop pixel just clear of the SVG's outline.
      cursor.style.transform = `translate3d(${x - tip.x}px, ${y - (pixels ? tip.y : 20)}px, 0)`;
      toast?.avoid(x, y, w, h);
      if (!painted) {
        overlay.style.visibility = 'visible';
        if (multiple) {
          toast?.show();
          void invoke('eyedropper_enter', { visit: ++visit }).catch(() => {});
        }
      }
      painted = pointer;
    }
    if (moved || horizontal.moving || vertical.moving) {
      const left = horizontal.offset(w - x - 22 - bounds.width, now, duration);
      const above = vertical.offset(h - y - 16 - bounds.height, now, duration);
      const px = pillPosition(x, w, left, 22, 16);
      const py = pillPosition(y, h, above, 16, 23);
      pill.style.transform = `translate3d(${px}, ${py}, 0)`;
    }
    // Bound native work to a single outstanding preview. Keep sampling video
    // under a stationary pointer, without rewriting stationary transforms.
    if (!pixels && !reading && now - lastRead >= (moved ? 15 : 32)) {
      lastRead = now;
      void readLive(x, y);
    }
    if (!pixels || horizontal.moving || vertical.moving) frame = requestAnimationFrame(paint);
  }

  function follow(e: PointerEvent) {
    pointerSeen = true;
    pointer = e;
    if (ready) frame ??= requestAnimationFrame(paint);
  }

  function leave() {
    pointerSeen = true;
    if (frame !== null) cancelAnimationFrame(frame);
    frame = null;
    pointer = painted = null;
    overlay.style.visibility = 'hidden';
    if (finished) return;
    if (multiple) void toast?.dismiss().catch(() => {});
    else toast?.restore();
  }

  canvas.onpointerenter = canvas.onpointermove = follow;
  canvas.onpointerleave = canvas.onpointercancel = leave;
  // Some window managers skip pointerleave when a neighbouring webview
  // takes focus. Ignore late notifications from an earlier crossing.
  window.addEventListener('eyedropper-leave', event => {
    if ((event as CustomEvent<number>).detail === visit && painted) leave();
  });
  // Pointer events preserve fractional coordinates on scaled displays.
  canvas.onpointerup = e => {
    if (e.isPrimary && e.button === 0) void choose(e);
  };
  window.oncontextmenu = e => { e.preventDefault(); finish(null); };
  window.onkeydown = e => {
    e.preventDefault();
    if (e.key === 'Escape') finish(null);
    if (e.key === 'Enter' && pointer) void choose(pointer);
  };
  window.addEventListener('eyedropper-dismiss', dismiss, { once: true });
  const initial = await invoke<[number, number] | null>('eyedropper_ready');
  if (finished) return;
  ready = true;
  if (!pointerSeen && initial) {
    pointer = { clientX: initial[0] * innerWidth, clientY: initial[1] * innerHeight };
  }
  if (!multiple) toast?.show();
  if (pointer) frame = requestAnimationFrame(paint);
}

void start().catch(() => finish(null, true));
