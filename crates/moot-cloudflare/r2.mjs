// Only the workspace owner supplies the identity, stored name and checked byte interval.
function prefixOf({ id, stamp }) {
  if (!Number.isSafeInteger(id) || id <= 0 || typeof stamp !== 'string' || !/^[\w-]{43}$/.test(stamp)) {
    throw new Error('unavailable');
  }
  return `workspaces/${id}/${stamp}/`;
}

// A check counts completed objects, not file references. Never retain a list of names.
export async function uploadSizes(workspaces, list) {
  const sizes = [];
  let pages = Math.max(40, workspaces.length + 8);
  let failed = false;
  async function size(workspace) {
    const prefix = prefixOf(workspace);
    let cursor, previous, bytes = 0;
    for (;;) {
      if (failed || pages === 0) throw Error('unavailable');
      pages--;
      const page = await list({ prefix, limit: 500, cursor });
      if (typeof page?.truncated !== 'boolean' || !Array.isArray(page.objects) || page.objects.length > 500
        || page.delimitedPrefixes?.length) throw Error('unavailable');
      // R2 lists keys lexicographically. Require strict progress, including across pages.
      for (const { key, size } of page.objects) {
        if (typeof key !== 'string' || !key.startsWith(prefix) || (previous !== undefined && key <= previous)
          || !Number.isSafeInteger(size) || size < 0) throw Error('unavailable');
        bytes += size;
        if (!Number.isSafeInteger(bytes)) throw Error('unavailable');
        previous = key;
      }
      if (!page.truncated) break;
      if (!page.objects.length || typeof page.cursor !== 'string' || !page.cursor || page.cursor === cursor) {
        throw Error('unavailable');
      }
      cursor = page.cursor;
    }
    return bytes;
  }
  const width = workspaces.length <= 4 ? 1 : 4;
  for (let at = 0; at < workspaces.length; at += width) {
    const batch = await Promise.all(workspaces.slice(at, at + width).map(async workspace => {
      try { return await size(workspace); } catch { failed = true; }
    }));
    if (failed) throw Error('unavailable');
    sizes.push(...batch);
  }
  return sizes;
}

// A timer started under one blockConcurrencyWhile cannot unblock a different turn.
// Share an absolute deadline, but race each read inside the gate (or outside for R2).
export function checkReads(budget = 5000, clock = Date.now) {
  let end, last;
  const remaining = () => {
    const now = clock();
    if (!Number.isSafeInteger(now) || now < 0 || (last != null && now < last)) return 0;
    end ??= now + budget;
    last = now;
    return end - now;
  };
  return async work => {
    const left = remaining();
    if (left <= 0) return null;
    let timer;
    try {
      const deadline = new Promise(resolve => { timer = setTimeout(() => resolve(null), left); });
      const value = await Promise.race([work(), deadline]);
      return remaining() > 0 ? value : null;
    } finally { clearTimeout(timer); }
  };
}

function path(workspace, name) {
  if (typeof name !== 'string' || !/^[0-9a-f]{64}$/.test(name)) throw new Error('unavailable');
  return prefixOf(workspace) + name;
}

class UploadError extends Error {}
export class StageRefused extends UploadError {}

async function piece(reader) {
  for (;;) {
    const chunk = await reader.read();
    if (chunk.done || chunk.value.byteLength) return chunk;
    // Even a source of immediately available empty chunks must let the idle timer run.
    await new Promise(resolve => setTimeout(resolve, 0));
  }
}

async function next(reader, left) {
  let timer;
  try {
    const idle = new Promise((_, reject) => { timer = setTimeout(reject, left); });
    return await Promise.race([piece(reader), idle]);
  } catch {
    throw new UploadError('interrupted');
  } finally { clearTimeout(timer); }
}

// R2 needs a known length even for uploadPart. Keep one part, the smallest allowed before
// the last. Await each write before taking more input. No tee with an unbounded slow side.
const partSize = 5 * 1024 * 1024;
// The isolate also needs room for Wasm, incoming chunks and R2. Together
// uploads and POST bodies leave 4 MiB for downloads and pages.
const mib = 1024 * 1024;
let bufferBytesLeft = 50 * mib, incomingLeft = 46 * mib;
const pool = (total, share) => ({ left: total * mib, share: share * mib, wide: total * mib / 2, used: new Map() });
export const uploads = pool(42, 21);
// A maximum inline picture needs 12,000,000 bytes plus the request and plan.
export const posts = pool(16, 2), reads = pool(24, 12);
const waiting = new Set();
export class BufferFull extends Error {}

