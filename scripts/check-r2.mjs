// Local workerd only. The driver and the fault injection never enter the Worker package.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { Miniflare } from 'miniflare';
import { isolated } from './check-outbound.mjs';

const workspace = { id: 1, stamp: 'a'.repeat(43) };
const prefix = `workspaces/1/${workspace.stamp}/`;
const part = 5 * 1024 * 1024;
const worker = `
  import { discardFresh, downloadStream, purgePage, read, shareable, stageInline as inline, upload as write, withBuffers as withUploadBuffers } from './r2.mjs';
  const workspace = ${JSON.stringify(workspace)};

  const stage = async () => 1;
  const upload = (bucket, key, body, length = null, limit = 50_000_000) => write(bucket, key, body, length, limit, stage);
  const stageInline = (...args) => inline(...args, stage);

  // Stall nine unknown lengths and two half parts in one isolate. Bound bytes, not people or requests.
  async function pressure(bucket) {
    const held = [], pending = [];
    const outcome = promise => promise.then(() => 'stored', error => error.message);
    for (let id = 1; id <= 11; id++) {
      const length = id <= 9 ? null : ${part / 2};
      const ready = Promise.withResolvers();
      const body = new ReadableStream({
        start(controller) { controller.enqueue(new Uint8Array(length ?? 65_537)); },
        pull(controller) { ready.resolve(controller); },
      }, { highWaterMark: 0 });
      const result = outcome(upload(bucket, { ...workspace, id }, body, length));
      pending.push(result);
      held.push(await Promise.race([ready.promise, result]));
    }
    // Drive only the wait clock. No read, even the first, before a part is available.
    let reads = 0, expire, deadline;
    const queued = new ReadableStream({
      pull(controller) { reads++; controller.enqueue(Uint8Array.of(1)); controller.close(); },
    }, { highWaterMark: 0 });
    const timer = globalThis.setTimeout;
    let pendingPart;
    try {
      globalThis.setTimeout = (fn, ms) => { expire = fn; deadline = ms; };
      pendingPart = outcome(write(bucket, workspace, queued, 1, 1, stage, 'another'));
    } finally { globalThis.setTimeout = timer; }
    expire();
    const extra = await pendingPart;
    for (const [i, controller] of held.entries()) {
      if (typeof controller === 'string') continue; // An early return fails the results check.
      if (i % 2) controller.close();
      else controller.error(new Error('interrupted'));
    }
    const results = await Promise.all(pending);
    await withUploadBuffers(50 * 1024 * 1024, () => true);
    return Response.json({ extra, deadline, reads, results });
  }

  // Leave room for one decoded comparison and its incoming chunk. Neither another
  // comparison nor a streamed part fits until a stalled read finishes or fails.
  async function inlinePressure() {
    const budget = 50 * 1024 * 1024, size = 180000, name = 'a'.repeat(64);
    const content = new Uint8Array(size).toBase64();
    const sha256 = await crypto.subtle.digest('SHA-256', new Uint8Array(size));
    const digest = new Uint8Array(sha256).toHex();
    const outcome = promise => promise.then(() => 'ok', error => error.message);
    const results = [];
    await withUploadBuffers(budget - 2 * size, async () => {
      for (const fail of [true, false]) {
        const ready = Promise.withResolvers();
        const body = new ReadableStream({ pull: controller => ready.resolve(controller) }, { highWaterMark: 0 });
        const get = () => ({ size, checksums: { sha256 }, range: { offset: 0, length: size }, body });
        const waiting = outcome(stageInline({ get }, workspace, name, content, digest));
        const reader = await Promise.race([ready.promise, waiting]);
        if (typeof reader === 'string') throw new Error('one comparison should fit');
        const unexpected = () => { throw new Error('should not reach R2'); };
        results.push(await outcome(stageInline({ get: unexpected }, workspace, name, '!', digest)));
        results.push(await outcome(shareable({ get: () => null }, workspace, name, { size, sha256: digest })));
        results.push(await outcome(withUploadBuffers(1, () => true)));
        if (fail) reader.error(new Error('interrupted'));
        else { reader.enqueue(new Uint8Array(size)); reader.close(); }
        results.push(await waiting);
      }
      let puts = 0;
      const put = () => { puts++; };
      results.push(await outcome(stageInline({ put }, workspace, null, content, digest)), puts);
    });
    // The same account in other workspaces leaves just enough for the decoded
    // file and Blob, not the write part. Never queue while holding those bytes.
    const account = 'owner', share = 21 * 1024 * 1024, waits = [];
    await withUploadBuffers(share - 2 * size, async () => {
      const timer = globalThis.setTimeout;
      try {
        globalThis.setTimeout = (fn, ms, ...args) => {
          if (ms !== 7_200_000) return timer(fn, ms, ...args);
          waits.push(ms);
          queueMicrotask(fn);
        };
        for (const checked of [null, name]) {
          results.push(await outcome(inline({ get: () => null }, workspace, checked, content, digest, stage, account)));
        }
      } finally { globalThis.setTimeout = timer; }
    }, account);
    results.push(waits, await outcome(withUploadBuffers(share, () => true, account)));
    results.push(await outcome(withUploadBuffers(budget, () => true)));
    return Response.json(results);
  }

  export default {
    async fetch(request, { FILES }) {
      if (request.headers.has('inline-pressure')) return inlinePressure();
      if (request.headers.has('pressure')) return pressure(FILES);
      if (request.headers.has('purge-stall')) {
        const list = Promise.withResolvers(), remove = Promise.withResolvers();
        const page = { objects: [{ key: '${prefix}old' }], truncated: false };
        let deletes = 0;
        const drain = get => purgePage({ list: get, delete: () => { deletes++; return remove.promise; } }, workspace)
          .catch(error => error.message);
        const results = await Promise.all([
          drain(() => list.promise), drain(() => page),
          drain(() => ({ ...page, objects: [{ key: 'workspaces/11/other/private' }] })),
          drain(() => ({ objects: [] })),
        ]);
        list.resolve(page);
        remove.resolve();
        await new Promise(resolve => setTimeout(resolve, 0));
        return Response.json({ results, deletes });
      }
      if (request.headers.has('multipart-stall')) {
        const trace = [], held = Promise.withResolvers(), complete = Promise.withResolvers();
        const stall = () => new Promise(() => {});
        const send = async step => {
          const part = {
            uploadPart: step === 'part' ? stall : async () => ({ partNumber: 1 }),
            complete: step === 'complete' ? () => complete.promise : async () => { throw new Error('lost reply'); },
            abort() { trace.push(step); if (step === 'abort') return stall(); },
          };
          const bucket = { createMultipartUpload: () => step === 'begin' ? held.promise : Promise.resolve(part),
            delete: () => { trace.push('late'); } };
          const body = new ReadableStream({ start(c) { c.enqueue(new Uint8Array(${part})); c.close(); } });
          try { await upload(bucket, workspace, body, ${part}); return 'unexpected success'; }
          catch (error) { return error.message; }
        };
        const errors = await Promise.all(['begin', 'part', 'complete', 'abort'].map(send));
        held.resolve({ abort() { trace.push('begin'); } });
        complete.resolve({ size: ${part} });
        await new Promise(resolve => setTimeout(resolve, 0));
        // The parallel source stalls can still hold parts. Check full recovery in inlinePressure below.
        return Response.json({ trace: trace.sort(), errors });
      }
      if (request.headers.has('inline-stall')) {
        const name = 'a'.repeat(64), stall = () => new Promise(() => {});
        const sha256 = await crypto.subtle.digest('SHA-256', Uint8Array.of(1));
        const digest = new Uint8Array(sha256).toHex();
        const object = body => ({ size: 1, checksums: { sha256 }, range: { offset: 0, length: 1 }, body });
        let cancelled = false, lateCancelled = false, lateDeleted = false;
        const put = Promise.withResolvers();
        const body = new ReadableStream({ pull: stall, cancel() { cancelled = true; } });
        const get = () => object(body);
        const stage = (bucket, key) => stageInline(bucket, workspace, key, 'AQ==', digest)
          .then(() => 'unexpected success', error => error.message);
        const held = Promise.withResolvers();
        const source = { key: workspace, name, file: { size: 1 }, digest };
        const late = downloadStream({ get: () => held.promise }, source, 0, 1)
          .then(() => 'unexpected success', error => error.message);
        const results = await Promise.all([stage({ get: stall }, name), stage({ get }, name), stage({ put: () => put.promise, delete: () => { lateDeleted = true; } }, null),
          discardFresh({ delete: stall }, workspace, name), late]);
        // Complete the GET only after the acquisition deadline. No caller can consume it now.
        put.resolve({ size: 1 });
        held.resolve(object(new ReadableStream({ cancel() { lateCancelled = true; } })));
        await new Promise(resolve => setTimeout(resolve, 0));
        return Response.json({ results, cancelled, lateCancelled, lateDeleted });
      }
      if (request.headers.has('read')) {
        try {
          const bytes = await read(FILES, ...await request.json());
          return new Response(bytes, { status: bytes ? 200 : 404 });
        } catch { return new Response(null, { status: 503 }); }
      }
      let body = request.body, bucket = FILES;
      const declared = request.headers.get('declared') ?? request.headers.get('content-length');
      const length = declared === null ? null : Number(declared);
      const limit = request.headers.has('limit') ? Number(request.headers.get('limit')) : undefined;
      const fault = request.headers.get('fault');
      const trace = [];
      if (fault) {
        // Stop after a real R2 part. No pull for the next chunk before the write returns.
        let first = true, empties = 0;
        body = new ReadableStream({
          pull(controller) {
            if (first) {
              first = false;
              controller.enqueue(new Uint8Array(${part}));
              return;
            }
            trace.push('pull');
            if (fault === 'empty-chunks' && empties++ < 2) {
              return new Promise(resolve => setTimeout(() => {
                controller.enqueue(new Uint8Array());
                resolve();
              }, 8_000));
            }
            if (fault === 'stall' || fault === 'empty-chunks') return new Promise(() => {});
            if (fault === 'source') throw new Error('private source failure');
            if (fault === 'overflow') controller.enqueue(Uint8Array.of(1));
            controller.close();
          },
          cancel() { trace.push('cancel'); },
        }, { highWaterMark: 0 });
        bucket = {
          async delete() { trace.push('delete'); },
          async createMultipartUpload(key) {
            const pending = await FILES.createMultipartUpload(key);
            return {
              async uploadPart(number, value) {
                const result = await pending.uploadPart(number, value);
                trace.push('part');
                if (fault === 'part') throw new Error('private provider failure');
                return result;
              },
              async complete(parts) {
                await pending.complete(parts);
                trace.push('complete');
                throw new Error('lost reply');
              },
              async abort() {
                await pending.abort();
                trace.push('abort');
              },
            };
          },
        };
      }
      try {
        const result = await upload(bucket, workspace, body, length, limit);
        return Response.json({ ...result, head: [...result.head], length });
      } catch (error) { return Response.json({ error: error.message, trace }); }
    },
  };
`;
const config = {
  name: 'bytes', compatibilityDate: '2026-12-17',
  manifest: {
    mainModule: 'check.mjs',
    modules: {
      'check.mjs': { type: 'esm', contents: worker },
      'r2.mjs': { type: 'esm', contents: readFileSync('r2.mjs', 'utf8') },
    },
  },
  env: { FILES: { type: 'r2' } },
};

