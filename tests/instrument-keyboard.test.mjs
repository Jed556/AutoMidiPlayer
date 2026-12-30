import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createPianoRows, createPianoSlots, hasInGameInstrumentLayout, pianoPalette, instrumentPresses, pianoRange } from '../src/renderer/lib/utils/instrumentKeyboard.ts';
import { TRACK_COLORS } from '../src/renderer/lib/utils/musicConstants.ts';
import { instrumentChordMode, instrumentNotes, instrumentKeyRows, instrumentKeyPairs, instrumentLayoutStyle, instrumentPageKeyRows, normalizeKeyboardLayout } from '../src/shared/utils/instrumentLayout.ts';

const instrument = path => {
  const raw = JSON.parse(readFileSync(new URL(`../src-tauri/resources/defaults/Games/${path}`, import.meta.url), 'utf8'));
  return { ...raw, notes: instrumentNotes(raw) };
};
const displayedPitches = slots => slots.flatMap(slot => [slot.white?.pitch, slot.sharp?.pitch])
  .filter(pitch => pitch !== undefined).sort((a, b) => a - b);

test('white and black keys use the playing track index, including sparse tracks and explicit colors', () => {
  const style = pianoPalette([{ index: 0, color: '#231045' }, { index: 7 }], '#F97316');
  const { pitchOwners: presses } = instrumentPresses([{ pitch: 60, trackId: 0 }, { pitch: 61, trackId: 0 }, { pitch: 63, trackId: 7 }], [60, 65]);
  assert.deepEqual(style(presses.get(60)), { color: '#231045', text: '#ffffff' });
  assert.deepEqual(style(presses.get(61)), style(presses.get(60)));
  assert.equal(style(presses.get(63)).color, TRACK_COLORS[7]);
  assert.deepEqual(style(presses.get(65)), { color: '#F97316', text: '#000000' });
  assert.equal(style(presses.get(67)), undefined);
});

test('single tracks and live input follow the accent without replacing assigned colors', () => {
  for (const accent of ['#0078D4', '#F97316']) {
    const style = pianoPalette([{ index: 4 }], accent);
    assert.equal(style(4).color, accent);
    assert.equal(style(null).color, accent);
    assert.equal(style(99).color, accent);
    assert.equal(pianoPalette([{ index: 4, color: '#1DB954' }], accent)(4).color, '#1DB954');
  }
});

test('overlapping notes have a stable color owner regardless of backend snapshot order', () => {
  const first = { pitch: 60, trackId: 0 };
  const second = { pitch: 60, trackId: 2 };
  assert.equal(instrumentPresses([first, second], []).pitchOwners.get(60), 2);
  assert.equal(instrumentPresses([second, first], []).pitchOwners.get(60), 2);
  assert.equal(instrumentPresses([first], []).pitchOwners.get(60), 0);
});

test('88- and 61-key pianos retain every key and use their real range', () => {
  for (const [count, range, whiteCount] of [[88, 'A0 – C8', 52], [61, 'C2 – C7', 36]]) {
    const piano = instrument(`Roblox/Instruments/Pianos/Piano${count}Key.json`);
    const slots = createPianoSlots(piano.notes);
    assert.equal(slots.length, whiteCount);
    assert.deepEqual(displayedPitches(slots), piano.notes);
    assert.equal(pianoRange(piano.notes), range);
    assert.equal(hasInGameInstrumentLayout(piano), false);
  }
});

