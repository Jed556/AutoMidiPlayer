import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { desktopBuildArgs } from '../scripts/build-native-packages.mjs';
import { checkOfflineConversion, desktopLaunch, desktopTestEnvironment, smokeDesktop } from '../scripts/test-desktop-packages.mjs';
import { bundleTargets } from '../scripts/package-release.mjs';
import { engineId, probeWorker, stagedWorker, transcriberWorkDir } from '../scripts/transcriber-package.mjs';
import { matchesMachine, verifyConverterPackage } from '../scripts/verify-desktop-package.mjs';

const windows = 'x86_64-pc-windows-msvc';
const linux = 'x86_64-unknown-linux-gnu';
const arm = 'aarch64-apple-darwin';
const intel = 'x86_64-apple-darwin';
const config = 'src-tauri/tauri.transcriber.conf.json';

test('Actions keeps the worker outside the Rust cache and runs CTest against that build', async () => {
  assert.equal(transcriberWorkDir({}), 'target/transcription');
  const workspace = transcriberWorkDir({ GITHUB_ACTIONS: 'true' });
  assert.equal(workspace, 'dist/transcriber-build');
  const workflow = await readFile(new URL('../.github/workflows/transcription.yml', import.meta.url), 'utf8');
  assert.ok(workflow.includes(`ctest --test-dir ${workspace}/build -R windows-gguf-reader`));
});

test('Windows worker staging rejects a damaged compiler archive before extraction', async t => {
  const folder = await mkdtemp(join(tmpdir(), 'amp-llvm-'));
  t.after(() => rm(folder, { recursive: true, force: true }));
  await writeFile(join(folder, 'LLVM-22.1.8-win64.exe'), 'incomplete download');
  const result = spawnSync(process.execPath, [resolve('scripts/stage-windows-llvm.mjs'), folder], {
    encoding: 'utf8', env: { ...process.env, PATH: '' },
  });
  assert.equal(result.status, 1);
  assert.match(result.stderr, /Wrong LLVM archive digest/);
});

test('desktop and portable builds stage a clean checkout once, then reuse the selected backend', async () => {
  const manifest = JSON.parse(await readFile(config, 'utf8'));
  assert.deepEqual(manifest.bundle.externalBin, ['binaries/amp-muscriptor']);
  const builds = [];
  const probes = [];
  const hooks = {
    has: () => builds.length > 0,
    run: (program, args) => {
      if (program === 'rustc') return 'host: ' + windows + '\r\n';
      builds.push(args);
    },
    probe: path => probes.push(path),
  };
  const tail = ['--target', windows, '--config', 'dist/signing.json', '--', '--locked', '--offline'];
  assert.deepEqual(desktopBuildArgs(tail, hooks), ['--config', config, ...tail]);
  assert.deepEqual(builds, [[resolve('scripts/build-transcriber.mjs'), '--worker-only', '--offline']]);
  const portable = ['--no-bundle', '--config', 'src-tauri/tauri.portable.conf.json', ...tail];
  assert.deepEqual(desktopBuildArgs(portable, hooks), ['--config', config, ...portable]);
  const custom = ['--config=' + config, ...tail];
  assert.deepEqual(desktopBuildArgs(custom, hooks), custom);
  assert.equal(builds.length, 1);
  assert.deepEqual(desktopBuildArgs(['--debug'], hooks), ['--debug']);
  assert.deepEqual(probes, Array(3).fill(stagedWorker(process.cwd(), windows)));
});

test('helper validation needs a compatible protocol, CPU fallback and instrument list without weights', () => {
  const replies = {
    '--engine-id': engineId, '--devices': '0  Vulkan  GPU\n1  CPU  CPU', '--instruments': 'acoustic_piano\ndrums',
    '--session-features': 'preload interruptible-pause',
    '--runtime': engineId + '\nacoustic_piano drums \n0  Vulkan  GPU\n1  CPU  CPU',
  };
  const probe = output => probeWorker('/package/amp-muscriptor', (path, [arg]) => {
    assert.equal(path, '/package/amp-muscriptor');
    return output[arg] + '\r\n';
  });
  probe(replies);
  assert.throws(() => probe({ ...replies, '--engine-id': 'muscriptor/stale/amp-2' }), /Incompatible/);
  assert.throws(() => probe({ ...replies, '--session-features': '' }), /preloading/);
  assert.throws(() => probe({ ...replies, '--session-features': 'preload' }), /interruptible pause/);
  assert.throws(() => probeWorker('/package/amp-muscriptor', (_path, [arg]) => {
    if (arg === '--session-features') throw new Error('unknown argument');
    return replies[arg];
  }), /preloading.*build:transcriber/);
  assert.throws(() => probe({ ...replies, '--devices': '0  Vulkan  GPU' }), /CPU fallback/);
  assert.throws(() => probe({ ...replies, '--instruments': 'drums' }), /instrument list/);
  assert.throws(() => probe({ ...replies, '--runtime': '' }), /Incompatible worker session/);
});

