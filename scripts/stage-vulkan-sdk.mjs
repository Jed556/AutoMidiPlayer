// CI-only compiler inputs. Download the hash-pinned LunarG archive and unpack
// into runner scratch space. No SDK installer runs and no system settings change.
// https://vulkan.lunarg.com/sdk/home
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { appendFileSync, existsSync, mkdirSync, readFileSync, symlinkSync, unlinkSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const version = '1.4.363.1';
const windows = process.platform === 'win32';
if (!windows && process.platform !== 'linux') throw Error('The Vulkan SDK is only used on Windows and Linux');
const platform = windows ? 'windows' : 'linux';
const filename = windows ? `vulkansdk-windows-X64-${version}.exe` : `vulkansdk-linux-x86_64-${version}.tar.xz`;
const expected = windows ? 'c02932bd9a968b22d404536108adaacac908c081cd6b0113f5bfefc523dd0a6a'
  : 'b7867d8ca658563813af666f34b93db87f1b1c7d9d69d97e924c210c7ba33eb8';
const dir = resolve(process.argv[2] || process.env.RUNNER_TEMP || 'target/transcription/sdk');
mkdirSync(dir, { recursive: true });
const archive = join(dir, filename);
if (!existsSync(archive)) {
  execFileSync('curl', ['-fsSL', '--retry', '3', '--max-time', '300', '-o', archive,
    `https://sdk.lunarg.com/sdk/download/${version}/${platform}/${filename}`], { stdio: 'inherit' });
}
const data = readFileSync(archive);
if (createHash('sha256').update(data).digest('hex') !== expected) throw Error('Wrong Vulkan SDK digest');

const sdk = windows ? join(dir, 'vulkan-' + version) : join(dir, version, 'x86_64');
if (windows) {
  // This exact Windows SDK is a Qt installer with independent 7z archives.
  // Extract only the compiler, headers and import library from its payloads.
  const magic = Buffer.from('377abcaf271c', 'hex');
  const part = join(dir, 'vulkan-' + version + '.7z');
  for (let start = data.indexOf(magic); start !== -1; start = data.indexOf(magic, start + magic.length)) {
    const end = start + 32 + Number(data.readBigUInt64LE(start + 12)) + Number(data.readBigUInt64LE(start + 20));
    if (end > data.length) continue;
    writeFileSync(part, data.subarray(start, end), { flag: 'wx' });
    try {
      execFileSync('7z', ['x', '-y', '-o' + sdk, part, 'Bin\\glslc.exe', 'Include\\*',
        'Lib\\vulkan-1.lib', 'Lib\\cmake\\SPIRV-Headers\\*'], { stdio: 'pipe' });
    } finally {
      unlinkSync(part);
    }
    start = end - magic.length;
  }
} else {
  execFileSync('tar', ['-xf', archive, '-C', dir, version + '/x86_64'], { stdio: 'inherit' });
  // LunarG ships its Linux loader under a nested prefix in this SDK.
  // Expose it to CMake's FindVulkan in the private SDK directory only.
  const loader = join(sdk, 'lib/libvulkan.so');
  if (!existsSync(loader)) symlinkSync('VulkanLoader/lib/libvulkan.so', loader);
}
const bin = join(sdk, windows ? 'Bin' : 'bin');
for (const file of [windows ? 'Lib/vulkan-1.lib' : 'lib/libvulkan.so', 'include/vulkan/vulkan.hpp', 'include/spirv/unified1/spirv.hpp']) {
  if (!existsSync(join(sdk, file))) throw Error('Vulkan SDK is missing ' + file);
}
execFileSync(join(bin, windows ? 'glslc.exe' : 'glslc'), ['--version'], { stdio: 'inherit' });
if (process.env.GITHUB_ENV) appendFileSync(process.env.GITHUB_ENV, 'VULKAN_SDK=' + sdk + '\n');
if (process.env.GITHUB_PATH) appendFileSync(process.env.GITHUB_PATH, bin + '\n');
console.log('Verified Vulkan SDK', sdk);