test('BPSR paged piano levels resolve exact ranges, pages, and per-page key bindings', () => {
  const layout = normalizeKeyboardLayout(JSON.parse(readFileSync(
    new URL('../src-tauri/resources/defaults/KeyboardLayouts/BPSR_QWERTY_Piano.json', import.meta.url),
    'utf8',
  )));
  for (const [file, count, range, pageCount] of [
    ['PianoLv1.json', 24, 'C3 – B4', 0],
    ['PianoLv2.json', 48, 'C3 – B6', 2],
    ['PianoLv3.json', 75, 'A0 – B6', 3],
    ['PianoLv4.json', 88, 'A0 – C8', 3],
  ]) {
    const piano = instrument(`Blue Protocol Star Resonance/Instruments/Pianos/${file}`);
    assert.equal(piano.notes.length, count);
    assert.equal(pianoRange(piano.notes), range);
    assert.equal(piano.pages?.length ?? 0, pageCount);
    assert.equal(hasInGameInstrumentLayout(piano), false);
    assert.equal(instrumentKeyPairs(piano, layout).length, count);
  }
  const lv4 = instrument('Blue Protocol Star Resonance/Instruments/Pianos/PianoLv4.json');
  const f1Keys = instrumentPageKeyRows(lv4, layout, 0).flat().filter(Boolean);
  const f2Keys = instrumentPageKeyRows(lv4, layout, 1).flat().filter(Boolean);
  const f3Keys = instrumentPageKeyRows(lv4, layout, 2).flat().filter(Boolean);
  assert.equal(f1Keys.find(k => k.pitch === 21)?.label, 'n');
  assert.equal(f2Keys.find(k => k.pitch === 48)?.label, 'z');
  assert.equal(f2Keys.find(k => k.pitch === 80)?.label, '[');
  assert.equal(f2Keys.find(k => k.pitch === 82)?.label, ']');
  assert.equal(f3Keys.find(k => k.pitch === 84)?.label, 'z');
  assert.equal(f3Keys.find(k => k.pitch === 108)?.label, 'q');
});

test('custom chromatic grids keep their in-game view and their exact piano notes', () => {
  const piano = instrument('Heartopia/Instruments/Pianos/Piano37Key.json');
  assert.equal(hasInGameInstrumentLayout(piano), true);
  assert.equal(pianoRange(piano.notes), 'C3 – C6');
  assert.deepEqual(displayedPitches(createPianoSlots(piano.notes)), [...piano.notes].sort((a, b) => a - b));
});

test('sparse scales retain isolated sharps and add no unsupported natural keys', () => {
  const lyre = instrument('Genshin Impact/Instruments/Lyres/VintageLyre.json');
  assert.equal(hasInGameInstrumentLayout(lyre), true);
  assert.equal(pianoRange(lyre.notes), 'C3 – A#5');
  const slots = createPianoSlots(lyre.notes);
  assert.deepEqual(displayedPitches(slots), [...lyre.notes].sort((a, b) => a - b));
  assert.ok(slots.some(slot => !slot.white && slot.sharp));
});

test('empty, repeated, unsorted, and black-only note sets remain well-defined', () => {
  assert.deepEqual(createPianoSlots([]), []);
  assert.equal(pianoRange([]), '');
  assert.equal(pianoRange([61]), 'C#4');
  assert.deepEqual(displayedPitches(createPianoSlots([63, 61, 61, 70])), [61, 63, 70]);
  assert.equal(hasInGameInstrumentLayout(null), false);
  assert.equal(hasInGameInstrumentLayout({ type: 'drum8' }), true);
});

test('piano rows wrap at C without dropping or repeating keys across viewport widths', () => {
  const piano = instrument('Roblox/Instruments/Pianos/Piano88Key.json');
  const slots = createPianoSlots(piano.notes);
  for (const width of [320, 640, 960, 1440]) {
    const rows = createPianoRows(slots, width);
    assert.deepEqual(rows.flat(), slots);
    assert.deepEqual(displayedPitches(rows.flat()), piano.notes);
    assert.ok(rows.every(row => row.length <= Math.max(7, Math.floor((width - 26) / 26))));
    assert.ok(rows.slice(1).every(row => row[0].white?.isC));
  }
  assert.equal(createPianoRows(slots, 1440).length, 1);
  assert.ok(createPianoRows(slots, 640).length > 1);
});

test('row wrapping supports sparse scales and keeps a closing C when it fits', () => {
  assert.deepEqual(createPianoRows([], 0), []);
  const octave = createPianoSlots(Array.from({ length: 13 }, (_, index) => 60 + index));
  assert.deepEqual(createPianoRows(octave, 260), [octave]);
  const sparse = createPianoSlots(Array.from({ length: 17 }, (_, index) => index * 3 + 1));
  const rows = createPianoRows(sparse, 0);
  assert.deepEqual(rows.flat(), sparse);
  assert.ok(rows.every(row => row.length > 0 && row.length <= 7));
});

const layout = name => normalizeKeyboardLayout(JSON.parse(readFileSync(new URL(`../src-tauri/resources/defaults/KeyboardLayouts/${name}.json`, import.meta.url), 'utf8')));

