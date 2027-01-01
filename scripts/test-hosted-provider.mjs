// Opt-in end-to-end test of the real Rust client. All traffic is loopback.
// An ephemeral CA is trusted only by the test binary for amp-provider.test.
import assert from 'node:assert/strict';
import { spawn, execFileSync } from 'node:child_process';
import { createServer } from 'node:https';
import { createReadStream, mkdtempSync, readFileSync, rmSync, rmdirSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { pipeline } from 'node:stream/promises';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { once } from 'node:events';

const withDettato = process.argv.includes('--with-dettato');
const staged = new URL('../target/transcription/local-packages/', import.meta.url);
const dettato = withDettato ? JSON.parse(readFileSync(new URL('dettato.json', staged))).models[0] : null;
const worker = dettato && Object.values(dettato.packages)[0];
const withMedium = process.argv.includes('--with-medium');
const shipped = JSON.parse(readFileSync(new URL('../src-tauri/src/converter/models/muscriptor-manifest.json', import.meta.url)));
const medium = shipped.models.find(m => m.id === 'medium');
const invalidWeights = Buffer.from('Not a compatible GGUF');
let weightsPath;
if (withMedium) {
  assert.ok(process.env.AMP_TRANSCRIBER_CATALOG, 'Set AMP_TRANSCRIBER_CATALOG to the local MuScriptor manifest');
  weightsPath = join(dirname(process.env.AMP_TRANSCRIBER_CATALOG), medium.fileName);
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(weightsPath)) hash.update(chunk);
  assert.equal(hash.digest('hex'), medium.sha256, 'Use the pinned Medium checkpoint for this test');
}

const root = mkdtempSync(join(tmpdir(), 'amp-https-'));
const path = file => join(root, file);
const cert = path('cert.pem');
const key = path('key.pem');
const audio = path('private recording.webm');
const cases = new Map();
const failures = [];
let base;
let server;

function fixture(name) {
  if (!cases.has(name)) cases.set(name, {
    id: 'server-' + name, state: 'ready', metadata: 0, creates: 0, audio: 0, frames: 0,
    cancels: 0, continues: 0, redirected: 0, reconnects: 0, crossings: 0, previous: 0,
    probes: 0, downloads: 0,
  });
  return cases.get(name);
}

function manifest(name, job) {
  const capabilities = { pause: true, cancel: name !== 'unsupported', progressive: name !== 'final',
    resume: name !== 'final', instrumentTargeting: true };
  const doc = {
    id: 'https-test', name: 'AMP test', schemaVersion: 1, protocolVersion: 1,
    version: '1.0.0', templateVersion: '0.1.0', defaultModel: 'demo',
    models: [{
      id: 'demo', name: 'Hosted test', engine: 'test', revision: 'r1', capabilities,
      endpoint: base + '/' + (name === 'consent' && job.metadata > 1 ? 'changed' : name),
      instruments: ['flute'], input: 'pcm-f32le-16000-mono',
      privacy: 'Test only', retention: name === 'new-terms' && job.metadata > 1 ? 'One day' : 'One hour',
      license: { id: 'CC0-1.0', attribution: 'Example', url: 'https://example.org/',
        noticeUrl: 'https://example.org/notice' },
    }],
  };
  if (['weights', 'corrupt', 'incompatible', 'broken-download'].includes(name)) {
    const file = {...medium, id: 'demo', downloadUrl: base + '/' + name + '/weights.gguf'};
    if (name !== 'weights') {
      file.bytes = invalidWeights.length;
      file.sha256 = name === 'corrupt' ? 'a'.repeat(64) : createHash('sha256').update(invalidWeights).digest('hex');
    }
    doc.models = [file];
  }
  if (name === 'model-link') {
    doc.models.push({ ...medium, id: 'second', downloadUrl: base + '/' + name + '/weights.gguf' });
  }
  if (name === 'native-package') {
    const file = structuredClone(dettato);
    file.id = 'demo';
    file.downloadUrl = base + '/' + name + '/weights.gguf';
    Object.values(file.packages)[0].downloadUrl = base + '/' + name + '/worker.zip';
    doc.models = [file];
  }
  return doc;
}

