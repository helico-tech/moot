// Local workerd only. The driver and the fault injection never enter the Worker package.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { Miniflare } from 'miniflare';

const workspace = { id: 1, stamp: 'a'.repeat(43) };
const prefix = `workspaces/1/${workspace.stamp}/`;
const part = 5 * 1024 * 1024;
const worker = `
  import { read, upload } from './r2.mjs';
  const workspace = ${JSON.stringify(workspace)};
  export default {
    async fetch(request, { FILES }) {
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
        let first = true;
        body = new ReadableStream({
          pull(controller) {
            if (first) {
              first = false;
              controller.enqueue(new Uint8Array(${part}));
              return;
            }
            trace.push('pull');
            if (fault === 'source') throw new Error('private source failure');
            if (fault === 'overflow') controller.enqueue(Uint8Array.of(1));
            controller.close();
          },
          cancel() { trace.push('cancel'); },
        }, { highWaterMark: 0 });
        bucket = {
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
  resourcePersistencePath: dir, workers: [{ config }] });
try {
  const url = await mf.ready;
  assert.equal(url.hostname, '127.0.0.1');
  const bucket = await mf.getR2Bucket('FILES');
  const keys = async () => (await bucket.list()).objects.map(item => item.key).sort();
  const send = (body, headers) => fetch(url, { method: 'POST', headers, body, duplex: 'half',
    redirect: 'error', signal: AbortSignal.timeout(30_000) });
  const upload = async (body, headers) => (await send(body, headers)).json();
  const read = (...args) => send(JSON.stringify(args), { read: 'yes' });
  const bytes = Buffer.from('RIFF1234WEBPprivate bytes');
  const [a, b] = await Promise.all([upload(bytes), upload(bytes)]);
  for (const file of [a, b]) {
    assert.match(file.name, /^[0-9a-f]{64}$/);
    assert.deepEqual(file, { name: file.name, size: bytes.length, length: bytes.length,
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
  assert.deepEqual(await keys(), before);
  const lost = await upload(null, { fault: 'lost', declared: part });
  assert.equal(lost.error, 'unavailable');
  assert.deepEqual(lost.trace.slice(0, 3), ['part', 'pull', 'complete']);
  const after = await keys();
  assert.equal(after.length, before.length + 1);
  assert.ok(before.every(name => after.includes(name)));
  console.log('PASS: oversized, empty, truncated, interrupted and failed writes abort; a lost completion never deletes bytes');
} finally {
  await mf.dispose();
  rmSync(dir, { recursive: true, force: true });
}