function fits(size, groups, pool) {
  if (size > bufferBytesLeft) return false;
  if (!pool) return true;
  if (size > pool.left || (pool !== reads && size > incomingLeft)) return false;
  return groups.every((id, i) => (pool.used.get(id) ?? 0) + size <= (i ? pool.wide : pool.share));
}

// One verified account, or an edge address plus its enclosing IPv6 /48.
// Both groups must fit before taking any bytes. Only tests reserve without an owner.
export function reserve(size, owner, pool = owner && uploads) {
  const groups = Array.isArray(owner) ? owner : owner ? [owner] : [];
  if (!Number.isSafeInteger(size) || size < 0 || !fits(size, groups, pool)) throw new BufferFull('unavailable');
  const charge = bytes => {
    bufferBytesLeft -= bytes;
    if (!pool) return;
    if (pool !== reads) incomingLeft -= bytes;
    pool.left -= bytes;
    for (const id of groups) {
      const used = (pool.used.get(id) ?? 0) + bytes;
      if (used) pool.used.set(id, used);
      else pool.used.delete(id);
    }
  };
  charge(size);
  return () => {
    charge(-size);
    for (const take of waiting) take();
  };
}

export const inputCredit = bytes => bytes * 1000 / 16_384;

// Never wait with a partly filled part. Hand space to the oldest request that
// fits, so a busy account cannot block somebody else's turn.
async function partBuffer(size, owner) {
  const groups = [owner];
  if (!owner || fits(size, groups, uploads)) return reserve(size, owner);
  const ready = Promise.withResolvers();
  const take = () => {
    if (!fits(size, groups, uploads)) return;
    waiting.delete(take);
    ready.resolve(reserve(size, owner));
  };
  waiting.add(take);
  const timer = setTimeout(() => {
    if (waiting.delete(take)) ready.reject(new Error('unavailable'));
  }, 2 * 60 * 60 * 1000);
  try { return await ready.promise; }
  finally { clearTimeout(timer); }
}

export async function withBuffers(size, work, owner, pool) {
  const release = reserve(size, owner, pool);
  try { return await work(); }
  finally { release(); }
}

async function begin(bucket, key) {
  const pending = bucket.createMultipartUpload(key);
  try { return await bounded(pending); }
  catch (error) {
    pending.then(upload => upload.abort()).catch(() => {});
    throw error;
  }
}

