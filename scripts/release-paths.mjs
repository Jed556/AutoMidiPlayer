import { readFile, readdir } from 'node:fs/promises';
import { homedir } from 'node:os';
import { join, parse, resolve } from 'node:path';

function buildRoots(cwd, env) {
  const home = homedir();
  return [
    [home, '/build/user'],
    [resolve(cwd, env.CARGO_HOME || join(home, '.cargo')), '/build/cargo'],
    [resolve(cwd, env.RUSTUP_HOME || join(home, '.rustup')), '/build/rustup'],
    [resolve(cwd), '/build/project'],
  ].filter(([path]) => path !== parse(path).root);
}

export function releaseEnvironment(cwd, env = process.env) {
  // Cargo's encoded form keeps paths containing spaces in a single argument.
  const flags = env.CARGO_ENCODED_RUSTFLAGS !== undefined
    ? env.CARGO_ENCODED_RUSTFLAGS.split('\x1f')
    : (env.RUSTFLAGS || '').split(' ');
  // rustc uses the last matching prefix. Prefer the most specific directory.
  const roots = buildRoots(cwd, env).sort(([a], [b]) => a.length - b.length);
  for (const [path, alias] of roots) flags.push('--remap-path-prefix=' + path + '=' + alias);
  return { ...env, CARGO_ENCODED_RUSTFLAGS: flags.filter(Boolean).join('\x1f') };
}

function normalize(text) {
  return text.replace(/%20/gi, ' ').replace(/%3a/gi, ':').replace(/%5c|%2f/gi, '/').replace(/[\\/]+/g, '/').toLowerCase();
}

const prefixes = buildRoots(process.cwd(), process.env).map(([root]) => normalize(root));

export function containsPrivatePath(text) {
  const value = normalize(text);
  return prefixes.some(prefix => value.includes(prefix))
    || /(?:[a-z]:|file:|^|[\s"'=(\0])\/(?:users|home)\/[\p{L}\p{N}_.-]/mu.test(value);
}

// Native binaries can contain wide strings at either byte alignment. Decode in
// overlapping windows so a large installer never needs several full text copies.
export function checkReleaseBytes(bytes) {
  const step = 1024 * 1024;
  for (let i = 0; i < bytes.length; i += step) {
    const block = bytes.subarray(i, i + step + 8192);
    if (containsPrivatePath(block.toString('utf8'))) return false;
    if (!block.includes(0)) continue;
    for (const encoding of ['utf-16le', 'utf-16be']) {
      const decoder = new TextDecoder(encoding);
      if (containsPrivatePath(decoder.decode(block)) || containsPrivatePath(decoder.decode(block.subarray(1)))) return false;
    }
  }
  return true;
}

export async function verifyReleaseFiles(files) {
  for (const file of files) {
    const bytes = await readFile(file).catch(error => {
      throw new Error('Release verification could not read a required file (' + error.code + ').');
    });
    if (!checkReleaseBytes(bytes)) {
      throw new Error('Release verification failed: a file contains a personal or build directory.');
    }
  }
}

export async function verifyNativeBuild(cwd, args, target) {
  const portable = args.includes('src-tauri/tauri.portable.conf.json');
  const config = portable ? 'tauri.portable.conf.json' : 'tauri.conf.json';
  const { mainBinaryName } = JSON.parse(await readFile(join(cwd, 'src-tauri', config), 'utf8'));
  const windows = target ? target.includes('windows') : process.platform === 'win32';
  const output = resolve(cwd, process.env.CARGO_TARGET_DIR || 'target', target || '', 'release');
  const binary = join(output, mainBinaryName + (windows ? '.exe' : ''));
  await verifyReleaseFiles([binary]);
  // Web assets are compressed into the native app, so check the uncompressed inputs too.
  for (const directory of ['src-tauri/resources', 'dist/renderer']) {
    const entries = await readdir(join(cwd, directory), { recursive: true, withFileTypes: true });
    await verifyReleaseFiles(entries.filter(e => e.isFile()).map(e => join(e.parentPath, e.name)));
  }
}
