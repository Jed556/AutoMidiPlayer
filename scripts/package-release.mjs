import { readFile, writeFile, mkdir, mkdtemp, cp, readdir, stat, rm } from 'node:fs/promises';
import { resolve, join, basename } from 'node:path';
import { execFileSync } from 'node:child_process';
import { pathToFileURL } from 'node:url';
import { documents, releaseVersion, mergeManifests, sha256, verifyUpdaterSignature } from './release-lib.mjs';
import { detachDmg } from './build-native-packages.mjs';
import { verifyAuthenticode, verifyConverterPackage } from './verify-desktop-package.mjs';
import { stagedWorker } from './transcriber-package.mjs';
import { verifyReleaseFiles } from './release-paths.mjs';

export function bundleTargets(target) {
  if (target.includes('windows')) return [{ directory: 'nsis', suffix: '-setup.exe' }];
  if (target.includes('linux')) return [{ directory: 'appimage', suffix: '.AppImage' }, { directory: 'deb', suffix: '.deb' }];
  return [{ directory: 'dmg', suffix: '.dmg' }, { directory: 'macos', suffix: '.app.tar.gz' }];
}

export async function findBundlePackage(bundleRoot, directory, suffix) {
  const folder = join(bundleRoot, directory);
  let entries;
  try {
    entries = await readdir(folder, { withFileTypes: true });
  } catch (error) {
    if (error?.code === 'ENOENT') throw new Error(`Expected one ${suffix} package in ${folder}, found 0`);
    throw error;
  }
  const matches = entries
    .filter(entry => entry.isFile() && entry.name.endsWith(suffix))
    .map(entry => join(folder, entry.name));
  if (matches.length !== 1) throw new Error(`Expected one ${suffix} package in ${folder}, found ${matches.length}`);
  return matches[0];
}

async function files(root) {
  const result = [];
  for (const entry of await readdir(root, { withFileTypes: true })) {
    const path = join(root, entry.name);
    if (entry.isDirectory()) result.push(...await files(path));
    else if (entry.isFile()) result.push(path);
  }
  return result;
}

async function verifyPackageContents(root, format, target) {
  const contents = await files(root);
  await verifyReleaseFiles(contents, { root, format });
  for (const name of documents) {
    const expected = await readFile(`src-tauri/resources/docs/${name}`);
    const candidates = contents.filter(path => basename(path) === name && path.replaceAll('\\', '/').includes('/resources/docs/'));
    if (!candidates.length || !(await Promise.all(candidates.map(path => readFile(path))))
      .some(bytes => bytes.equals(expected))) throw new Error(`Bundled ${name} is missing or differs from the staged document`);
  }
  const verified = await verifyConverterPackage(root, format, target, contents);
  if (target.includes('windows') && !process.env.AMP_WINDOWS_SIGNER) {
    const source = await readFile(stagedWorker(process.cwd(), target));
    if (!source.equals(await readFile(verified.worker))) throw new Error('Wrong transcription worker in ' + format);
  }
  if (process.argv.includes('--smoke-launch')) {
    const { smokeDesktop } = await import('./test-desktop-packages.mjs');
    await smokeDesktop(verified.app, format);
  }
  return verified;
}

export async function inspectPackage(path, suffix, target) {
  await mkdir('dist/package-inspection', { recursive: true });
  const inspection = await mkdtemp(resolve('dist/package-inspection', `${suffix.replaceAll('.', '').replaceAll('-', '')}-`));
  if (suffix === '-setup.exe') verifyAuthenticode(path, process.env.AMP_WINDOWS_SIGNER);
  if (suffix === '-setup.exe' || suffix === '.zip') {
    execFileSync('7z', ['x', '-y', path, `-o${inspection}`], { stdio: 'pipe' });
  } else if (suffix === '.deb') {
    execFileSync('dpkg-deb', ['--extract', path, inspection], { stdio: 'inherit' });
  } else if (suffix === '.AppImage') {
    execFileSync('chmod', ['+x', path]);
    execFileSync(path, ['--appimage-extract'], { cwd: inspection, stdio: 'pipe', maxBuffer: 32 * 1024 * 1024 });
  } else if (suffix === '.app.tar.gz') {
    execFileSync('tar', ['-xf', path, '-C', inspection]);
  } else if (suffix === '.dmg') {
    execFileSync('hdiutil', ['attach', '-readonly', '-nobrowse', '-mountpoint', inspection, path]);
    try { await verifyPackageContents(inspection, suffix, target); }
    finally { await detachDmg(inspection); }
    return;
  }
  return verifyPackageContents(inspection, suffix, target);
}

// Use a fresh directory so a previous build or an unpacked user's portable
// profile cannot contribute files to the new archive.
export async function buildPortableZip(root, archive, target) {
  await mkdir('dist/package-inspection', { recursive: true });
  const portable = await mkdtemp(resolve('dist/package-inspection', 'portable-'));
  try {
    await cp(join(root, 'Auto MIDI Player Portable.exe'), join(portable, 'Auto MIDI Player.exe'));
    // NSIS reads externalBin directly. Cargo's copy in target/release can
    // predate a backend rebuild, so stage the very same input for both.
    await cp(stagedWorker(process.cwd(), target), join(portable, 'amp-muscriptor.exe'));
    await cp('src-tauri/resources', join(portable, 'resources'), { recursive: true });
    await rm(archive, { force: true });
    await rm(archive + '.sig', { force: true });
    execFileSync('7z', ['a', '-tzip', '-mm=Deflate', archive, './*', '-mx=9'], { cwd: portable, stdio: 'inherit' });
  } finally {
    await rm(portable, { recursive: true, force: true });
  }
  // Read the ZIP back. Checking only its input directory misses archive errors.
  return inspectPackage(archive, '.zip', target);
}