export async function upload(bucket, workspace, body, length, limit, stage, account, { check, inline } = {}) {
  let reader, multipart, release;
  try {
    reader = body?.getReader();
    if (!Number.isSafeInteger(limit) || limit <= 0 ||
        (length !== null && (!Number.isSafeInteger(length) || length < 0))) throw new Error('unavailable');
    if (length !== null && length > limit) throw new UploadError('too_large');
    const reserved = Math.min(partSize, length ?? limit);
    let checked = Date.now();
    // Inline writes already hold the decoded bytes and Blob. Waiting here
    // could strand the whole account behind its own unfinished writes.
    release = inline ? reserve(reserved, account) : await partBuffer(reserved, account);
    // Thirty seconds of slack, replenished at 16 KiB/s. Count input waits, not R2.
    let slack = 30_000;
    const name = crypto.getRandomValues(new Uint8Array(32)).toHex();
    const key = path(workspace, name);
    const digest = new crypto.DigestStream('SHA-256');
    const hash = digest.getWriter();
    const head = new Uint8Array(12); // ops/upload.rs: HEAD
    const parts = [];
    let size = 0, used = 0, part;
    while (reader) {
      if (check && Date.now() - checked >= 30_000) {
        await check();
        checked = Date.now();
      }
      const start = Date.now();
      const { value, done } = await next(reader, slack);
      slack -= Date.now() - start;
      if (slack <= 0) throw new UploadError('interrupted');
      if (done) break;
      slack = Math.min(30_000, slack + inputCredit(value.byteLength));
      if (size + value.byteLength > limit) throw new UploadError('too_large');
      if (length !== null && size + value.byteLength > length) throw new UploadError('interrupted');
      if (size < head.length) head.set(value.subarray(0, head.length - size), size);
      size += value.byteLength;
      await hash.write(value);
      // Even a declared large body can stop after its first few bytes.
      part ??= new Uint8Array(Math.min(reserved, 64 * 1024));
      if (part.length < reserved && used + value.length > part.length) {
        const larger = new Uint8Array(reserved);
        larger.set(part);
        part = larger;
      }
      for (let at = 0; at < value.length;) {
        const count = Math.min(value.length - at, part.length - used);
        part.set(value.subarray(at, at + count), used);
        at += count;
        used += count;
        if (used === partSize) {
          multipart ??= await begin(bucket, key);
          parts.push(await bounded(multipart.uploadPart(parts.length + 1, part)));
          used = 0;
        }
      }
    }
    if (length !== null && size !== length) throw new UploadError('interrupted');
    if (!size) throw new UploadError('empty');
    await hash.close();
    const sha256 = await digest.digest;
    if (multipart && used) parts.push(await bounded(multipart.uploadPart(parts.length + 1, part.subarray(0, used))));
    const hex = new Uint8Array(sha256).toHex();
    // Parts alone cannot become visible. Only start the publication clock at the last byte.
    const intent = await stage(name, hex);
    const pending = multipart ? multipart.complete(parts) : bucket.put(key, part.subarray(0, used), {
      sha256, onlyIf: new Headers({ 'if-none-match': '*' }),
    });
    let object;
    try { object = await bounded(pending); }
    catch (error) {
      // A late success cannot reach publication. The durable fence covers lost replies
      // and eviction; this also handles a put that outlives both alarm passes or purge.
      pending.then(stored => stored && discardFresh(bucket, workspace, name)).catch(() => {});
      throw error;
    }
    verify(object, size, hex);
    return { name, intent, size, sha256: hex, head: head.subarray(0, size) };
  } catch (error) {
    reader?.cancel().catch(() => {});
    // A lost completion reply is ambiguous. Abort only this upload, never delete an object.
    try { if (multipart) await bounded(multipart.abort()); } catch { /* R2 may already have completed it. */ }
    throw error instanceof UploadError ? error : new Error('unavailable');
  } finally {
    release?.();
    reader?.releaseLock();
  }
}

export async function read(bucket, workspace, name, size, offset = 0, length = size - offset, digest) {
  if (![size, offset, length].every(Number.isSafeInteger) || offset < 0 || length <= 0 ||
      length > size - offset) throw new Error('unavailable');
  const key = path(workspace, name);
  try {
    const object = await bucket.get(key, { range: { offset, length } });
    if (object === null) return null;
    if (!object?.body) throw new Error('unavailable');
    try {
      if (object.range?.offset !== offset || object.range.length !== length) throw new Error('unavailable');
      verify(object, size, digest);
    } catch {
      object.body.cancel().catch(() => {});
      throw new Error('unavailable');
    }
    return object.body;
  } catch { throw new Error('unavailable'); }
}

// A single put supplies SHA-256. Multipart uploads do not have a whole-object R2 checksum.
function verify(object, size, digest) {
  const checksum = object?.checksums?.sha256;
  if (object?.size !== size || (digest && !checksum && size < partSize) ||
      (digest && checksum && new Uint8Array(checksum).toHex() !== digest)) {
    throw new Error('unavailable');
  }
}

export async function present(bucket, { key, name, file, digest }) {
  const object = await bounded(bucket.head(path(key, name)));
  if (object === null) return false;
  verify(object, file.size, digest);
  return true;
}

// Timing out a GET does not stop R2. If the body arrives later there is no reader left.
async function acquire(bucket, workspace, name, size, digest, start, count) {
  const pending = read(bucket, workspace, name, size, start, count, digest);
  try { return await bounded(pending); }
  catch (error) {
    pending.then(body => body?.cancel()).catch(() => {});
    throw error;
  }
}

export function downloadStream(bucket, { key, name, file, digest }, start, count) {
  return acquire(bucket, key, name, file.size, digest, start, count);
}

// Rust has already checked the inline size. Never materialize more than that many bytes,
// even if the body and its metadata disagree. Finish the digest before issuing an address.
export async function downloadInline(bucket, source) {
  const size = source.file.size;
  const body = await downloadStream(bucket, source, 0, size);
  if (!body) return null;
  const reader = body.getReader();
  const bytes = new Uint8Array(size);
  async function collect() {
    let at = 0;
    for (;;) {
      const { value, done } = await piece(reader);
      if (done) break;
      bytes.set(value, at);
      at += value.byteLength;
    }
    if (at !== size || new Uint8Array(await crypto.subtle.digest('SHA-256', bytes)).toHex() !== source.digest) {
      throw new Error('unavailable');
    }
    return bytes;
  }
  try { return await bounded(collect()); }
  finally { reader.cancel().catch(() => {}); }
}

