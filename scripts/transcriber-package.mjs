import { execFileSync } from 'node:child_process';
import { join } from 'node:path';

export const dependencies = {
  engine: ['muscriptor.cpp', 'f8cbba4f1497e3183a32642a9a20ced78639e1ea'],
  'ggml-static': ['ggml-static', 'bfe846bf4f2ab9bc70e3d1d3e8ebb3bd7797a890'],
  ggml: ['ggml', '5bc17c9d1a47f40804b7e3023c2c09b2bdeb0a5f'],
};

export const engineId = 'muscriptor/' + dependencies.engine[1] + '/amp-2';

// rust-cache prunes files under target/ before saving, including nested Git
// metadata. Keep Actions checkouts in the project for CMake's path remapping.
export function transcriberWorkDir(env = process.env) {
  return env.GITHUB_ACTIONS === 'true' ? 'dist/transcriber-build' : 'target/transcription';
}

export function stagedWorker(cwd, target) {
  return join(cwd, 'src-tauri/binaries', 'amp-muscriptor-' + target + (target.includes('windows') ? '.exe' : ''));
}

// Query the actual worker without loading weights. A machine with no supported
// GPU must still be able to enumerate the CPU and the instrument vocabulary.
export function probeWorker(path, run = execFileSync) {
  const query = arg => run(path, [arg], {
    encoding: 'utf8', windowsHide: true, timeout: 30_000, stdio: ['ignore', 'pipe', 'pipe'],
  }).trim();
  if (query('--engine-id') !== engineId) throw new Error('Incompatible transcription worker. Rebuild with pnpm build:transcriber.');
  let features;
  try { features = query('--session-features').split(/\s+/); }
  catch { features = []; } // Older workers don't implement this query.
  if (!features.includes('preload')) {
    throw new Error('Worker lacks model preloading. Rebuild with pnpm build:transcriber.');
  }
  if (!features.includes('interruptible-pause')) {
    throw new Error('Worker lacks interruptible pause. Rebuild with pnpm build:transcriber.');
  }
  if (!/^\d+\s+CPU\s+/m.test(query('--devices'))) throw new Error('Transcription worker has no CPU fallback');
  if (!/\bacoustic_piano\b/.test(query('--instruments'))) throw new Error('Transcription worker is missing its instrument list');
  const [id, instruments, ...devices] = query('--runtime').split(/\r?\n/);
  if (id !== engineId || !/\bacoustic_piano\b/.test(instruments) ||
      !devices.some(line => /^\d+  CPU  /.test(line))) {
    throw new Error('Incompatible worker session. Rebuild with pnpm build:transcriber.');
  }
}
