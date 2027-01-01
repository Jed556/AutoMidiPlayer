// Local or workflow_dispatch verification. Build with a throwaway updater key,
// exercise the same staging checks as release CI and never publish artifacts.
import { execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { rm } from 'node:fs/promises';
import { once } from 'node:events';
import { createReadStream, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';

const scratch = resolve('target/desktop-verification');
const windows = process.platform === 'win32';
const apple = process.platform === 'darwin';

function isolatedEnvironment(source = process.env) {
  const env = { ...source };
  for (const name of Object.keys(env)) {
    if (/^(?:TAURI_SIGNING_|APPLE_|AMP_WINDOWS_SIGNER|AMP_UPDATER_PUBLIC_KEY|AMP_RELEASE_BUILD)/.test(name)) delete env[name];
  }
  if (windows) env.__COMPAT_LAYER = 'RunAsInvoker';
  return env;
}

// A desktop job always starts without weights. The optional second check uses
// a generated recording, the extracted worker and a throwaway model directory.
export function checkOfflineConversion(app, env, run = execFileSync) {
  if (!env.AMP_PACKAGE_PROBE) return;
  if (!env.AMP_TRANSCRIBER_CATALOG) throw Error('Set AMP_TRANSCRIBER_CATALOG for the offline test');
  run('cargo', ['test', '--locked', '--offline', '-p', 'auto-midi-player', '--lib',
    'real_desktop_conversion_uses_only_the_linked_file_and_saved_model',
    '--', '--ignored', '--nocapture', '--test-threads=1'], {
    stdio: 'inherit',
    env: { ...env, AMP_PACKAGED_CONVERTER_DIR: dirname(app), AMP_CONVERTER_PROBE: env.AMP_PACKAGE_PROBE },
  });
}

async function prepareProbe(folder, env, download) {
  if (download) {
    const manifest = readFileSync('src-tauri/src/converter/models/muscriptor-manifest.json');
    const model = JSON.parse(manifest).models.find(item => item.id === 'medium');
    if (model?.fileName !== 'muscriptor-medium-f16.gguf' || !model.downloadUrl.startsWith(
      'https://huggingface.co/DamRsn/muscriptor-gguf/resolve/')) throw Error('Invalid default Medium catalog');
    console.log(model.license.attribution, model.license.id, model.license.url);
    env.AMP_TRANSCRIBER_CATALOG = join(folder, 'manifest.json');
    writeFileSync(env.AMP_TRANSCRIBER_CATALOG, manifest, { flag: 'wx' });
    const path = join(folder, model.fileName);
    execFileSync('curl', ['-fsSL', '--proto', '=https', '--retry', '3', '--max-time', '600',
      '--max-filesize', String(model.bytes), '-o', path, model.downloadUrl], { stdio: 'inherit' });
    const hash = createHash('sha256');
    for await (const bytes of createReadStream(path)) hash.update(bytes);
    if (hash.digest('hex') !== model.sha256) throw Error('Failed to verify Medium');
  } else if (!env.AMP_TRANSCRIBER_CATALOG || !existsSync(env.AMP_TRANSCRIBER_CATALOG)) {
    throw Error('--with-medium needs AMP_TRANSCRIBER_CATALOG pointing at a local manifest with Medium beside it');
  }
  env.AMP_PACKAGE_PROBE = join(folder, 'probe.wav');
  execFileSync('cargo', ['run', '--locked', '-p', 'amp-core', '--example', 'transcription_probe',
    '--', env.AMP_PACKAGE_PROBE, '--drums', '--seconds', '7'], { env, stdio: 'inherit' });
}

export function desktopTestEnvironment(home, source) {
  return {
    ...isolatedEnvironment(source), HOME: home, LOCALAPPDATA: home, APPDATA: home, USERPROFILE: home,
    XDG_DATA_HOME: home, XDG_CACHE_HOME: join(home, 'cache'), XDG_CONFIG_HOME: join(home, 'config'),
    WEBVIEW2_USER_DATA_FOLDER: join(home, 'webview'),
    AMP_SKIP_PROTOCOL_REGISTRATION: '1',
  };
}

// linuxdeploy patches WebKit helpers relative to the AppImage runtime.
// Keep the inner executable for binary verification and worker lookup.
export function desktopLaunch(app, format, home, source) {
  const env = desktopTestEnvironment(home, source);
  let executable = app;
  if (format === '.AppImage') {
    env.APPDIR = resolve(dirname(app), '../..');
    executable = join(env.APPDIR, 'AppRun');
  }
  return { executable, options: { cwd: dirname(executable), windowsHide: true, env, stdio: 'inherit' } };
}

// The first launch must initialize an independent profile with zero weights.
// Fresh profiles stop at onboarding before settings.json or the library
// are created. The default configuration is written before that gate.
export async function smokeDesktop(app, format) {
  // Refuse stale executables that would register themselves on this host.
  if (!readFileSync(app).includes('AMP_SKIP_PROTOCOL_REGISTRATION')) {
    throw Error('Rebuild ' + format + ' with isolated launch support before starting it');
  }
  mkdirSync(scratch, { recursive: true });
  const home = mkdtempSync(join(scratch, 'profile-'));
  const { executable, options } = desktopLaunch(app, format, home);
  const profile = join(home, apple ? 'Library/Application Support' : '', 'Jed556/AutoMIDIPlayer');
  const child = spawn(executable, [], options);
  const stopped = new Promise(done => child.once('close', done));
  try {
    await once(child, 'spawn');
    const defaults = join(profile, 'configuration.json');
    const deadline = Date.now() + 60000;
    while (!existsSync(defaults) && child.exitCode === null && Date.now() < deadline) await delay(250);
    await delay(3000);
    if (child.exitCode !== null || child.signalCode !== null || !existsSync(defaults)) {
      throw Error(format + ' did not initialize a clean desktop profile');
    }
    const entries = Object.keys(JSON.parse(readFileSync(defaults, 'utf8')));
    if (!entries.some(path => path.startsWith('Games/')) || !entries.some(path => path.startsWith('KeyboardLayouts/'))) {
      throw Error(format + ' did not load its bundled defaults');
    }
    if (readdirSync(profile, { recursive: true }).some(name => /\.gguf(?:\.part)?$/i.test(name))) {
      throw Error('First launch must not download weights');
    }
    console.log('Clean profile initialized without weights:', format);
  } finally {
    if (child.pid && child.exitCode === null && child.signalCode === null) {
      child.kill('SIGKILL');
      await stopped;
    }
    // WebView2 can still flush profile files after the parent exits. Retry
    // asynchronous removal when the browser briefly repopulates a directory.
    await rm(home, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
  }
  checkOfflineConversion(app, isolatedEnvironment());
}

async function main() {
  mkdirSync(scratch, { recursive: true });
  const folder = mkdtempSync(join(scratch, 'packages-'));
  const env = { ...isolatedEnvironment(), AMP_RELEASE_OUTPUT: folder };
  const node = (args, stdio = 'inherit') => execFileSync(process.execPath, args, { env, stdio, windowsHide: true });
  const download = process.argv.includes('--download-medium');
  const key = join(folder, 'temporary.key');
  const config = join(folder, 'updater.json');
  const target = execFileSync('rustc', ['-vV'], { encoding: 'utf8' }).match(/^host: ([\w-]+)/m)?.[1];
  if (!target) throw Error('Missing native Rust target');
  const { version } = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8'));
  try {
    delete env.AMP_PACKAGE_PROBE;
    if (download || process.argv.includes('--with-medium')) await prepareProbe(folder, env, download);
    node(['node_modules/@tauri-apps/cli/tauri.js', 'signer', 'generate', '--ci', '-w', key], 'pipe');
    env.TAURI_SIGNING_PRIVATE_KEY = readFileSync(key, 'utf8').trim();
    env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD = '';
    env.AMP_UPDATER_PUBLIC_KEY = readFileSync(key + '.pub', 'utf8').trim();
    const updater = JSON.parse(readFileSync('src-tauri/tauri.updater.conf.json', 'utf8'));
    updater.plugins = { updater: { pubkey: env.AMP_UPDATER_PUBLIC_KEY } };
    writeFileSync(config, JSON.stringify(updater));
    const build = (...args) => node(['scripts/build-native-packages.mjs', '--target', target,
      ...args, '--config', config, '--', '--locked']);
    build('--bundles', windows ? 'nsis' : apple ? 'app,dmg' : 'appimage,deb');
    if (windows) build('--no-bundle', '--config', 'src-tauri/tauri.portable.conf.json');
    node(['scripts/package-release.mjs', 'stage', version, target, '--smoke-launch']);
    if (windows) {
      env.AMP_PORTABLE_ZIP = join(folder, `AutoMidiPlayer_v${version}_windows-x64-portable.zip`);
      execFileSync('cargo', ['test', '--locked', '-p', 'auto-midi-player', '--lib',
        'packaged_portable_converter', '--', '--ignored'], { stdio: 'inherit', env });
    }
    console.log('Verified packages with a disposable updater signature:', folder);
  } finally {
    rmSync(key, { force: true });
    if (download) rmSync(join(folder, 'muscriptor-medium-f16.gguf'), { force: true });
  }
}

if (process.argv[1] && pathToFileURL(resolve(process.argv[1])).href === import.meta.url) await main();