async function handle(req, res) {
  const url = new URL(req.url, base);
  const [, name, ...parts] = url.pathname.split('/');
  const route = parts.join('/');
  const job = fixture(name);
  const reply = value => {
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(JSON.stringify(value));
  };
  const ack = (state, extra) => reply({ attempt: job.attempt, jobId: job.id, state, ...extra });
  assert.equal(req.headers.host, new URL(base).host);
  assert.equal(req.headers.cookie, undefined);
  assert.equal(req.headers.authorization, undefined);
  const chunks = [];
  for await (const chunk of req) chunks.push(chunk);
  const body = Buffer.concat(chunks);
  if (route === 'metrics') return reply(job);
  if (route === 'end') { job.end = true; return reply({}); }
  if (route === 'redirected') { job.redirected++; throw Error('Unexpected redirect'); }
  if (req.method === 'GET') assert.equal(body.length, 0);
  if (route === 'manifest.json') {
    job.metadata++;
    if (name === 'stale' && job.metadata > 1) {
      if (job.metadata === 2) {res.writeHead(404); return res.end();}
      return reply({models:[]});
    }
    return reply(manifest(name, job));
  }
  if (name === 'native-package' && ['weights.gguf', 'worker.zip'].includes(route)) {
    assert.equal(req.method, 'GET');
    const exe = route === 'worker.zip';
    if (exe) job.workers = (job.workers ?? 0) + 1;
    else job.downloads++;
    const file = new URL(exe ? worker.sha256 + '.zip' : '../models/dettato-f16.gguf', staged);
    res.writeHead(200, { 'content-length': exe ? worker.bytes : dettato.bytes });
    return pipeline(createReadStream(file), res);
  }
  if (route === 'weights.gguf') {
    assert.equal(req.method, 'GET');
    job.downloads++;
    if (name === 'broken-download') {
      res.writeHead(200, {'content-length': invalidWeights.length});
      res.write(invalidWeights.subarray(0, 6));
      return setImmediate(() => res.destroy());
    }
    if (name !== 'weights') return res.end(invalidWeights);
    assert.ok(weightsPath);
    res.writeHead(200, {'content-length': medium.bytes});
    return pipeline(createReadStream(weightsPath), res);
  }
  const model = manifest(name,job).models[0];
  if (route === 'models/demo') {
    job.probes++;
    return reply({ protocolVersion: 1, catalogId: 'https-test', modelId: model.id,
      revision: model.revision, capabilities: model.capabilities });
  }
  if (route === 'jobs') {
    assert.equal(req.method, 'POST');
    assert.equal(++job.creates, 1, 'A duplicate job was submitted');
    const create = JSON.parse(body);
    assert.deepEqual(Object.keys(create).sort(), ['protocolVersion', 'attempt', 'catalogId', 'modelId',
      'revision','input','sampleCount','durationUs','instruments','resume'].sort());
    assert.equal(create.input, 'pcm-f32le-16000-mono');
    assert.deepEqual(create.instruments, []);
    assert.equal(create.resume, null);
    assert.doesNotMatch(body.toString(), /private|webm|recording/i);
    assert.match(create.attempt, /^[0-9a-f]{32}$/);
    job.attempt = create.attempt;
    job.duration = create.durationUs;
    job.total = create.sampleCount;
    if (name === 'redirect') {
      res.writeHead(307,{ Location: base + '/redirect/redirected' });
      return res.end();
    }
    if (name === 'lost') return res.destroy();
    if (name === 'wrong-attempt') return ack('ready', { attempt: 'b'.repeat(32), capabilities:model.capabilities });
    if (name === 'wrong-capabilities') return ack('ready', { capabilities:{...model.capabilities, cancel:false} });
    if (name === 'wrong-type') {res.writeHead(200, {'content-type':'text/html'}); return res.end('{}');}
    return ack('ready',{ capabilities: model.capabilities });
  }
  if (route === 'jobs/by-attempt/' + job.attempt) {
    assert.equal(name, 'lost');
    return ack('expired');
  }
  assert.equal(parts[0], 'jobs');
  assert.equal(parts[1], job.id);
  if (parts.length === 2) {
    assert.equal(req.method, 'GET');
    job.reconnects++;
    if (name === 'offline' && job.reconnects === 1) return res.destroy();
    if (name === 'lost-stop') return ack(job.state);
    if (name === 'pending') return ack(job.reconnects === 1 ? 'cancelling' : 'cancelled');
    if (name === 'rejected') return ack('rejected');
    if (name === 'paused-restart' && !job.continues) return ack('paused');
    if (name === 'lost-audio') return ack('ready');
    if (name === 'wrong-job') return ack('complete', {jobId:'some-other-job'});
    return ack(name === 'interrupted' ? 'interrupted' : name === 'complete' ? 'complete' : 'running');
  }
  switch (parts[2]) {
    case 'audio': {
      assert.equal(req.method, 'PUT');
      assert.equal(job.state, 'ready');
      assert.equal(req.headers['content-type'], 'application/octet-stream');
      assert.equal(Number(url.searchParams.get('offset')), job.frames);
      assert.ok(body.length > 0 && body.length <= 256 * 1024 && body.length % 4 === 0);
      job.audio++;
      for (let i = 0; i < body.length; i += 4) {
        const x = body.readFloatLE(i);
        assert.ok(Number.isFinite(x) && Math.abs(x) < 1);
        if (x > 0 && job.previous <= 0) job.crossings++;
        job.previous = x;
        job.frames++;
      }
      if (name === 'lost-audio') return res.destroy();
      if (name === 'wrong-offset') return ack('accepted', {receivedFrames:job.frames - 1});
      return ack('accepted', {receivedFrames:job.frames});
    }
    case 'start':
      assert.equal(job.state, 'ready');
      assert.equal(job.total, job.frames);
      // Video and the second (880 Hz) audio stream must not enter the body.
      assert.ok(Math.abs(job.crossings * 16000 / job.frames - 440) < 5, JSON.stringify(job));
      job.state = 'running';
      return ack(job.state);
    case 'pause':
      if (name === 'pause-refused') return ack('rejected');
      job.state = 'paused';
      return ack('paused');
    case 'continue':
      job.continues++;
      job.state = 'running';
      return ack(job.state);
    case 'cancel':
      job.cancels++;
      assert.equal(job.cancels, 1, 'A stop was replayed');
      if (name === 'lost-stop') {
        job.state = 'cancelled';
        return res.destroy();
      }
      return ack(name === 'pending' ? 'cancelling' : name === 'rejected' ? 'rejected' : 'cancelled');
    case 'events': {
      const after = Number(url.searchParams.get('after'));
      const track = startUs => [{index:0, name:'Test tone', program:0,
        notes:[{startUs,endUs:startUs+800000,pitch:69}]}];
      if (name === 'final') {
        assert.equal(after, 0);
        return reply({attempt:job.attempt, kind:'complete', sequence:1, fraction:1,
          throughUs:job.duration, tracks:track(0)});
      }
      if (after === 0) return reply({attempt:job.attempt,kind:'batch',sequence:1,
        fraction:.25,throughUs:1000000,resumePoint:'one',tracks:track(0)});
      assert.equal(after,1);
      if (['running','complete','offline','interrupted','wrong-job'].includes(name)) {
        if (!job.reconnects) return res.destroy();
      } else if (!(job.end || (name === 'paused-restart' && job.continues))) {
        return reply({attempt:job.attempt,kind:'pending'});
      }
      return reply({attempt:job.attempt,kind:'complete',sequence:2,fraction:1,
        throughUs:job.duration,tracks:track(1000000)});
    }
    default: throw Error('Unexpected test request ' + route);
  }
}

