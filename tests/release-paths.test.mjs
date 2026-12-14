import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { buildNativePackages } from '../scripts/build-native-packages.mjs';
import { sha256 } from '../scripts/release-lib.mjs';
import { checkReleaseBytes, containsPrivatePath, maskGtkExports, releaseEnvironment, verifyReleaseFiles } from '../scripts/release-paths.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const profile = ['D:', 'Users', 'Sample Developer', 'Music', 'test file.mid'].join('\\');

test('repository sources contain no personal paths', () => {
  const paths = execFileSync('git', ['ls-files', '-z', '--cached', '--others', '--exclude-standard'],
    { cwd: root, encoding: 'utf8' });
  const issues = [];
  for (const file of paths.split('\0').filter(Boolean)) {
    const path = join(root, file);
    if (!existsSync(path)) continue; // Pending deletions still appear in the index.
    const bytes = readFileSync(path);
    if (bytes.includes(0)) continue;
    let source = bytes.toString();
    if (file.endsWith('_tests.rs') || file.endsWith('.test.mjs')) {
      // Only the fictional profiles used to exercise path handling are exempt.
      source = source.replace(/[\\\/](?:users|home)[\\\/]+(?:Jane(?: |%20)Smith|María(?: 李)?|Other (?:User|Person)|alice|me|music)(?=[\\\/"'])/gi, '/fixture');
    }
    if (containsPrivatePath(source)) issues.push(file);
  }
  assert.deepEqual(issues, [], 'Remove local directories from these repository files');
});

test('release flags preserve caller options and remap workspace and toolchain paths containing spaces', () => {
  const cwd = resolve('project with spaces');
  const env = { CARGO_HOME: join(cwd, 'custom cargo'), RUSTUP_HOME: join(cwd, 'tools'), RUSTFLAGS: '-C opt-level=2' };
  const flags = releaseEnvironment(cwd, env).CARGO_ENCODED_RUSTFLAGS.split('\x1f');
  assert.deepEqual(flags.slice(0, 2), ['-C', 'opt-level=2']);
  for (const path of [homedir(), cwd, env.CARGO_HOME, env.RUSTUP_HOME]) {
    assert.ok(flags.some(flag => flag.startsWith('--remap-path-prefix=' + path + '=')));
  }
  const encoded = releaseEnvironment(cwd, { ...env, CARGO_ENCODED_RUSTFLAGS: '--cfg\x1ftest_flag' });
  assert.ok(encoded.CARGO_ENCODED_RUSTFLAGS.startsWith('--cfg\x1ftest_flag\x1f--remap-path-prefix='));
  assert.equal(env.CARGO_ENCODED_RUSTFLAGS, undefined);
});

test('release scanning finds escaped, URL-encoded and wide paths at unaligned offsets and block boundaries', () => {
  const fileUrl = pathToFileURL(profile, { windows: true }).href;
  assert.ok(!fileUrl.includes(' '));
  for (const path of [profile, profile.replaceAll('\\', '\\\\'), fileUrl,
    ['', 'home', 'someone', 'code'].join('/'), ['', 'Users', 'someone', 'Music'].join('/'), join(root, 'src')]) {
    assert.equal(containsPrivatePath(path), true);
  }
  const wide = Buffer.from(profile, 'utf16le');
  for (const bytes of [Buffer.from(profile), wide, Buffer.from(wide).swap16()]) {
    assert.equal(checkReleaseBytes(Buffer.concat([Buffer.alloc(1024 * 1024 - 7), bytes])), false);
  }
  assert.equal(checkReleaseBytes(Buffer.from('%LOCALAPPDATA%/Publisher/App https://example.org/users/name/info')), true);
});

test('release verification rejects a leaking file without logging its private path', async t => {
  const dir = mkdtempSync(join(tmpdir(), 'amp-path-check-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const file = join(dir, 'fixture.bin');
  writeFileSync(file, profile);
  await assert.rejects(verifyReleaseFiles([file]), error => {
    assert.match(error.message, /Release verification failed/);
    assert.ok(!error.message.includes(dir) && !error.message.includes('Sample Developer'));
    return true;
  });
});

test('GTK scanning masks only exact upstream SVG attributes and still checks the rest of the library', () => {
  const artist = ['', 'home', 'example', 'art'].join('/');
  const attribute = 'inkscape:export-filename="' + artist + '/icon.png"';
  const known = new Set([sha256(attribute)]);
  const gtk = Buffer.from('\x7fELF\0é\0' + attribute + '\0' + attribute + '\0');
  assert.equal(checkReleaseBytes(gtk), false);
  maskGtkExports(gtk, known);
  assert.equal(checkReleaseBytes(gtk), true);
  for (const extra of [attribute.replace('icon.png', 'private.png'), artist + '/file', profile]) {
    const bytes = Buffer.from('\x7fELF\0' + attribute + '\0' + extra);
    maskGtkExports(bytes, known);
    assert.equal(checkReleaseBytes(bytes), false);
  }
});

test('Ubuntu library names alone cannot bypass verification and diagnostics omit directories', async t => {
  const root = mkdtempSync(join(tmpdir(), 'amp-linux-package-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const [format, entry] of [
    ['.AppImage', 'squashfs-root/usr/lib/libgtk-3.so.0'],
    ['.deb', 'usr/lib/Auto MIDI Player/gstreamer-1.0/libgsttauriasset.so'],
    ['.AppImage', 'squashfs-root/usr/bin/auto-midi-player'],
  ]) {
    const file = join(root, entry);
    mkdirSync(dirname(file), { recursive: true });
    const bytes = Buffer.from('\x7fELF\0inkscape:export-filename="' + profile + '"');
    writeFileSync(file, bytes);
    await assert.rejects(verifyReleaseFiles([file], { root, format }), error => {
      assert.ok(error.message.includes(format.slice(1)) && error.message.includes(basename(file)));
      assert.ok(!error.message.includes(root) && !error.message.includes('Sample Developer'));
      return true;
    });
    assert.deepEqual(readFileSync(file), bytes);
  }
});

test('portable releases fail closed on a bad verification and debug builds retain their original flags', async () => {
  const args = ['--no-bundle', '--config', 'src-tauri/tauri.portable.conf.json'];
  const run = async (node, command, env) => {
    if (command.includes('--debug')) assert.equal(env, process.env);
    else assert.ok(env.CARGO_ENCODED_RUSTFLAGS.includes('--remap-path-prefix='));
    return { status: 0 };
  };
  const verify = async () => { throw new Error('failed inspection'); };
  await assert.rejects(buildNativePackages(args, { run, verify }), /failed inspection/);
  assert.equal(await buildNativePackages([...args, '--debug'], { run, verify }), 0);
});