async function main() {
  const [command, input, target] = process.argv.slice(2);
  const version = releaseVersion(input);
  const repo = process.env.GITHUB_REPOSITORY || 'Jed556/AutoMidiPlayer';
  const destination = resolve(process.env.AMP_RELEASE_OUTPUT || 'dist/release-assets');
  await mkdir(destination, { recursive: true });

  if (command === 'stage') {
    if (!target) throw new Error('Usage: node scripts/package-release.mjs stage <version> <rust-target>');
    const root = resolve('target', target, 'release');
    const platformName = target.includes('windows') ? 'windows-x64' : target.includes('linux') ? 'linux-x64' : `macos-${target.startsWith('aarch64') ? 'arm64' : 'x64'}`;
    const bundleRoot = join(root, 'bundle');
    for (const { directory, suffix } of bundleTargets(target)) {
      const path = await findBundlePackage(bundleRoot, directory, suffix);
      await inspectPackage(path, suffix, target);
      // macOS updater tarballs have identical source names for Intel and ARM.
      const assetName = `AutoMidiPlayer_v${version}_${platformName}${suffix}`;
      const asset = join(destination, assetName);
      await cp(path, asset);
      if (suffix !== '.deb' && suffix !== '.dmg') {
        const signature = (await readFile(`${path}.sig`, 'utf8')).trim();
        if (!signature) throw new Error(`Missing updater signature for ${path}`);
        verifyUpdaterSignature(await readFile(asset), signature, process.env.AMP_UPDATER_PUBLIC_KEY);
        await cp(`${path}.sig`, `${asset}.sig`);
        const platform = target.includes('windows') ? 'windows-x86_64' : target.includes('linux') ? 'linux-x86_64' : `darwin-${target.startsWith('aarch64') ? 'aarch64' : 'x86_64'}`;
        await writeFile(join(destination, `manifest-${platform}.json`), `${JSON.stringify({ version, platforms: {
          [platform]: { signature, url: `https://github.com/${repo}/releases/download/v${version}/${encodeURIComponent(assetName)}` },
        } }, null, 2)}\n`);
      }
    }
    if (target.includes('windows')) {
      const portableAssetName = `AutoMidiPlayer_v${version}_windows-x64-portable.zip`;
      const archive = join(destination, portableAssetName);
      await buildPortableZip(root, archive, target);
      if (!process.env.TAURI_SIGNING_PRIVATE_KEY) throw new Error('Missing TAURI_SIGNING_PRIVATE_KEY');
      const tauriCli = resolve('node_modules/@tauri-apps/cli/tauri.js');
      execFileSync(process.execPath, [tauriCli, 'signer', 'sign', '--app-version', version, archive], { stdio: 'inherit' });
      const portableSignature = (await readFile(`${archive}.sig`, 'utf8')).trim();
      if (!portableSignature) throw new Error(`Missing updater signature for ${archive}`);
      verifyUpdaterSignature(await readFile(archive), portableSignature, process.env.AMP_UPDATER_PUBLIC_KEY);
      await writeFile(join(destination, 'manifest-windows-x86_64-portable.json'), `${JSON.stringify({ version, platforms: {
        'windows-x86_64-portable': { signature: portableSignature, url: `https://github.com/${repo}/releases/download/v${version}/${encodeURIComponent(portableAssetName)}` },
      } }, null, 2)}\n`);
    }
  } else if (command === 'collect') {
    const all = await files(resolve('dist/downloaded'));
    const manifestPaths = all.filter(path => /^manifest-.*\.json$/.test(basename(path)));
    const names = new Set();
    for (const path of all.filter(path => !manifestPaths.includes(path))) {
      const name = basename(path);
      if (names.has(name)) throw new Error(`Duplicate release asset: ${name}`);
      if (!(await stat(path)).size) throw new Error(`Empty asset: ${name}`);
      names.add(name);
      await cp(path, join(destination, name));
    }
    if (![...names].some(name => name.endsWith('-portable.zip'))) throw new Error('Missing portable package');
    if (![...names].some(name => name.endsWith('-portable.zip.sig'))) throw new Error('Missing portable updater signature');
    if ([...names].filter(name => name.endsWith('.dmg')).length !== 2
      || ![...names].some(name => name.endsWith('.deb'))) throw new Error('Missing platform packages');
    const manifests = await Promise.all(manifestPaths.map(async path => JSON.parse(await readFile(path, 'utf8'))));
    const merged = mergeManifests(manifests, version, repo, names);
    if (!process.env.AMP_UPDATER_PUBLIC_KEY) throw new Error('Missing updater public key');
    for (const entry of Object.values(merged.platforms)) {
      const name = decodeURIComponent(new URL(entry.url).pathname.split('/').at(-1));
      verifyUpdaterSignature(await readFile(join(destination, name)), entry.signature, process.env.AMP_UPDATER_PUBLIC_KEY);
    }
    merged.notes = await readFile('RELEASE.md', 'utf8');
    await writeFile(join(destination, 'latest.json'), `${JSON.stringify(merged, null, 2)}\n`);
    await cp('RELEASE.md', join(destination, 'RELEASE.md'));
    const checksums = [];
    for (const name of (await readdir(destination)).sort()) {
      if (name !== 'checksums.txt') checksums.push(`${sha256(await readFile(join(destination, name)))}  ${name}`);
    }
    await writeFile(join(destination, 'checksums.txt'), `${checksums.join('\n')}\n`);
  } else throw new Error('Usage: node scripts/package-release.mjs <stage|collect> <version> [rust-target]');
}

if (process.argv[1] && pathToFileURL(resolve(process.argv[1])).href === import.meta.url) {
  try { await main(); }
  catch (error) { console.error(error.message); process.exitCode = 1; }
}
