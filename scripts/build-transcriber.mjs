// Build and stage a standalone, offline transcriber with the same sidecar name
// used by Tauri. This step never downloads a recording or model weights.
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { availableParallelism, tmpdir } from 'node:os';
import { createHash } from 'node:crypto';
import { dependencies as deps, probeWorker, stagedWorker, transcriberWorkDir } from './transcriber-package.mjs';
import { releaseEnvironment, verifyReleaseFiles } from './release-paths.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const sources = join(root, transcriberWorkDir());
const isWindows = process.platform === 'win32';
const ext = isWindows ? '.exe' : '';
const flags = new Set(process.argv.slice(2));
for (const flag of flags) {
  if (!['--host', '--gpu', '--variants', '--offline', '--worker-only'].includes(flag)) throw Error('Unknown flag ' + flag);
}
if (flags.has('--host') && flags.has('--variants')) throw Error('Choose one CPU mode');
if (flags.has('--worker-only') && flags.has('--host')) throw Error('A desktop worker must be portable');
const rustEnv = releaseEnvironment(root);
const run = (program, args, env = process.env) =>
  execFileSync(program, args, { cwd:root, stdio:'inherit', windowsHide:true, env });
const read = (program, args) => execFileSync(program, args, { cwd:root, encoding:'utf8', windowsHide:true }).trim();
const triple = read('rustc', ['-vV']).match(/^host: (.+)$/m)?.[1];
if (!triple || !/^[\w-]+$/.test(triple)) throw Error('Unknown Rust host target');
const portable = !flags.has('--host');
const mode = flags.has('--host') ? '-host' : flags.has('--variants') ? '-variants' : '';
const backend = flags.has('--gpu') ? process.platform === 'darwin' ? '-metal' : '-vulkan' : '';
const output = join(root, 'dist/transcriber', triple + backend + (portable ? '' : '-local'));
if (flags.has('--variants') && !triple.startsWith('x86_64-')) {
  throw Error('Runtime CPU variants are only supported on x86-64');
}
// Vulkan generates a deeply nested sub-build. MSVC still bounds PDB paths.
const build = isWindows && backend === '-vulkan'
  ? join(tmpdir(), 'ampvk-' + createHash('sha256').update(root + mode).digest('hex').slice(0, 12))
  : join(sources, 'build' + mode + backend);
mkdirSync(sources, { recursive:true });
for (const [folder, [repository, sha]] of Object.entries(deps)) {
  const dir = join(sources, folder);
  if (!existsSync(join(dir, '.git'))) {
    if (flags.has('--offline')) throw Error('Missing cached source for ' + repository);
    run('git', ['init','--quiet',dir]);
  }
  const git = (...args) => run('git', ['-C',dir,...args]);
  const current = read('git', ['-C',dir,'rev-list','--all','--max-count=1']);
  if (!current) {
    if (flags.has('--offline')) throw Error('No cached revision of ' + repository);
    git('fetch','--depth=1','--no-tags','https://github.com/DamRsn/' + repository + '.git',sha);
    git('checkout','--detach',sha);
  }
  if (read('git', ['-C',dir,'rev-parse','HEAD']) !== sha ||
      read('git', ['-C',dir,'status','--porcelain','--untracked-files=all'])) {
    throw Error('Unexpected revision or modified sources in ' + dir + '. Use a clean build directory.');
  }
}

if (isWindows && !process.env.VCToolsInstallDir) {
  const vswhere = join(process.env['ProgramFiles(x86)'], 'Microsoft Visual Studio/Installer/vswhere.exe');
  const installation = read(vswhere, ['-latest','-products','*','-requires','Microsoft.VisualStudio.Component.VC.Tools.x86.x64','-property','installationPath']);
  if (!installation) throw Error('Visual Studio with the C++ desktop workload is required');
  process.env.AMP_VS = installation;
  // Load the toolchain environment for this process only.
  const vars = execFileSync('cmd.exe', ['/d','/c','call "%AMP_VS%\\Common7\\Tools\\VsDevCmd.bat" -no_logo -arch=x64 -host_arch=x64 >nul && set'],
    { encoding:'utf8', windowsVerbatimArguments:true, windowsHide:true });
  for (const line of vars.split(/\r?\n/)) {
    const i = line.indexOf('=');
    if (i > 0) process.env[line.slice(0,i)] = line.slice(i+1);
  }
}

const cmake = 'cmake';
const args = ['-S',join(root,'native/transcriber'),'-B',build,'-G','Ninja',
  '-DAMP_ENGINE_REVISION=' + deps.engine[1],
  '-DAMP_SOURCES=' + sources.replaceAll('\\','/'),'-DCMAKE_BUILD_TYPE=Release',
  '-DGGS_NATIVE=' + (portable ? 'OFF' : 'ON'),
  '-DGGS_CPU_VARIANTS=' + (flags.has('--variants') ? 'ON' : 'OFF'),
  '-DGGS_METAL=' + (backend === '-metal' ? 'ON' : 'OFF'),'-DGGS_METAL_PRECOMPILED=OFF',
  '-DGGS_VULKAN=' + (backend === '-vulkan' ? 'ON' : 'OFF')];
if (flags.has('--variants') && isWindows) args.push('-DCMAKE_C_COMPILER=clang-cl','-DCMAKE_CXX_COMPILER=clang-cl');
run(cmake, args);
const buildArgs = ['--build', build];
if (!process.env.CMAKE_BUILD_PARALLEL_LEVEL) buildArgs.push('--parallel', String(Math.min(6, availableParallelism())));
run(cmake, buildArgs);
const helper = join(build, 'amp-muscriptor' + ext);
await verifyReleaseFiles([helper]);
probeWorker(helper);
if (portable) {
  mkdirSync(join(root, 'src-tauri/binaries'), { recursive: true });
  copyFileSync(helper, stagedWorker(root, triple));
}
if (!flags.has('--worker-only')) {
  run('cargo', ['rustc','--locked','--release','-p','amp-core','--bin','amp-convert',
    ...(flags.has('--offline') ? ['--offline'] : []),
    ...(triple.endsWith('-windows-msvc') ? ['--', '-C', 'link-arg=/DEPENDENTLOADFLAG:0x800'] : [])], rustEnv);
  const release = resolve(root, process.env.CARGO_TARGET_DIR || 'target', 'release');
  const cli = join(release, 'amp-convert' + ext);
  await verifyReleaseFiles([cli]);
  mkdirSync(output, {recursive:true});
  copyFileSync(cli, join(output,'amp-convert' + ext));
  copyFileSync(helper, join(output,'amp-muscriptor' + ext));
  for (const path of ['LICENSE','THIRD-PARTY-LICENSES.md','native/transcriber/README.md']) {
    copyFileSync(join(root,path), join(output,path.split('/').at(-1)));
  }
  writeFileSync(join(output,'build.json'), JSON.stringify({
    triple, mode: mode.slice(1) || 'baseline', backend: backend.slice(1) || 'cpu',
    dependencies: deps,
  }, null, 2) + '\n');
  console.log('Offline conversion kit:', output);
}