try {
  const options = { stdio: ['ignore', 'ignore', 'pipe'], windowsHide: true };
  execFileSync('openssl', ['req','-x509','-newkey','rsa:2048','-nodes','-days','1',
    '-keyout',key,'-out',cert,'-subj','/CN=amp-provider.test','-addext','subjectAltName=DNS:amp-provider.test'], options);
  execFileSync('ffmpeg', ['-loglevel','error','-f','lavfi','-i','color=c=gray:s=32x32:r=5:d=5',
    '-f','lavfi','-i','sine=frequency=440:duration=5',
    '-f','lavfi','-i','sine=frequency=880:duration=5',
    '-map','0:v','-map','1:a','-map','2:a','-c:v','libvpx','-c:a','libopus',
    '-disposition:a:0','default','-disposition:a:1','0',audio],options);
  server = createServer({cert:readFileSync(cert),key:readFileSync(key)},(req,res) => {
    handle(req,res).catch(error => {failures.push(error); res.destroy();});
  });
  server.listen(0,'127.0.0.1');
  await once(server,'listening');
  base = 'https://amp-provider.test:' + server.address().port;
  const test = spawn('cargo', ['test','--locked','--offline','-p','auto-midi-player','--lib',
    'hosted_https_contract','--','--ignored','--nocapture'], {
    stdio:'inherit',windowsHide:true,timeout:300000,
    env:{...process.env,AMP_TEST_HOSTED_BASE:base,AMP_TEST_HOSTED_CERT:cert,AMP_TEST_HOSTED_AUDIO:audio,
      AMP_TEST_HOSTED_WEIGHTS:withMedium?'yes':'no', AMP_TEST_HOSTED_DETTATO:withDettato?'yes':'no'}
  });
  const [status] = await once(test,'exit');
  if (failures.length) throw new AggregateError(failures, 'Provider contract failed');
  assert.equal(status,0);
  assert.equal(cases.size, 31 + Number(withMedium) + Number(withDettato), 'Unexpected number of HTTPS scenarios');
  assert.equal(cases.get('changed')?.audio ?? 0,0);
  console.log('Checked ' + cases.size + ' scenarios using an isolated HTTPS provider.');
} finally {
  server?.close();
  server?.closeAllConnections();
  for (const file of [key,cert,audio]) rmSync(file,{force:true});
  rmdirSync(root);
}
