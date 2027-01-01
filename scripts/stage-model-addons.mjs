// Stage the same archives the model publisher uses, without a release key.
// Debug builds trust only the resulting public key compiled into the app.
// The temporary private key is discarded on exit.
import { generateKeyPairSync } from 'node:crypto';
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const parent = resolve(process.argv[2] ?? join(root, '../AutoMidiPlayer-Models'));
const stage = join(root, 'target/transcription/local-packages');
const { privateKey, publicKey } = generateKeyPairSync('ed25519');
const manifests = new Map();
mkdirSync(stage, { recursive: true });
for (const id of ['muscriptor', 'dettato']) {
  const repository = 'amp-model-' + id;
  const source = join(parent, repository);
  const { attachWorkers, hostTarget, packageName } = await import(
    pathToFileURL(join(source, 'scripts/workers.mjs')).href
  );
  const target = hostTarget();
  const directory = join(source, 'dist/workers');
  const manifest = JSON.parse(readFileSync(join(source, 'dist/manifest.json'), 'utf8'));
  if (manifest.id !== id) throw Error('Unexpected catalog in ' + repository);
  const url = 'https://github.com/Jed556/' + repository + '/releases/download/v' + manifest.version + '/';
  attachWorkers(manifest, directory, [target], url, privateKey.export({ format: 'pem', type: 'pkcs8' }));
  const copied = new Set();
  for (const model of manifest.models) {
    const pkg = model.packages[target];
    if (copied.has(pkg.sha256)) continue;
    copyFileSync(join(directory, packageName(model.engine, target)), join(stage, pkg.sha256 + '.zip'));
    copied.add(pkg.sha256);
    console.log(model.engine, target, pkg.workerSha256);
  }
  manifests.set(id, manifest);
}
const raw = Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url');
for (const [id, manifest] of manifests) {
  writeFileSync(join(stage, id + '.json'), JSON.stringify(manifest, null, 2) + '\n');
}
writeFileSync(join(stage, 'public.key'), raw.toString('base64') + '\n');
console.log('Staged local worker packages. Rebuild the debug app to use them.');
