import type { ColorFormat } from '../../../shared/types/system';

// Keep unrounded HSV coordinates while editing, even on the gray and black
// edges of the plane where the displayed RGB value loses the selected hue.
export interface Hsv { h: number; s: number; v: number }
export type Rgb = [number, number, number];

export function rgbToHsv([r, g, b]: Rgb, previousHue = 0): Hsv {
  const max = Math.max(r, g, b);
  const delta = max - Math.min(r, g, b);
  let h = previousHue;
  if (delta) {
    const sector = max === r ? (g - b) / delta : max === g ? (b - r) / delta + 2 : (r - g) / delta + 4;
    h = (sector * 60 + 360) % 360;
  }
  return { h, s: max ? delta / max : 0, v: max / 255 };
}

export function hsvToRgb({ h, s, v }: Hsv): Rgb {
  function channel(offset: number) {
    const k = (offset + h / 60) % 6;
    return Math.round(255 * v * (1 - s * Math.max(0, Math.min(k, 4 - k, 1))));
  }
  return [channel(5), channel(3), channel(1)];
}

export function rgbToHex(rgb: Rgb): string {
  return '#' + rgb.map(n => n.toString(16).padStart(2, '0')).join('').toUpperCase();
}

export function parseHex(text: string, hue = 0): Hsv | null {
  let digits = text.trim().replace(/^#/, '');
  if (!/^(?:[a-f\d]{3}|[a-f\d]{6})$/i.test(digits)) return null;
  if (digits.length === 3) digits = digits.replace(/./g, '$&$&');
  const n = Number.parseInt(digits, 16);
  return rgbToHsv([n >> 16, (n >> 8) & 255, n & 255], hue);
}

function hslChannels({ h, s, v }: Hsv) {
  const lightness = v * (1 - s / 2);
  const range = Math.min(lightness, 1 - lightness);
  const saturation = range ? (v - lightness) / range : 0;
  return [Math.round(h), Math.round(saturation * 100), Math.round(lightness * 100)];
}

export function formatSample(rgb: Rgb, format: ColorFormat) {
  if (format === 'hex') return rgbToHex(rgb);
  if (format === 'rgb') return `rgb(${rgb.join(', ')})`;
  const [h, s, l] = hslChannels(rgbToHsv(rgb));
  return `hsl(${h}, ${s}%, ${l}%)`;
}

export function colorFields(hsv: Hsv, format: ColorFormat): string[] {
  if (format === 'hex') return [rgbToHex(hsvToRgb(hsv))];
  return (format === 'rgb' ? hsvToRgb(hsv) : hslChannels(hsv)).map(String);
}

export function parseFields(fields: string[], format: ColorFormat, hue: number): Hsv | null {
  if (format === 'hex') return parseHex(fields[0], hue);
  if (fields.length !== 3 || fields.some(n => !/^\d{1,3}$/.test(n))) return null;
  const [a, b, c] = fields.map(Number);
  if (format === 'rgb') {
    return Math.max(a, b, c) <= 255 ? rgbToHsv([a, b, c], hue) : null;
  }
  if (a > 360 || b > 100 || c > 100) return null;
  const l = c / 100;
  const v = l + b / 100 * Math.min(l, 1 - l);
  return { h: a, s: v ? 2 * (1 - l / v) : 0, v };
}
