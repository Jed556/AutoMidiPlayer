import test from 'node:test';
import assert from 'node:assert/strict';
import { defaultLiquidLevel, liquidY } from '../src/renderer/lib/components/Icons/eyedropperGlyph.ts';
import { PillAxis } from '../src/renderer/lib/utils/eyedropperPill.ts';
import { prepareEyedropperToast } from '../src/renderer/lib/utils/eyedropperToast.ts';
import {
  colorFields, formatSample, hsvToRgb, parseFields, parseHex, rgbToHex, rgbToHsv,
} from '../src/renderer/lib/utils/accentColor.ts';

test('edits produce canonical six-digit accents, preserving leading zeros and pasted shorthand', () => {
  for (const [input, expected] of [['#012', '#001122'], ['  fAf  ', '#FFAAFF'], ['#00aBbC', '#00ABBC']]) {
    assert.deepEqual(colorFields(parseHex(input), 'hex'), [expected]);
  }
  for (const input of ['', '#', '#12', '##123', '0xFFFF', '#12345G', '#ABC4', '#12345678', 'red']) {
    assert.equal(parseHex(input), null, input);
  }
});

test('opening the picker or changing tabs does not quantize the original RGB color', () => {
  for (let r = 0; r <= 255; r += 15) {
    for (let g = 0; g <= 255; g += 15) {
      for (let b = 0; b <= 255; b += 15) {
        const rgb = [r, g, b];
        const hsv = rgbToHsv(rgb);
        colorFields(hsv, 'hsl');
        assert.deepEqual(colorFields(hsv, 'rgb'), rgb.map(String));
        assert.deepEqual(hsvToRgb(parseHex(rgbToHex(rgb))), rgb);
      }
    }
  }
});

test('RGB and HSL edits handle hue wrap, neutral colors and black without losing the hue', () => {
  assert.equal(parseHex('#333', 218).h, 218);
  assert.equal(parseFields(['0', '0', '0'], 'rgb', 278).h, 278);
  for (const [fields, expected] of [
    [['0', '100', '50'], '#FF0000'], [['360', '100', '50'], '#FF0000'],
    [['300', '100', '25'], '#800080'], [['127', '0', '100'], '#FFFFFF'],
    [['180', '50', '0'], '#000000'], [['240', '100', '75'], '#8080FF'],
  ]) {
    const hsv = parseFields(fields, 'hsl', 0);
    assert.equal(hsv.h, Number(fields[0]));
    assert.equal(rgbToHex(hsvToRgb(hsv)), expected);
  }
});

test('incomplete and out-of-range channel edits cannot become accent values', () => {
  for (const invalid of ['', '1.2', '-1', '1e2', 'NaN', '  ', '256', '360']) {
    assert.equal(parseFields(['0', invalid, '0'], 'rgb', 0), null);
  }
  for (const fields of [['361', '0', '0'], ['100', '101', '0'], ['0', '0', '101'], ['0', '0']]) {
    assert.equal(parseFields(fields, 'hsl', 0), null);
  }
});

test('eyedropper pill uses the editor format for the same pixel', () => {
  const rgb = [17, 34, 51];
  assert.equal(formatSample(rgb, 'hex'), '#112233');
  assert.equal(formatSample(rgb, 'rgb'), 'rgb(17, 34, 51)');
  assert.equal(formatSample(rgb, 'hsl'), 'hsl(210, 50%, 13%)');
  assert.equal(formatSample([255, 255, 255], 'hsl'), 'hsl(0, 0%, 100%)');
  assert.equal(formatSample([0, 0, 0], 'hsl'), 'hsl(0, 0%, 0%)');
});

test('eyedropper liquid rises smoothly through the chamber and stops at both ends', () => {
  const empty = liquidY(0);
  const full = liquidY(100);
  assert.ok(empty > full);
  assert.equal(liquidY(defaultLiquidLevel), (empty + full) / 2);
  assert.equal(liquidY(-1), empty);
  assert.equal(liquidY(Number.NaN), empty);
  assert.equal(liquidY(101), full);
  for (const percentage of [0, 1, 19.5, 50, 75, 100]) {
    assert.ok(Math.abs(liquidY(percentage) - (empty + (full - empty) * percentage / 100)) < 1e-6);
  }
});

test('the eyedropper pill eases to the other side and ignores small movements along the edge', () => {
  const axis = new PillAxis();
  assert.equal(axis.offset(100, 0, 0), 0);
  assert.equal(axis.offset(6, 10, 200), 0);
  assert.ok(axis.moving);
  assert.equal(axis.offset(6, 110, 200), 0.875);
  assert.equal(axis.offset(12, 210, 200), 1);
  assert.equal(axis.moving, false);
  assert.equal(axis.offset(21, 230, 200), 1);
  assert.equal(axis.offset(25, 330, 200), 0.125);
  assert.equal(axis.offset(25, 430, 200), 0);
  assert.equal(axis.moving, false);
});

