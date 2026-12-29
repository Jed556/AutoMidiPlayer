import { readFile, readdir } from 'node:fs/promises';
import { homedir } from 'node:os';
import { basename, join, parse, relative, resolve, sep } from 'node:path';
import { sha256 } from './release-lib.mjs';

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

// Ubuntu GTK 3 embeds SVGs with Inkscape export filenames from the original
// artwork. Hash the complete attributes so we never store the artists' paths.
const gtkExportAttributes = new Set([
  '97ae80094e1903329ae2d3cd7dfe329e478dbe64d851e7b63326c11b762d8a2c', // gnome-stencils.png
  '1487ec679e10c1e07c9fd11628177e569e84d5fb2f373d74dc56fa7d90b957ee', // check@2-symbolic.symbolic.png
]);

// Tauri CLI 2.13.0 pins this precompiled x86_64 gst-plugin-tauri v0.0.2
// binary, including the upstream runner's Cargo paths.
const tauriGstSha256 = '7e94585bd146e20022df4fee574f10967840bae9ded3b5099a13b182cdb0d2f8';

export function maskGtkExports(bytes, knownHashes) {
  // Latin-1 keeps byte offsets intact. Only edit the in-memory scan buffer.
  const attributes = bytes.toString('latin1').matchAll(/inkscape:export-filename="[^"\0]{1,256}"/g);
  for (const match of attributes) {
    const end = match.index + match[0].length;
    if (knownHashes.has(sha256(bytes.subarray(match.index, end)))) bytes.fill(0, match.index, end);
  }
}

export async function verifyReleaseFiles(files, { root, format } = {}) {
  for (const file of files) {
    const bytes = await readFile(file).catch(error => {
      throw new Error('Release verification could not read a required file (' + error.code + ').');
    });
    const entry = root && relative(root, file).split(sep).join('/');
    if (format === '.deb' && entry === 'usr/lib/Auto MIDI Player/gstreamer-1.0/libgsttauriasset.so'
      && sha256(bytes) === tauriGstSha256) continue;
    if (format === '.AppImage' && entry === 'squashfs-root/usr/lib/libgtk-3.so.0'
      && bytes.subarray(0, 4).toString('latin1') === '\x7fELF') {
      maskGtkExports(bytes, gtkExportAttributes);
    }
    if (!checkReleaseBytes(bytes)) {
      const label = format ? format.slice(1) + ' package' : 'native build';
      const name = basename(file.replaceAll('\\', '/')).replace(/[^a-zA-Z0-9_. +@-]/g, '_');
      throw new Error(`Release verification failed because "${name}" in the ${label} contains a personal or build directory.`);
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
  const sidecar = args.some(arg => arg.endsWith('tauri.transcriber.conf.json'));
  await verifyReleaseFiles(sidecar ? [binary, join(output, 'amp-muscriptor' + (windows ? '.exe' : ''))] : [binary]);
  // Web assets are compressed into the native app, so check the uncompressed inputs too.
  for (const directory of ['src-tauri/resources', 'dist/renderer']) {
    const entries = await readdir(join(cwd, directory), { recursive: true, withFileTypes: true });
    await verifyReleaseFiles(entries.filter(e => e.isFile()).map(e => join(e.parentPath, e.name)));
  }
}