test('shared chord detection uses the instrument mode and its selected layout bindings', () => {
  const guitar = instrument('Neverness to Everness/Instruments/Strings/Guitar.json');
  const ukulele = instrument('Genshin Impact/Instruments/Strings/Ukulele.json');
  assert.equal(instrumentChordMode(guitar, layout('NTE_Chord_Wheel')), 'wheel');
  assert.equal(instrumentChordMode(guitar, layout('NTE_QWERTY_Guitar')), null);
  const pads = layout('Genshin_QWERTY_Chords');
  assert.equal(instrumentChordMode(ukulele, layout('Genshin_QWERTY_Melody')), null);
  assert.equal(instrumentChordMode(ukulele, pads), 'pads');
  const { chordMode: _mode, ...legacyUkulele } = ukulele;
  assert.equal(instrumentChordMode(legacyUkulele, pads), 'pads');
  const both = { ...pads, chordWheel: layout('NTE_Chord_Wheel').chordWheel };
  assert.equal(instrumentChordMode(ukulele, both), 'pads');
  assert.equal(instrumentChordMode({ ...ukulele, chordMode: 'wheel' }, both), 'wheel');
  assert.equal(instrumentChordMode({ ...guitar, supportsChords: false }, layout('NTE_Chord_Wheel')), null);
  assert.equal(instrumentChordMode(ukulele, { ...pads, chordKeys: [] }), null);
});

test('Genshin stringed instruments combine keyboard and chord modes in a single definition', () => {
  for (const file of ['Ukulele', 'LingeringEuphonia']) {
    const inst = instrument(`Genshin Impact/Instruments/Strings/${file}.json`);
    assert.equal(inst.notes.length, 14);
    assert.equal(inst.keys.length, 2);
    assert.deepEqual(inst.keyboardLayouts, ['Genshin_QWERTY_Melody']);
    assert.deepEqual(inst.chordLayouts, ['Genshin_QWERTY_Chords']);
    assert.deepEqual(inst.fretLayouts, []);
    assert.equal(inst.chordMode, 'pads');
    assert.equal(instrumentChordMode(inst, layout('Genshin_QWERTY_Melody')), null);
    assert.equal(instrumentChordMode(inst, layout('Genshin_QWERTY_Chords')), 'pads');
    assert.equal(instrumentKeyPairs(inst, layout('Genshin_QWERTY_Melody')).length, 14);
    assert.deepEqual(instrumentKeyPairs(inst, layout('Genshin_QWERTY_Chords')), []);
    assert.deepEqual(inst.chords.map(chord => chord.name), ['C', 'Dm', 'Em', 'F', 'G', 'Am', 'G7']);
  }
});

test('Heartopia matrices preserve the configured rows and QWERTY bindings', () => {
  for (const [file, binding, sizes] of [
    ['Piano2Row', 'Heartopia_QWERTY_2Row', [8, 7]],
    ['Piano3Row', 'QWERTY_15Keys', [5, 5, 5]],
    ['Piano22Key', 'Heartopia_QWERTY_22Key', [8, 7, 7]],
    ['Piano37Key', 'Heartopia_QWERTY_37Key', [13, 12, 12]],
  ]) {
    const piano = instrument(`Heartopia/Instruments/Pianos/${file}.json`);
    const keyboard = layout(binding);
    const rows = instrumentKeyRows(piano, keyboard);
    assert.equal(instrumentLayoutStyle(piano), 'heartopia');
    assert.deepEqual(rows.map(row => row.length), sizes);
    assert.deepEqual(rows.flat().map(key => key.pitch), piano.notes);
    assert.deepEqual(rows.flat().map(key => key.label), keyboard.keys);
    assert.equal(rows.flat().filter(key => key.sharp).length, file === 'Piano37Key' ? 15 : 0);
  }
  const piano = instrument('Heartopia/Instruments/Pianos/Piano37Key.json');
  const rows = instrumentKeyRows(piano, layout('Heartopia_QWERTY_37Key'));
  assert.deepEqual(rows.map(row => [row[0].pitch, row[0].label]), [[72, 'q'], [60, 'z'], [48, ',']]);
  assert.equal(rows[0].at(-1).label, 'i');
});

test('matrix spacers never shift labels, and playback shares the displayed mapping', () => {
  const piano = { id: 'spaced', name: 'Spaced', layoutStyle: 'heartopia', keys: [[60, null, 61], [72, 73]] };
  const keyboard = normalizeKeyboardLayout({ id: 'qwerty', name: 'QWERTY', keys: [['q', null, 'Q'], ['w', 'W']] });
  const rows = instrumentKeyRows(piano, keyboard);
  assert.equal(rows[0][1], null);
  assert.equal(rows[0][2].label, 'Q');
  assert.deepEqual(instrumentKeyPairs(piano, keyboard), [[60, 'q'], [61, 'Q'], [72, 'w'], [73, 'W']]);
  assert.deepEqual(instrumentNotes(piano), [60, 61, 72, 73]);
});

