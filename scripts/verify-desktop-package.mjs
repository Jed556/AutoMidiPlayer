import { execFileSync } from 'node:child_process';
import { open } from 'node:fs/promises';
import { basename, dirname, join, relative, sep } from 'node:path';
import { probeWorker } from './transcriber-package.mjs';

const layouts = {
  'x86_64-pc-windows-msvc': {
    formats: ['-setup.exe', '.zip'], directory: '', app: ['Auto MIDI Player.exe'], worker: 'amp-muscriptor.exe',
  },
  'x86_64-unknown-linux-gnu': {
    formats: ['.deb', '.AppImage'], directory: 'usr/bin', app: ['Auto MIDI Player', 'auto-midi-player'], worker: 'amp-muscriptor',
  },
};
for (const arch of ['x86_64', 'aarch64']) {
  layouts[arch + '-apple-darwin'] = {
    formats: ['.app.tar.gz', '.dmg'], directory: 'Auto MIDI Player.app/Contents/MacOS',
    app: ['Auto MIDI Player'], worker: 'amp-muscriptor',
  };
}

// On Apple Silicon an Intel executable can run under Rosetta. Check both
// headers explicitly, even on a runner where both architectures can start.
export function matchesMachine(bytes, target) {
  if (bytes.length < 64) return false;
  if (target === 'x86_64-pc-windows-msvc') {
    const pe = bytes.readUInt32LE(0x3c);
    return bytes.readUInt16LE(0) === 0x5a4d && pe >= 64 && pe + 6 <= bytes.length
      && bytes.readUInt32LE(pe) === 0x4550 && bytes.readUInt16LE(pe + 4) === 0x8664;
  }
  if (target === 'x86_64-unknown-linux-gnu') {
    return bytes.readUInt32BE(0) === 0x7f454c46 && bytes[4] === 2 && bytes[5] === 1
      && bytes.readUInt16LE(18) === 62;
  }
  return bytes.readUInt32LE(0) === 0xfeedfacf && bytes.readUInt32LE(4) ===
    ({ 'aarch64-apple-darwin': 0x0100000c, 'x86_64-apple-darwin': 0x01000007 })[target];
}

async function verifyMachine(path, target) {
  const file = await open(path, 'r');
  try {
    const { bytesRead, buffer } = await file.read(Buffer.alloc(4096));
    if (!matchesMachine(buffer.subarray(0, bytesRead), target)) {
      throw new Error('Wrong executable format or architecture for ' + basename(path) + ' on ' + target);
    }
  } finally {
    await file.close();
  }
}

export function verifyAuthenticode(path, thumbprint, run = execFileSync) {
  if (!thumbprint) return;
  run('pwsh', ['-NoProfile', '-NonInteractive', '-Command', `
    $ErrorActionPreference = 'Stop'
    $signature = Get-AuthenticodeSignature -LiteralPath $env:AMP_SIGNED_FILE
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $env:AMP_SIGNER) {
      throw 'Missing or invalid Windows release signature'
    }`], { stdio: 'inherit', env: { ...process.env, AMP_SIGNED_FILE: path, AMP_SIGNER: thumbprint } });
}

export async function verifyConverterPackage(root, format, target, files, {
  probe = probeWorker, run = execFileSync, thumbprint = process.env.AMP_WINDOWS_SIGNER,
} = {}) {
  const layout = layouts[target];
  if (!layout?.formats.includes(format)) throw new Error('Unsupported desktop package ' + target + ' ' + format);
  const directory = join(root, format === '.AppImage' ? 'squashfs-root' : '', layout.directory);
  const app = files.find(path => dirname(path) === directory && layout.app.includes(basename(path)));
  const worker = join(directory, layout.worker);
  if (format === '.AppImage' && !files.includes(join(root, 'squashfs-root', 'AppRun'))) {
    throw new Error('AppImage missing AppRun launcher');
  }
  if (!app || !files.includes(worker)) throw new Error(format + ' must put the transcription worker beside the desktop executable');
  if (files.filter(path => /^amp-muscriptor(?:-[\w-]+)?(?:\.exe)?$/i.test(basename(path))).length !== 1) {
    throw new Error('Expected one transcription worker in ' + format);
  }
  if (files.some(path => /\.gguf(?:\.(?:part|partial|tmp))?$/i.test(path)
    || relative(root, path).split(sep).some(part => part.toLowerCase() === 'models'))) {
    throw new Error('Desktop packages must not contain model weights or a Models folder');
  }
  // Converter playback uses the same bundled SoundFonts as the player.
  // Linux and macOS add a platform-specific prefix to the resource tree.
  for (const name of ['GeneralUser GS.sf2', 'GeneralUser GS-LICENSE.txt', 'Roland GM.sf2']) {
    const asset = join('resources', 'soundfonts', name);
    const found = target.includes('windows') ? files.includes(join(root, asset))
      : files.some(path => path.endsWith(sep + asset));
    if (!found) throw new Error(format + ' missing ' + name);
  }
  for (const path of [app, worker]) {
    await verifyMachine(path, target);
    if (target.includes('windows')) verifyAuthenticode(path, thumbprint, run);
  }
  if (target.endsWith('-darwin')) {
    run('codesign', ['--verify', '--strict', worker], { stdio: 'inherit' });
    run('codesign', ['--verify', '--strict', '--deep', join(root, 'Auto MIDI Player.app')], { stdio: 'inherit' });
  }
  probe(worker);
  return { app, worker };
}
