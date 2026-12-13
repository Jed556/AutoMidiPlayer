import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { folderBackMaskHeight, folderCover } from '../src/renderer/lib/components/Icons/folderMotion.ts';
import { paperFlight, paperPosition } from '../src/renderer/lib/components/Icons/deleteMotion.ts';
import { iconButton } from '../src/renderer/lib/components/Icons/iconButton.ts';

test('button animations follow rapid skips, ignore disabled controls and replay once per preview trigger', () => {
  const button = new EventTarget();
  const node = { closest: () => button };
  const press = () => button.dispatchEvent(new Event('click'));
  let plays = 0;
  const click = () => { plays++; };
  const binding = iconButton(node, { click });
  press();
  press();
  assert.equal(plays, 2);
  button.disabled = true;
  press();
  button.disabled = false;
  button.inert = true;
  press();
  button.inert = false;
  assert.equal(plays, 2);
  binding.destroy();
  press();
  assert.equal(plays, 2);

  const preview = iconButton(node, { click, trigger: 0 });
  press();
  preview.update({ click, trigger: 1 });
  preview.update({ click, trigger: 1 });
  assert.equal(plays, 3);
  preview.destroy();
});

test('location paths use the same field and Browse is a labeled ghost icon button', () => {
  const source = readFileSync(new URL('../src/renderer/lib/views/SettingsView.svelte', import.meta.url), 'utf8');
  assert.equal(source.match(/class="fluent-path-input"/g)?.length, 2);
  const browse = source.split('<Button ').find(part => part.includes('settingsStore.browseMidiFolder()'));
  assert.match(browse, /variant="ghost" size="icon" icon="FolderLink28"/);
  assert.match(browse, /title=\{t\('settings\.browse'\)\}/);
});

test('source connection keeps a single pair of fixed-size plugs during checks and state changes', () => {
  const connection = readFileSync(new URL('../src/renderer/lib/components/Settings/SourceConnection.svelte', import.meta.url), 'utf8');
  const icon = readFileSync(new URL('../src/renderer/lib/components/Icons/PlugIcon.svelte', import.meta.url), 'utf8');
  assert.doesNotMatch(connection, /\{#key enabled\}|scale\(/);
  assert.match(connection, /enabled \? 'PlugConnected24' : 'PlugDisconnected24'/);
  assert.equal(icon.match(/d=\{shell\}/g)?.length, 2);
  assert.doesNotMatch(icon, /scale\(|\{#if connected\}/);
  assert.match(icon, /prefersReducedMotion\.current/);
});

test('the folder keeps its full hinge, diagonal cut and smooth lower corner throughout opening', () => {
  for (const progress of [0, 0.25, 0.5, 0.75, 1]) {
    const cover = folderCover(progress);
    assert.ok(cover.startsWith('M12.5 13.5H3.5'));
    const lines = [...cover.matchAll(/L([\d.]+) ([\d.]+)/g)].map(([, x, y]) => [Number(x), Number(y)]);
    const [, notch, top] = lines;
    assert.ok(top[0] > notch[0] && top[1] < notch[1], 'the cut must not flatten');
    // The cover has a half-unit stroke on either side of the path.
    assert.ok(folderBackMaskHeight(progress) < top[1] - 0.5, 'leave a gap all the way to the right');

    // The lower-right curve must continue along the slanted edge without a kink.
    const points = [...cover.matchAll(/([\d.]+) ([\d.]+)/g)].map(([, x, y]) => [Number(x), Number(y)]);
    const [side, bottom, control] = points.slice(-5);
    const cross = (bottom[0] - side[0]) * (control[1] - bottom[1])
      - (bottom[1] - side[1]) * (control[0] - bottom[0]);
    assert.ok(Math.abs(cross) < 1e-8);
  }
});

test('paper arcs into the bin and has no return keyframe while the lid closes', () => {
  const launch = paperPosition(0);
  const peak = paperPosition(0.35);
  const landing = paperPosition(1);
  assert.ok(launch.x < 0 && peak.y < launch.y && peak.x < landing.x);
  assert.equal(landing.x, 12);
  assert.ok(landing.y - 3.6 > 7, 'the entire ball must finish below the rim');
  assert.equal(paperFlight[0].offset, 0);
  assert.equal(paperFlight.at(-1).offset, 1, 'an implicit last frame would move the paper back to the origin');
  assert.ok(paperFlight.at(-1).transform.startsWith('translate(12px, 12px)'));
});