// A timeout is not evidence that the remote operation stopped.
async function bounded(operation) {
  let timer;
  try {
    const deadline = new Promise((_, reject) => { timer = setTimeout(reject, 30_000); });
    return await Promise.race([operation, deadline]);
  } catch { throw new Error('unavailable'); }
  finally { clearTimeout(timer); }
}

// Canonical base64 from the workspace. Count the decoded array and either a comparison
// chunk or a Blob copy before allocating. A fresh upload reserves its own part as well.
export function stageInline(bucket, workspace, checked, content, digest, stage, account) {
  const maximum = 3 * Math.ceil(content.length / 4);
  return withBuffers(2 * maximum,
    () => stageBytes(bucket, workspace, checked, Uint8Array.fromBase64(content), digest, stage, account), account);
}

// Only an absent object (not a failed or short read) permits a new generation.
async function stageBytes(bucket, workspace, checked, bytes, digest, stage, account) {
  if (checked !== null) {
    const body = await acquire(bucket, workspace, checked, bytes.length, digest);
    if (body !== null) {
      const reader = body.getReader();
      try {
        await bounded(compare(reader, bytes));
        return { name: checked };
      } finally { reader.cancel().catch(() => {}); }
    }
  }
  const staged = await upload(bucket, workspace, new Blob([bytes]).stream(), bytes.length, bytes.length, stage, account, { inline: true });
  if (staged.sha256 !== digest) throw new Error('unavailable');
  return { name: staged.name, intent: staged.intent };
}

async function compare(reader, bytes) {
  let at = 0;
  for (;;) {
    const { value, done } = await piece(reader);
    if (done) break;
    for (const byte of value) if (byte !== bytes[at++]) throw new Error('unavailable');
  }
  if (at !== bytes.length) throw new Error('unavailable');
}

// Even a multipart object without checksum metadata must match every byte of the
// incoming digest before another file can refer to it. Only a genuine miss allows repair.
export async function shareable(bucket, workspace, checked, { size, sha256 }, account) {
  const release = await partBuffer(Math.min(size, partSize), account);
  try { return await verifyBytes(bucket, workspace, checked, size, sha256); }
  finally { release(); }
}

async function verifyBytes(bucket, workspace, checked, size, sha256) {
  const body = await acquire(bucket, workspace, checked, size, sha256);
  if (!body) return false;
  const reader = body.getReader();
  async function check() {
    const digest = new crypto.DigestStream('SHA-256');
    const hash = digest.getWriter();
    let count = 0;
    for (;;) {
      const { value, done } = await piece(reader);
      if (done) break;
      count += value.byteLength;
      if (count > size) throw new Error('unavailable');
      await hash.write(value);
    }
    await hash.close();
    if (count !== size || new Uint8Array(await digest.digest).toHex() !== sha256) throw new Error('unavailable');
    return true;
  }
  try { return await bounded(check()); }
  finally { reader.cancel().catch(() => {}); }
}

// A confirmed refusal never published this fresh, non-reused name.
export async function discardFresh(bucket, workspace, name) {
  try { await bounded(bucket.delete(path(workspace, name))); return true; }
  catch { return false; } // Leave uncertain removal to the alarm.
}

// One bounded call for a batch already fenced in the Workspace transaction.
export function removeUploads(bucket, workspace, removals) {
  return bounded(bucket.delete(removals.map(({ name }) => path(workspace, name))));
}

// Only for a sealed workspace. Restart at the first page after any interruption, even
// a lost delete reply. A late list cannot start a delete after its deadline.
export async function purgePage(bucket, sealed) {
  const prefix = prefixOf(sealed);
  const page = await bounded(bucket.list({ prefix, limit: 500 }));
  if (typeof page?.truncated !== 'boolean' || !Array.isArray(page.objects) || page.objects.length > 500) {
    throw new Error('unavailable');
  }
  const names = page.objects.map(object => object.key);
  if (names.some(name => typeof name !== 'string' || !name.startsWith(prefix))) throw new Error('unavailable');
  if (names.length) await bounded(bucket.delete(names));
  return !page.truncated;
}
