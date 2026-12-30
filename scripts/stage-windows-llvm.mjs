// CI-only tools for the Windows CPU variants. Keep the compiler, its resource
// headers and the LLVM archive tools together without installing them globally.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream, existsSync, mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';

const version = '22.1.8';
const sha256 = '16e5709785fef73c854646241c4a92c5cd574318d1b33c63330dd7721903e55c';
const file = `LLVM-${version}-win64.exe`;
const dest = resolve(process.argv[2] || 'target/transcription/llvm');
const archive = join(dest, file);
mkdirSync(dest, { recursive: true });
if (!existsSync(archive)) {
  execFileSync('curl', ['-fsSL', '--retry', '3', '--max-time', '600', '-o', archive,
    `https://github.com/llvm/llvm-project/releases/download/llvmorg-${version}/${file}`], { stdio: 'inherit' });
}
const hash = createHash('sha256');
for await (const chunk of createReadStream(archive)) hash.update(chunk);
if (hash.digest('hex') !== sha256) throw new Error('Wrong LLVM archive digest');

const tools = ['clang-cl', 'lld-link', 'llvm-ar', 'llvm-lib', 'llvm-nm', 'llvm-objcopy', 'llvm-objdump', 'llvm-rc'];
const files = tools.map(name => `bin\\${name}.exe`);
execFileSync('7z', ['x', '-y', '-o' + dest, archive, ...files, 'lib\\clang\\22\\*'], { stdio: 'inherit' });
for (const path of [...files, 'lib/clang/22/include/stddef.h']) {
  if (!existsSync(join(dest, path))) throw new Error('Missing LLVM file ' + path);
}
execFileSync(join(dest, files[0]), ['--version'], { stdio: 'inherit' });