test('the pill reverses smoothly mid-flight and settles immediately when motion is off', () => {
  const axis = new PillAxis();
  assert.equal(axis.offset(-10, 0, 0), 1);
  assert.equal(axis.moving, false);
  axis.offset(100, 10, 200);
  const midway = axis.offset(100, 60, 200);
  assert.ok(midway > 0 && midway < 1);
  assert.equal(axis.offset(-10, 60, 200), midway);
  assert.ok(axis.offset(-10, 80, 200) > midway);
  assert.equal(axis.offset(100, 90, 0), 0);
  assert.equal(axis.moving, false);
});

function toastFixture(width = 920) {
  const title = {}, message = {}, changes = [];
  const classes = new Set();
  const exit = Promise.withResolvers();
  const card = {
    hidden: true,
    ownerDocument: { defaultView: {
      innerWidth: width, innerHeight: 560,
      getComputedStyle: () => ({ position: 'fixed', opacity: 1, transform: 'none' }),
      matchMedia: () => ({ matches: false }),
    } },
    getBoundingClientRect: () => ({ width: 360, height: 55, left: width - 376, top: 489, right: width - 16, bottom: 544 }),
    querySelector: selector => selector === '.primary-text' ? title : message,
    classList: { add: c => classes.add(c), remove: c => classes.delete(c), toggle: (name, value) => changes.push([name, value]) },
    style: { setProperty() {} },
    animate: (_, options) => {
      exit.duration = options.duration;
      return { finished: exit.promise, reverse: () => exit.reversed = true, cancel() {} };
    },
  };
  const notice = { title: 'Eyedropper active', message: 'Press Esc to cancel.', dark: false };
  const toast = prepareEyedropperToast(card, notice, 200, { width: 125, height: 34 });
  return { title, message, notice, classes, changes, card, toast, exit };
}

test('an unplaceable overlay toast requests the in-app fallback', () => {
  const { toast, card } = toastFixture(300);
  assert.equal(toast, null);
  assert.equal(card.hidden, true);
});

test('the toast follows the active monitor and survives returning during its exit', async () => {
  const left = toastFixture(), right = toastFixture();
  assert.equal(left.card.hidden, true);
  assert.equal(right.card.hidden, true);
  left.toast.show();
  assert.equal(left.card.hidden, false);
  assert.equal(right.card.hidden, true);
  const leaving = left.toast.dismiss();
  right.toast.show();
  left.toast.show();
  const returning = right.toast.dismiss();
  assert.equal(left.exit.reversed, true);
  left.exit.resolve();
  right.exit.resolve();
  await Promise.all([leaving, returning]);
  assert.equal(left.card.hidden, false);
  assert.equal(right.card.hidden, true);
  const secondLeave = left.toast.dismiss();
  right.toast.show();
  await secondLeave;
  assert.equal(left.card.hidden, true);
  assert.equal(right.card.hidden, false);
});

test('the toast waits for the visible window, avoids the sample and finishes its exit before hiding', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const { title, message, notice, classes, changes, card, toast, exit } = toastFixture();
  assert.ok(classes.has('preparing'));
  toast.show();
  assert.ok(!classes.has('preparing'));
  assert.equal(title.textContent, notice.title);
  assert.equal(message.textContent, notice.message);
  t.mock.timers.tick(60000);
  assert.equal(card.hidden, false);
  toast.avoid(10, 555, 920, 560);
  assert.deepEqual(changes, [['light', true]]);
  toast.avoid(890, 490, 920, 560);
  toast.avoid(881, 485, 920, 560);
  toast.avoid(380, 490, 920, 560);
  toast.avoid(890, 415, 920, 560);
  assert.deepEqual(changes.slice(1), [['offscreen', true]]);
  assert.equal(card.hidden, false);
  toast.avoid(360, 490, 920, 560);
  toast.avoid(890, 490, 920, 560);
  toast.avoid(890, 400, 920, 560);
  toast.avoid(890, 490, 920, 560);
  toast.restore(); // Pointer left the display.
  assert.deepEqual(changes.slice(1), Array(3).fill([['offscreen', true], ['offscreen', false]]).flat());
  const closing = toast.dismiss();
  assert.equal(card.hidden, false);
  assert.equal(exit.duration, 170);
  exit.resolve();
  await closing;
  assert.equal(card.hidden, true);
});
