import { execFileSync, spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { readFile, unlink } from 'node:fs/promises';
import { basename, dirname, isAbsolute, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { parseEnv } from 'node:util';
import { releaseEnvironment, verifyNativeBuild } from './release-paths.mjs';
import { probeWorker, stagedWorker } from './transcriber-package.mjs';

const macTargets = new Set(['aarch64-apple-darwin', 'x86_64-apple-darwin']);

async function runCommand(command, args, env) {
  return new Promise((accept, reject) => {
    const child = spawn(command, args, { env, stdio: ['inherit', 'pipe', 'pipe'] });
    let output = '';
    const capture = (stream, bytes) => {
      stream.write(bytes);
      // Keep enough diagnostic output to recognize the failure without retaining
      // the entire compiler log. Mounted image metadata is captured separately.
      output = (output + bytes.toString()).slice(-1024 * 1024);
    };
    child.stdout.on('data', bytes => capture(process.stdout, bytes));
    child.stderr.on('data', bytes => capture(process.stderr, bytes));
    child.on('error', reject);
    child.on('close', status => accept({ status: status ?? 1, output }));
  });
}

// Read plist metadata without printing it into the build log or mixing stderr
// with the data passed to the plist parser.
async function runMetadata(command, args, input) {
  return new Promise((accept, reject) => {
    const child = spawn(command, args, { stdio: ['pipe', 'pipe', 'pipe'] });
    let output = '';
    let error = '';
    child.stdout.on('data', bytes => { output += bytes.toString(); });
    child.stderr.on('data', bytes => { error += bytes.toString(); });
    child.on('error', reject);
    child.on('close', status => {
      if (error) process.stderr.write(error);
      accept({ status: status ?? 1, output });
    });
    child.stdin.end(input);
  });
}

export async function detachDmg(device, run = runMetadata) {
  let detached = await run('/usr/bin/hdiutil', ['detach', device]);
  // Callers supply only their own temporary image device or inspection mount.
  if (detached.status === 16) detached = await run('/usr/bin/hdiutil', ['detach', '-force', device]);
  if (detached.status !== 0) throw new Error(`Cannot detach temporary DMG: ${device}`);
}

export async function cleanupDmgImages(cwd, target, run = runMetadata, remove = unlink) {
  if (!macTargets.has(target)) throw new Error(`Unsupported macOS target: ${target}`);
  const directory = resolve(cwd, 'target', target, 'release/bundle/macos');
  const info = await run('/usr/bin/hdiutil', ['info', '-plist']);
  if (info.status !== 0) throw new Error('Unable to inspect mounted DMG images');
  // hdiutil includes binary aliases in its plist, which plutil cannot convert
  // to JSON. plistlib reads them; select only the fields needed for cleanup.
  const converted = await run('python3', ['-c', `
import json, plistlib, sys
# Buffer piped stdin because Python 3.10's plistlib.load seeks during format detection.
info = plistlib.loads(sys.stdin.buffer.read())
json.dump({"images": [{
    "image-path": image.get("image-path"),
    "system-entities": [{"dev-entry": entity.get("dev-entry")} for entity in image.get("system-entities", [])],
} for image in info["images"]]}, sys.stdout)
`], info.output);
  if (converted.status !== 0) throw new Error('Unable to parse mounted DMG metadata');
  const metadata = JSON.parse(converted.output);
  if (!Array.isArray(metadata.images)) throw new Error('Missing mounted DMG image metadata');
  for (const image of metadata.images) {
    if (typeof image['image-path'] !== 'string' || !isAbsolute(image['image-path'])) continue;
    const path = resolve(image['image-path']);
    if (dirname(path) !== directory || !/^rw\.\d+\..+\.dmg$/.test(basename(path))) continue;
    // Detach the backing device once. APFS can also list a synthesized disk
    // which disappears when its backing device is detached.
    const device = (image['system-entities'] ?? [])
      .map(entity => entity['dev-entry']).find(device => /^\/dev\/disk\d+$/.test(device));
    if (!device) throw new Error(`Cannot identify the temporary DMG device: ${path}`);
    await detachDmg(device, run);
    await remove(path);
  }
}

async function localVerificationKeys(cwd) {
  try {
    const local = parseEnv(await readFile(resolve(cwd, '.env.local'), 'utf8'));
    return {
      updater: local.AMP_UPDATER_PUBLIC_KEY?.trim(),
      models: local.AMP_MODEL_PUBLIC_KEYS?.trim(),
    };
  } catch (error) {
    if (error.code === 'ENOENT') return {};
    throw error;
  }
}

export async function buildNativePackages(args, {
  platform = process.platform, cwd = process.cwd(), run = runCommand,
  cleanup = cleanupDmgImages, log = console.error, verify = verifyNativeBuild, env = process.env,
} = {}) {
  const cli = resolve(cwd, 'node_modules/@tauri-apps/cli/tauri.js');
  const separator = args.indexOf('--');
  const bundleArgs = separator === -1 ? args : args.slice(0, separator);
  const targetIndex = bundleArgs.indexOf('--target');
  const target = targetIndex === -1
    ? bundleArgs.find(arg => arg.startsWith('--target='))?.slice('--target='.length) ?? env.CARGO_BUILD_TARGET
    : bundleArgs[targetIndex + 1];
  const debug = bundleArgs.includes('--debug') || bundleArgs.includes('-d');
  const defaults = [];
  if (!debug) {
    const local = await localVerificationKeys(cwd);
    // Tauri merges configs in order. A caller's updater config must still take
    // precedence over the default, and Rust prioritizes an explicit env key.
    if (local.updater && env.AMP_UPDATER_PUBLIC_KEY === undefined) {
      defaults.push('--config', JSON.stringify({ plugins: { updater: { pubkey: local.updater } } }));
    }
    env = releaseEnvironment(cwd, env);
    if (local.models) env.AMP_MODEL_PUBLIC_KEYS ??= local.models;
  }
  let result = await run(process.execPath, [cli, 'build', ...defaults, ...args], env);
  for (let attempt = 2; attempt <= 3; attempt++) {
    if (result.status === 0 || platform !== 'darwin' || !macTargets.has(target)
      || !result.output.includes('bundle_dmg.sh')
      || !/hdiutil: couldn't eject[^\r\n]*Resource busy/.test(result.output)) break;
    log(`Temporary DMG is busy; cleaning up this build's image and retrying packaging (${attempt}/3).`);
    await cleanup(cwd, target);
    // Packaging reuses the compiled binary. Cargo's --locked belongs to build,
    // while Tauri still handles app signing, DMG signing and updater archives.
    result = await run(process.execPath, [cli, 'bundle', ...defaults, ...bundleArgs], env);
  }
  if (result.status === 0 && !debug) await verify(cwd, bundleArgs, target);
  return result.status ?? 1;
}

// Keep ordinary dev, debug and unit-test builds independent of the C++ kit.
// Release builds use the last staged portable backend, or build a baseline
// worker on a clean checkout. Release CI explicitly stages the platform backend.
export function desktopBuildArgs(args, {
  cwd = process.cwd(), has = existsSync, run = execFileSync, probe = probeWorker,
} = {}) {
  const split = args.indexOf('--');
  const options = split < 0 ? args : args.slice(0, split);
  if (options.some(arg => ['--debug', '-d', '--help', '-h'].includes(arg))) return args;
  const host = run('rustc', ['-vV'], { encoding: 'utf8' }).match(/^host: ([\w-]+)/m)?.[1];
  const i = options.indexOf('--target');
  const target = i !== -1 ? options[i + 1] :
    options.find(arg => arg.startsWith('--target='))?.slice(9) ?? process.env.CARGO_BUILD_TARGET ?? host;
  if (!host || !target || !/^[\w-]+$/.test(target)) throw new Error('Missing or invalid desktop target.');
  const worker = stagedWorker(cwd, target);
  if (!has(worker)) {
    if (target !== host) throw new Error('Stage the transcription worker for ' + target + ' before cross-compiling.');
    run(process.execPath, [resolve(cwd, 'scripts/build-transcriber.mjs'), '--worker-only',
      ...(args.includes('--offline') ? ['--offline'] : [])], { cwd, stdio: 'inherit' });
  }
  if (target === host) probe(worker);
  const config = 'src-tauri/tauri.transcriber.conf.json';
  if (options.some(arg => resolve(cwd, arg.replace(/^--config=/, '')) === resolve(cwd, config))) return args;
  return ['--config', config, ...args];
}

if (process.argv[1] && pathToFileURL(resolve(process.argv[1])).href === import.meta.url) {
  try { process.exitCode = await buildNativePackages(desktopBuildArgs(process.argv.slice(2))); }
  catch (error) { console.error(error.message); process.exitCode = 1; }
}