const dir = mkdtempSync('r2-');
const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
  resourcePersistencePath: dir, workers: [isolated({ config })] });
try {
  const url = await mf.ready;
  assert.equal(url.hostname, '127.0.0.1');
  const bucket = await mf.getR2Bucket('FILES');
  const keys = async () => (await bucket.list()).objects.map(item => item.key).sort();
  const send = (body, headers, timeout = 30_000) => fetch(url, { method: 'POST', headers, body, duplex: 'half',
    redirect: 'error', signal: AbortSignal.timeout(timeout) });
  const upload = async (body, headers) => (await send(body, headers)).json();
  const read = (...args) => send(JSON.stringify(args), { read: 'yes' });
  const bytes = Buffer.from('RIFF1234WEBPprivate bytes');
  const [a, b] = await Promise.all([upload(bytes), upload(bytes)]);
  for (const file of [a, b]) {
    assert.match(file.name, /^[0-9a-f]{64}$/);
    assert.deepEqual(file, { name: file.name, intent: 1, size: bytes.length, length: bytes.length,
      head: [...bytes.subarray(0, 12)], sha256: createHash('sha256').update(bytes).digest('hex') });
  }
  assert.notEqual(a.name, b.name);
  assert.deepEqual(await keys(), [prefix + a.name, prefix + b.name].sort());
  const short = await upload(new Blob([bytes.subarray(0, 3)]).stream());
  assert.equal(short.length, null);
  assert.equal(short.size, 3);
  assert.deepEqual(short.head, [...bytes.subarray(0, 3)]);
  assert.deepEqual(await (await read(workspace, a.name, a.size)).bytes(), new Uint8Array(bytes));
  assert.equal(await (await read(workspace, a.name, a.size, 8, 4)).text(), 'WEBP');
  assert.equal((await read({ ...workspace, id: 11 }, a.name, a.size)).status, 404);
  assert.equal((await read({ ...workspace, stamp: 'b'.repeat(43) }, a.name, a.size)).status, 404);
  for (const invalid of [{ ...workspace, id: 0 }, { ...workspace, id: '1' }, { ...workspace, stamp: '../' }]) {
    assert.equal((await read(invalid, a.name, a.size)).status, 503);
  }
  for (const name of [prefix + a.name, '../' + a.name, 'A'.repeat(64), [a.name]]) {
    assert.equal((await read(workspace, name, a.size)).status, 503);
  }
  assert.equal((await read(workspace, a.name, a.size + 1)).status, 503);
  assert.equal((await read(workspace, a.name, a.size, 1, a.size)).status, 503);
  console.log('PASS: fresh names for identical bytes, scoped full and partial R2 reads, invalid keys and lengths rejected');

  // A real chunked request at the decimal 50 MB limit. Hash both directions without collecting the file.
  const limit = 50_000_000;
  const expected = createHash('sha256');
  const marker = Buffer.from('across both parts');
  async function* chunks() {
    for (let at = 0; at < limit;) {
      const chunk = Buffer.alloc(Math.min(at ? 65_537 : 3, limit - at), at % 251);
      if (at <= part - 2 && at + chunk.length > part - 2) marker.copy(chunk, part - 2 - at);
      expected.update(chunk);
      yield chunk;
      at += chunk.length;
    }
  }
  const large = await upload(chunks());
  assert.equal(large.length, null);
  assert.equal(large.size, limit);
  assert.deepEqual(large.head, [0, 0, 0, 3, 3, 3, 3, 3, 3, 3, 3, 3]);
  assert.equal(large.sha256, expected.digest('hex'));
  const actual = createHash('sha256');
  const full = await read(workspace, large.name, limit);
  for await (const chunk of full.body) actual.update(chunk);
  assert.equal(actual.digest('hex'), large.sha256);
  const across = await read(workspace, large.name, limit, part - 2, marker.length);
  assert.equal(await across.text(), marker.toString());
  console.log('PASS: chunked 50 MB, 12-byte head, streaming SHA-256, full read and range across two R2 parts');

  const before = await keys();
  for (const [body, headers, error] of [
    [null, {}, 'empty'], [bytes, { declared: limit + 1 }, 'too_large'],
    [bytes, { declared: bytes.length + 1 }, 'interrupted'], [bytes, { declared: 1 }, 'interrupted'],
    [bytes, { limit: 1 }, 'too_large'], [new Blob([bytes]).stream(), { limit: 10 }, 'too_large'],
  ]) assert.deepEqual(await upload(body, headers), { error, trace: [] });
  for (const [fault, declared, error, trace] of [
    ['oversized', part + 2, 'too_large', ['cancel']],
    ['source', part + 1, 'interrupted', ['part', 'pull', 'abort']],
    ['short', part + 1, 'interrupted', ['part', 'pull', 'abort']],
    ['overflow', part, 'too_large', ['part', 'pull', 'abort']],
    ['part', part, 'unavailable', ['part', 'cancel', 'abort']],
  ]) {
    const headers = { fault, declared, limit: fault === 'overflow' ? part : part + 1 };
    assert.deepEqual(await upload(null, headers), { error, trace });
  }
  // Both sources stop delivering bytes after a real part. Empty chunks at 8s and 16s
  // must not move the 30s deadline. A reset would outlast the 40s client deadline.
  const start = performance.now();
  await Promise.all(['stall', 'empty-chunks', 'inline', 'multipart', 'purge'].map(async fault => {
    if (fault === 'purge') {
      const reply = await send(null, { 'purge-stall': 'yes' }, 40_000);
      assert.deepEqual(await reply.json(), { results: Array(4).fill('unavailable'), deletes: 1 });
      assert.ok(performance.now() - start >= 29_000);
      console.log('PASS: bounded purge list and delete, a late or out-of-scope listing never starts deletion');
      return;
    }
    if (fault === 'multipart') {
      const reply = await send(null, { 'multipart-stall': 'yes' }, 40_000);
      assert.deepEqual(await reply.json(), { trace: ['abort', 'begin', 'complete', 'late', 'part'], errors: Array(4).fill('unavailable') });
      assert.ok(performance.now() - start >= 29_000);
      console.log('PASS: deadlines on multipart creation, parts, completion and abort, including late acquisition and late completion cleanup');
      return;
    }
    if (fault === 'inline') {
      const reply = await send(null, { 'inline-stall': 'yes' }, 40_000);
      assert.deepEqual(await reply.json(), {
        results: ['unavailable', 'unavailable', 'unavailable', false, 'unavailable'], cancelled: true, lateCancelled: true, lateDeleted: true,
      });
      assert.ok(performance.now() - start >= 29_000);
      console.log('PASS: bounded inline operations, late GET body cancelled and late successful put removed');
      return;
    }
    const reply = await send(null, { fault, declared: part + 1 }, 40_000);
    const pulls = fault === 'stall' ? ['pull'] : ['pull', 'pull', 'pull'];
    assert.deepEqual(await reply.json(), { error: 'interrupted', trace: ['part', ...pulls, 'cancel', 'abort'] });
    assert.ok(performance.now() - start >= 29_000);
  }));
  assert.deepEqual(await keys(), before);
  const lost = await upload(null, { fault: 'lost', declared: part });
  assert.equal(lost.error, 'unavailable');
  assert.deepEqual(lost.trace.slice(0, 3), ['part', 'pull', 'complete']);
  assert.ok(!lost.trace.includes('delete'));
  const after = await keys();
  assert.equal(after.length, before.length + 1);
  assert.ok(before.every(name => after.includes(name)));
  console.log('PASS: refusals, empty chunks, idle timeouts and write failures abort; a lost completion never deletes bytes');

  const inline = await send(null, { 'inline-pressure': 'yes' }, 5_000);
  assert.deepEqual(await inline.json(), ['unavailable', 'unavailable', 'unavailable', 'unavailable',
    'unavailable', 'unavailable', 'unavailable', 'ok', 'unavailable', 0, 'unavailable', 'unavailable', [], 'ok', 'ok']);
  console.log('PASS: stalled inline comparisons reserve before decoding, fresh and repair writes never wait with bytes, every exit releases');

  // An expired waiter must not take a later release. Repeat to catch leaked reservations.
  for (let round = 0; round < 2; round++) {
    const reply = await send(null, { pressure: 'yes' }, 5_000);
    assert.deepEqual(await reply.json(), { extra: 'unavailable', deadline: 7_200_000, reads: 0,
      results: Array.from({ length: 11 }, (_, i) => i % 2 ? 'stored' : 'interrupted') });
  }
  console.log('PASS: waiting ends without reading, and success and interruption both return every byte');
} finally {
  await mf.dispose();
  rmSync(dir, { recursive: true, force: true });
}
