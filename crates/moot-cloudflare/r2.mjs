// Only the workspace owner supplies the identity, stored name and checked byte interval.
function path({ id, stamp }, name) {
  if (!Number.isSafeInteger(id) || id <= 0 || typeof stamp !== 'string' || !/^[\w-]{43}$/.test(stamp) ||
      typeof name !== 'string' || !/^[0-9a-f]{64}$/.test(name)) throw new Error('unavailable');
  return `workspaces/${id}/${stamp}/${name}`;
}

class UploadError extends Error {}

async function piece(reader) {
  for (;;) {
    const chunk = await reader.read();
    if (chunk.done || chunk.value.byteLength) return chunk;
    // Even a source of immediately available empty chunks must let the idle timer run.
    await new Promise(resolve => setTimeout(resolve, 0));
  }
}

async function next(reader) {
  let timer;
  try {
    const idle = new Promise((_, reject) => { timer = setTimeout(reject, 30_000); });
    return await Promise.race([piece(reader), idle]);
  } catch {
    throw new UploadError('interrupted');
  } finally { clearTimeout(timer); }
}

// R2 needs a known length even for uploadPart. Keep one part, the smallest allowed before
// the last. Await each write before taking more input. No tee with an unbounded slow side.
const partSize = 5 * 1024 * 1024;
// One isolate shares 128 MB with Wasm, incoming chunks and R2. Reserve before reading,
// without waiting or changing the uploader's allowance. Never share buffers across requests.
let bufferBytesLeft = 50 * 1024 * 1024;

function reserve(size) {
  if (!Number.isSafeInteger(size) || size < 0 || size > bufferBytesLeft) throw new Error('unavailable');
  bufferBytesLeft -= size;
  return () => { bufferBytesLeft += size; };
}

export async function withUploadBuffers(size, work) {
  const release = reserve(size);
  try { return await work(); }
  finally { release(); }
}

export async function upload(bucket, workspace, body, length = null, limit = 50_000_000) {
  let reader, multipart, release;
  try {
    reader = body?.getReader();
    if (!Number.isSafeInteger(limit) || limit <= 0 ||
        (length !== null && (!Number.isSafeInteger(length) || length < 0))) throw new Error('unavailable');
    if (length !== null && length > limit) throw new UploadError('too_large');
    const reserved = Math.min(partSize, length ?? limit);
    release = reserve(reserved);
    const name = crypto.getRandomValues(new Uint8Array(32)).toHex();
    const key = path(workspace, name);
    const digest = new crypto.DigestStream('SHA-256');
    const hash = digest.getWriter();
    const head = new Uint8Array(12); // ops/upload.rs: HEAD
    const parts = [];
    let size = 0, used = 0, part;
    while (reader) {
      const { value, done } = await next(reader);
      if (done) break;
      if (size + value.byteLength > limit) throw new UploadError('too_large');
      if (length !== null && size + value.byteLength > length) throw new UploadError('interrupted');
      if (size < head.length) head.set(value.subarray(0, head.length - size), size);
      size += value.byteLength;
      await hash.write(value);
      // A short chunked body need not allocate the full reservation.
      part ??= new Uint8Array(length === null ? Math.min(reserved, 64 * 1024) : reserved);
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
          multipart ??= await bucket.createMultipartUpload(key);
          parts.push(await multipart.uploadPart(parts.length + 1, part));
          used = 0;
        }
      }
    }
    if (length !== null && size !== length) throw new UploadError('interrupted');
    if (!size) throw new UploadError('empty');
    await hash.close();
    const sha256 = await digest.digest;
    let object;
    if (multipart) {
      if (used) parts.push(await multipart.uploadPart(parts.length + 1, part.subarray(0, used)));
      object = await multipart.complete(parts);
    } else {
      object = await bucket.put(key, part.subarray(0, used), { sha256, onlyIf: new Headers({ 'if-none-match': '*' }) });
    }
    if (object?.size !== size) throw new Error('unavailable');
    return { name, size, sha256: new Uint8Array(sha256).toHex(), head: head.subarray(0, size) };
  } catch (error) {
    reader?.cancel().catch(() => {});
    // A lost completion reply is ambiguous. Abort only this upload, never delete an object.
    try { await multipart?.abort(); } catch { /* R2 may already have completed it. */ }
    throw error instanceof UploadError ? error : new Error('unavailable');
  } finally {
    release?.();
    reader?.releaseLock();
  }
}

export async function read(bucket, workspace, name, size, offset = 0, length = size - offset) {
  if (![size, offset, length].every(Number.isSafeInteger) || offset < 0 || length <= 0 ||
      length > size - offset) throw new Error('unavailable');
  const key = path(workspace, name);
  try {
    const object = await bucket.get(key, { range: { offset, length } });
    if (object === null) return null;
    if (!object?.body) throw new Error('unavailable');
    if (object.size !== size || object.range?.offset !== offset || object.range.length !== length) {
      await object.body.cancel();
      throw new Error('unavailable');
    }
    return object.body;
  } catch { throw new Error('unavailable'); }
}

// A timed-out put can still complete. Never retry or delete on a timeout.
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
export function stageInline(bucket, workspace, checked, content, digest) {
  const maximum = 3 * Math.ceil(content.length / 4);
  return withUploadBuffers(2 * maximum, () => stageBytes(bucket, workspace, checked, Uint8Array.fromBase64(content), digest));
}

// Only an absent object (not a failed or short read) permits a new generation.
async function stageBytes(bucket, workspace, checked, bytes, digest) {
  if (checked !== null) {
    const body = await bounded(read(bucket, workspace, checked, bytes.length));
    if (body !== null) {
      const reader = body.getReader();
      try {
        await bounded(compare(reader, bytes));
        return checked;
      } finally { reader.cancel().catch(() => {}); }
    }
  }
  const target = { put: (...args) => bounded(bucket.put(...args)) };
  const staged = await upload(target, workspace, new Blob([bytes]).stream(), bytes.length, bytes.length);
  if (staged.sha256 !== digest) throw new Error('unavailable');
  return staged.name;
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

// A confirmed refusal never published this fresh, non-reused name.
export async function discardInline(bucket, workspace, name) {
  try { await bounded(bucket.delete(path(workspace, name))); }
  catch { /* Leave uncertain removal to the orphan sweep. */ }
}