test('package launches isolate app data and skip the system URL handler without changing the build environment', () => {
  const source = {
    HOME: '/original', AMP_SKIP_PROTOCOL_REGISTRATION: '0', TAURI_SIGNING_PRIVATE_KEY: 'test',
    APPLE_CERTIFICATE: 'test', AMP_WINDOWS_SIGNER: 'test',
  };
  const home = resolve('temporary-profile');
  const env = desktopTestEnvironment(home, source);
  for (const key of ['HOME', 'LOCALAPPDATA', 'APPDATA', 'USERPROFILE', 'XDG_DATA_HOME']) {
    assert.equal(env[key], home);
  }
  assert.equal(env.WEBVIEW2_USER_DATA_FOLDER, join(home, 'webview'));
  assert.equal(env.AMP_SKIP_PROTOCOL_REGISTRATION, '1');
  for (const key of ['TAURI_SIGNING_PRIVATE_KEY', 'APPLE_CERTIFICATE', 'AMP_WINDOWS_SIGNER']) {
    assert.ok(!(key in env));
  }
  assert.equal(source.HOME, '/original');
  assert.equal(source.AMP_SKIP_PROTOCOL_REGISTRATION, '0');
});

test('AppImage verification goes through AppRun so WebKit can find its child processes', () => {
  const root = resolve('temporary unpack', 'squashfs-root');
  const home = resolve('isolated home');
  const app = join(root, 'usr', 'bin', 'auto-midi-player');
  const launch = desktopLaunch(app, '.AppImage', home, {});
  assert.equal(launch.executable, join(root, 'AppRun'));
  assert.equal(launch.options.cwd, root);
  assert.equal(launch.options.env.APPDIR, root);
  assert.equal(launch.options.env.HOME, home);
  assert.equal(launch.options.env.AMP_SKIP_PROTOCOL_REGISTRATION, '1');
  const deb = desktopLaunch(app, '.deb', home, {});
  assert.equal(deb.executable, app);
  assert.equal(deb.options.cwd, join(root, 'usr', 'bin'));
  assert.equal(deb.options.env.APPDIR, undefined);
});

test('a stale desktop build cannot replace the system protocol handler during verification', async t => {
  const folder = await mkdtemp(join(tmpdir(), 'amp-old-desktop-'));
  t.after(() => rm(folder, { recursive: true, force: true }));
  const app = join(folder, 'old-build');
  await writeFile(app, 'no isolated launch support');
  await assert.rejects(smokeDesktop(app, '.zip'), /Rebuild .* isolated launch/);
});

test('offline package verification uses the extracted worker and an explicit generated fixture', () => {
  const app = resolve('unpacked', 'usr/bin/auto-midi-player');
  const calls = [];
  const run = (...args) => calls.push(args);
  const env = { AMP_TRANSCRIBER_CATALOG: 'test/catalog.json', AMP_CONVERTER_PROBE: 'unrelated.wav' };
  checkOfflineConversion(app, env, run);
  assert.throws(() => checkOfflineConversion(app, { AMP_PACKAGE_PROBE: 'tone.wav' }, run), /CATALOG/);
  checkOfflineConversion(app, { ...env, AMP_PACKAGE_PROBE: 'tone.wav' }, run);
  assert.equal(calls.length, 1);
  const [program, args, options] = calls[0];
  assert.equal(program, 'cargo');
  assert.ok(args.includes('--offline') && args.includes('--ignored'));
  assert.equal(options.env.AMP_CONVERTER_PROBE, 'tone.wav');
  assert.equal(options.env.AMP_PACKAGED_CONVERTER_DIR, resolve('unpacked/usr/bin'));
  assert.equal(options.env.AMP_TRANSCRIBER_CATALOG, env.AMP_TRANSCRIBER_CATALOG);
});