test('visual style can be chosen independently of note count or instrument type', () => {
  const notes = Array.from({ length: 15 }, (_, index) => 60 + index);
  assert.equal(instrumentLayoutStyle({ name: 'Custom', type: 'diatonic15', layoutStyle: 'genshin', notes }), 'genshin');
  assert.equal(instrumentLayoutStyle({ name: 'Custom', type: 'chromatic37', layoutStyle: 'sky', notes }), 'sky');
  assert.equal(hasInGameInstrumentLayout({ layoutStyle: 'none' }), false);
  assert.equal(hasInGameInstrumentLayout({ layoutStyle: 'heartopia', type: 'piano88' }), true);
  const legacy = { name: 'Legacy', notes: [60, 61, 62] };
  assert.deepEqual(instrumentKeyPairs(legacy, { keys: ['q', 'Q', 'w'] }), [[60, 'q'], [61, 'Q'], [62, 'w']]);
});

test('short windows keep the final octave on the second row to make rendered keys larger', () => {
  const piano = instrument('Roblox/Instruments/Pianos/Piano88Key.json');
  const slots = createPianoSlots(piano.notes);
  const tallRows = createPianoRows(slots, 640, { height: 420, stageWidth: 720 });
  const shortRows = createPianoRows(slots, 640, { height: 224, stageWidth: 720 });
  assert.equal(tallRows.length, 3);
  assert.equal(shortRows.length, 2);
  assert.equal(shortRows[1][0].white.name, 'C4');
  assert.equal(shortRows[1].at(-1).white.name, 'C8');
  assert.deepEqual(shortRows.flat(), slots);
  const renderedWidth = rows => (720 - 26) / (Math.max(...rows.map(row => row.length)) + 0.28)
    * Math.min(640 / 720, 224 / (24 + rows.length * 116 + (rows.length - 1) * 10));
  assert.ok(renderedWidth(shortRows) > renderedWidth(tallRows) * 1.15);
});

test('height-aware wrapping preserves every note and C boundaries while resizing', () => {
  for (const count of [61, 88]) {
    const piano = instrument(`Roblox/Instruments/Pianos/Piano${count}Key.json`);
    const slots = createPianoSlots(piano.notes);
    for (const width of [320, 640, 960, 1440]) {
      for (const height of [160, 224, 420]) {
        const rows = createPianoRows(slots, width, { height, stageWidth: Math.max(720, width) });
        assert.deepEqual(rows.flat(), slots);
        assert.ok(rows.slice(1).every(row => row[0].white?.isC));
      }
    }
  }
});

test('Petit Planet instruments support Recorder, Guitar chords, and 2-pad stage percussion', () => {
  const recorder = instrument('Petit Planet/Instruments/Winds/Recorder.json');
  const guitar = instrument('Petit Planet/Instruments/Strings/Guitar.json');
  const qwerty = layout('PetitPlanet_QWERTY');
  const chords = layout('PetitPlanet_QWERTY_Chords');

  assert.equal(hasInGameInstrumentLayout(recorder), true);
  assert.deepEqual(instrumentKeyPairs(recorder, qwerty), [
    [60, 'a'], [62, 's'], [64, 'd'], [65, 'f'], [67, 'j'], [69, 'k'], [71, 'l'],
  ]);
  assert.equal(instrumentChordMode(guitar, chords), 'pads');
  assert.deepEqual(guitar.chords.map(chord => chord.name), ['C', 'Dm', 'Em', 'F', 'G', 'Am', 'G7']);

  const percussion = layout('PetitPlanet_QWERTY_Percussion');
  for (const file of ['Maracas.json', 'SnareDrum.json']) {
    const drum = instrument(`Petit Planet/Instruments/Percussion/${file}`);
    assert.equal(hasInGameInstrumentLayout(drum), true);
    assert.equal(instrumentLayoutStyle(drum), 'drums');
    assert.ok(!drum.pages?.length);
    assert.deepEqual(instrumentKeyPairs(drum, percussion), [[60, 'f'], [67, 'j']]);
  }
});