function executable(target) {
  const bytes = Buffer.alloc(128);
  if (target === windows) {
    bytes.write('MZ');
    bytes.writeUInt32LE(80, 60);
    bytes.write('PE', 80);
    bytes.writeUInt16LE(0x8664, 84);
  } else if (target === linux) {
    bytes.write('\x7fELF\x02\x01');
    bytes.writeUInt16LE(62, 18);
  } else {
    bytes.writeUInt32LE(0xfeedfacf);
    bytes.writeUInt32LE(target === arm ? 0x0100000c : 0x01000007, 4);
  }
  return bytes;
}

test('release validation checks machine type even if a different architecture can launch', () => {
  const targets = [windows, linux, arm, intel];
  for (const target of targets) {
    for (const other of targets) assert.equal(matchesMachine(executable(other), target), target === other);
    assert.equal(matchesMachine(Buffer.from('MZ'), target), false);
  }
  const invalid = executable(windows);
  invalid.writeUInt32LE(0xffffffff, 60);
  assert.equal(matchesMachine(invalid, windows), false);
});

for (const target of [windows, linux, arm, intel]) {
  const formats = bundleTargets(target).map(item => item.suffix);
  if (target === windows) formats.push('.zip');
  for (const format of formats) {
    test(target + ' ' + format + ' checks the extracted app, worker, signatures and weight-free layout', async t => {
      const root = await mkdtemp(join(tmpdir(), 'amp-bundle-'));
      t.after(() => rm(root, { recursive: true, force: true }));
      const mac = target.endsWith('darwin');
      const folder = mac ? 'Auto MIDI Player.app/Contents/MacOS' :
        target === windows ? '' : format === '.deb' ? 'usr/bin' : 'squashfs-root/usr/bin';
      const directory = join(root, folder);
      const extension = target === windows ? '.exe' : '';
      const worker = join(directory, 'amp-muscriptor' + extension);
      const app = join(directory, target === linux ? 'auto-midi-player' : 'Auto MIDI Player' + extension);
      await mkdir(directory, { recursive: true });
      for (const path of [app, worker]) await writeFile(path, executable(target));
      const calls = [];
      const probes = [];
      const resources = mac ? join(root, 'Auto MIDI Player.app/Contents/Resources')
        : target === linux ? join(directory, '../lib/auto-midi-player') : root;
      const soundfonts = ['GeneralUser GS.sf2', 'GeneralUser GS-LICENSE.txt', 'Roland GM.sf2']
        .map(name => join(resources, 'resources/soundfonts', name));
      const launcher = [];
      if (format === '.AppImage') {
        await assert.rejects(verifyConverterPackage(root, format, target, [app, worker, ...soundfonts]), /AppRun/);
        launcher.push(join(root, 'squashfs-root', 'AppRun'));
      }
      const check = (files, assets = soundfonts) => verifyConverterPackage(root, format, target, [...files, ...assets, ...launcher], {
        probe: path => probes.push(path), thumbprint: 'fixture',
        run: (program, args, options) => calls.push([program, args.at(-1), options.env?.AMP_SIGNED_FILE]),
      });
      assert.deepEqual(await check([app, worker]), { app, worker });
      if (mac) {
        assert.deepEqual(calls, [['codesign', worker, undefined], ['codesign', join(root, 'Auto MIDI Player.app'), undefined]]);
      } else if (target === windows) {
        assert.deepEqual(calls.map(([name, , path]) => [name, path]), [['pwsh', app], ['pwsh', worker]]);
      } else assert.deepEqual(calls, []);
      await assert.rejects(check([app]), /beside/);
      await assert.rejects(check([app, join(root, 'resources', 'amp-muscriptor' + extension)]), /beside/);
      await assert.rejects(check([app, worker], soundfonts.slice(1)), /missing GeneralUser GS/);
      await assert.rejects(check([app, worker, join(root, 'source.gguf')]), /weights/);
      await assert.rejects(check([app, worker, join(root, 'download.GGUF.part')]), /weights/);
      await assert.rejects(check([app, worker, join(root, 'Models/Default/manifest.json')]), /Models/);
      await assert.rejects(check([app, worker, join(root, 'binaries', 'amp-muscriptor-' + target + extension)]), /one transcription/);
      await writeFile(worker, executable(target === arm ? intel : arm));
      await assert.rejects(check([app, worker]), /architecture/);
      assert.deepEqual(probes, [worker]);
    });
  }
}
