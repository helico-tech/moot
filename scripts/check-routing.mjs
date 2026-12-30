import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { setTimeout as wait } from 'node:timers/promises';

const site = 'https://moot.example';
const session = name => ({ cookie: `__Host-moot_session=not-a-real-session-${name}`, origin: site });
const admin = session('ana');
const member = session('ben');
const serverToken = { authorization: 'Bearer moot_server_not-a-real-token' };
const workspaceToken = { authorization: 'Bearer moot_not-a-real-token' };
const general = { channel: 'general' };
const link = { url: `${site}/harbour/invite#not-a-real-invite` };

function operations(mf) {
  return async function call(path, body, who = admin, expected = 200) {
    const url = site + '/' + path.replace(/^(.*\/)?([^/]+)$/, (_, prefix, op) => `${prefix ?? ''}api/v1/${op}`);
    const response = await mf.dispatchFetch(url, { method: 'POST', headers: { 'content-type': 'application/json', ...who },
      body: JSON.stringify(body) });
    const value = await response.json();
    if (expected === 429) assert.equal(response.headers.get('retry-after'), String(value.error.retry_after));
    // A successful response can contain a live upload or download key.
    assert.equal(response.status, expected, path);
    return value;
  };
}

async function fixture(mf) {
  const server = (await mf.getDurableObjectNamespace('SERVER')).getByName('server');
  const teams = await mf.getDurableObjectNamespace('WORKSPACES');
  const team = id => teams.getByName(String(id));
  const call = operations(mf);
  const create = (address, expected = 200) => call('workspace.create', { name: `Team ${address}`, address }, admin, expected);
  return { server, call, create, team };
}

async function until(check, reason) {
  const stop = Date.now() + 5000;
  while (!await check() && Date.now() < stop) await wait(10);
  assert.ok(await check(), reason);
}

// Fail rather than wait for a storage deadline if either object still holds its turn.
async function held(server, fault, start, during) {
  await server.faultAt(fault);
  const pending = start();
  const stop = Date.now() + 5000;
  while (!(await server.isHeld()) && Date.now() < stop) await wait(10);
  assert.ok(await server.isHeld(), fault);
  try {
    await during();
    assert.ok(Date.now() < stop, 'storage blocked another call');
  } finally { await server.release(); }
  return pending;
}

const files = `${site}/harbour/api/v1/files`;
async function post(mf, url, body, headers = {}, expected = 200) {
  const response = await mf.dispatchFetch(url, { method: 'POST', headers, body, duplex: 'half' });
  assert.equal(response.status, expected);
  assert.equal(response.headers.get('cache-control'), 'no-store');
  assert.equal(response.headers.get('set-cookie'), null);
  const value = await response.json();
  if (expected === 429) assert.equal(response.headers.get('retry-after'), String(value.error.retry_after));
  if (expected === 410) assert.equal(value.error.message, 'This address has ended. Ask for a new one.');
  return value;
}

async function streamedFiles(mf, server, team, call, writer, png, keys, counts) {
  const bucket = await mf.getR2Bucket('FILES');
  const issue = (who = admin) => call('harbour/file.upload', { name: '../take.png', type: 'text/plain', width: 7, height: 9 }, who);
  const direct = files + '?name=old&name=folder%2Fmine&width=65536&height=1';
  const send = (url, body, headers, status) => post(mf, url, body, headers, status);
  const form = { 'content-type': 'Multipart/Form-Data; boundary=x' };
  for (const [headers, status] of [[{}, 401], [serverToken, 401], [workspaceToken, 403], [session('cal'), 404],
    [{ cookie: admin.cookie }, 403], [{ ...admin, origin: 'https://other.example' }, 403]]) {
    await send(files, null, { ...headers, ...form }, status);
  }
  assert.equal((await send(files, png, admin, 400)).error.field, 'name');
  const before = await keys();
  const now = Date.now();
  const address = await issue(writer);
  assert.equal(address.file, null);
  assert.ok(address.expires_at >= now + 600000 && address.expires_at <= Date.now() + 600000);
  const url = address.upload_url;
  assert.ok(url.startsWith(files + '?key=') && /^[\w-]{43}$/.test(url.slice(files.length + 5)));
  for (const method of ['GET', 'HEAD', 'PUT']) assert.equal((await mf.dispatchFetch(url, { method })).status, 404);
  for (const other of [files + '?key=', files + '?key=invalid', url.replace('harbour', 'missing'), url.replace('harbour', 'bikes')]) {
    await send(other, png, admin, 410);
  }
  assert.match((await send(url, png, form, 400)).error.message, /not as a form/);
  assert.equal((await send(url, null, {}, 400)).error.message, 'This file is empty.');
  assert.deepEqual(await keys(), before);
  await team.resetWriterUsage();
  const foreign = { ...member, ...serverToken, origin: 'https://other.example', 'sec-fetch-site': 'cross-site', 'content-type': 'text/html' };
  const file = await held(server, 'hold put', () => send(url + '&name=no&width=1&height=1', png, foreign), async () => {
    await send(url, png, admin, 410);
    await call('harbour/channel.show', general);
  });
  assert.deepEqual(file, { id: file.id, name: 'take.png', user_id: 1, type: 'image/png', width: 7, height: 9,
    url: `/harbour/files/${file.id}/take.png`, created_at: file.created_at, size: png.length, message_id: null });
  assert.equal(await team.writerUsage(), null);
  await send(url, png, {}, 410);
  const download = await call('harbour/file.download', { file_id: file.id });
  await send(files + new URL(download.download_url).search, png, admin, 410);
  const other = await issue();
  assert.equal((await mf.dispatchFetch(site + file.url + new URL(other.upload_url).search, { headers: admin })).status, 410);
  const copy = await send(direct, png, writer);
  assert.ok(await team.writerUsage());
  assert.deepEqual([copy.name, copy.width, copy.height, copy.type], ['mine', null, null, 'image/png']);
  assert.deepEqual(await keys(), before); // the inline object was verified, shared and not deleted
  const plain = await send(other.upload_url, 'page', { 'content-type': 'image/png' });
  assert.deepEqual([plain.type, plain.width, plain.height], ['text/plain', null, null]);
  const related = await send(direct, 'page', { ...admin, 'content-type': 'multipart/related; boundary=y' });
  assert.equal(related.type, 'multipart/related');
  const expires = await issue();
  try {
    await server.at(expires.expires_at - 1);
    await send(expires.upload_url, null, {}, 400);
    await server.at(expires.expires_at);
    await send(expires.upload_url, 'x', {}, 410);
  } finally { await server.at(null); }
  console.log('PASS: raw POST and one-use addresses, authentication before body errors, retries, expiry, metadata and shared references');

  const part = 5 * 1024 * 1024;
  const large = Buffer.alloc(part + 17, 104);
  large.write('over the boundary', part - 3);
  const initial = await keys();
  const big = await send(direct, new Blob([large]).stream(), admin);
  assert.equal(big.size, large.length);
  const range = await mf.dispatchFetch(site + big.url, { headers: { ...admin, range: `bytes=${part - 3}-${part + 13}` } });
  assert.equal(range.status, 206);
  assert.equal(await range.text(), 'over the boundary');
  const [object] = (await keys()).filter(name => !initial.includes(name));
  assert.ok(object);
  await send(direct, large, writer);
  await bucket.put(object, Buffer.alloc(large.length)); // a multipart-sized object without a stored checksum
  const rows = await counts();
  const retry = (await issue()).upload_url;
  await send(retry, large, {}, 503);
  assert.deepEqual(await counts(), rows);
  assert.equal((await keys()).length, initial.length + 1);
  await bucket.delete(object);
  await send(retry, large);
  assert.equal((await keys()).length, initial.length + 1);
  const repaired = await mf.dispatchFetch(site + big.url, { headers: { ...admin, range: `bytes=${part - 3}-${part + 13}` } });
  assert.equal(await repaired.text(), 'over the boundary');
  console.log('PASS: chunked multipart RPC, ranges across parts, verified deduplication, corrupt object refusal and repair');

  const quota = (await issue(member)).upload_url;
  const prior = await counts();
  await held(server, 'hold get', () => send(quota, png, {}, 413), () => team.fillAllowance());
  await server.faultAt('put');
  assert.match((await send(quota, png, {}, 413)).error.message, /1 GB/);
  assert.match((await send(quota, png, form, 400)).error.message, /not as a form/);
  await server.faultAt(null);
  await team.removeAllowanceFixture();
  assert.deepEqual(await counts(), prior);
  await send(quota, png);
  const changed = (await issue()).upload_url;
  const repairedName = (await keys()).find(key => !initial.includes(key));
  await held(server, 'hold get', () => send(changed, large, {}, 503), () => team.changeObject(big.id, 'a'.repeat(64)));
  await team.changeObject(big.id, repairedName.split('/').at(-1));
  await send(changed, large);
  console.log('PASS: raw quota checked before storage and at commit, stale shared mapping refused, same key retries');

  for (const [who, bytes] of [[admin, 'fresh after local failure'], [writer, png]]) {
    const retry = (await issue(who)).upload_url;
    const stored = await keys(), previous = await counts();
    await server.faultAt('final admission');
    const refused = await send(retry, bytes, {}, 500);
    await server.faultAt(null);
    assert.equal(refused.error.code, 'internal');
    assert.deepEqual(await counts(), previous);
    assert.deepEqual(await keys(), stored);
    await send(retry, bytes);
    await send(retry, bytes, {}, 410);
    assert.equal((await counts()).files, previous.files + 1);
  }
  console.log('PASS: failed Server read before publication discards only fresh bytes and releases the upload key');

  const stable = await keys();
  const start = await counts();
  await held(server, 'hold put', () => send(direct, 'direct', member, 404), async () => {
    await team.deactivate();
    await team.reactivate();
  });
  await held(server, 'hold get', () => send(direct, png, writer, 403), () => team.restrictWriter());
  await team.revokeWriter();
  await team.seedWriter();
  const replaced = (await issue(member)).upload_url;
  await held(server, 'hold put', () => send(replaced, 'old', {}, 410), async () => {
    await team.deactivate();
    await team.reactivate();
  });
  await send(replaced, 'old', {}, 410);
  const revoked = (await issue(writer)).upload_url;
  await held(server, 'hold get', () => send(revoked, png, {}, 410), () => team.revokeWriter());
  await send(revoked, png, admin, 410);
  await team.seedWriter();
  await server.temporarySession();
  const sessionUrl = (await issue(session('temporary'))).upload_url;
  await held(server, 'hold put', () => send(sessionUrl, 'old', {}, 410), () => server.renewTemporary());
  await server.closeTemporary();
  const restored = (await issue()).upload_url;
  await held(server, 'hold get', () => send(restored, png, {}, 410), async () => {
    assert.equal((await server.remove('harbour'))[0], 200);
    await call('workspace.restore', { address: 'harbour' });
  });
  assert.deepEqual(await keys(), stable);
  assert.deepEqual(await counts(), start);
  const failed = (await issue()).upload_url;
  for (const fault of ['put', 'before inspection']) {
    await server.faultAt(fault);
    await send(failed, 'once', {}, 503);
    await server.faultAt(null);
    assert.deepEqual(await keys(), stable);
    assert.deepEqual(await counts(), start);
  }
  await server.faultAt('after publication');
  await send(failed, 'once', {}, 503);
  await server.faultAt(null);
  await send(failed, 'twice', {}, 410);
  assert.equal((await keys()).length, stable.length + 1);
  assert.deepEqual(await counts(), { files: start.files + 1, objects: start.objects + 1 });
  console.log('PASS: raw upload rechecks login, epoch and generation; failed inspection retries, uncertain publication consumes the key');
}

async function uploadCapacity(mf, server, call, writer, large) {
  const budget = 50 * 1024 * 1024;
  const small = { name: 'small', content: 'aGk=' };
  const send = (body, who, status) => call('harbour/file.upload', body, who, status);
  for (const fail of [true, false]) {
    const address = (await send({ name: 'one' }, writer)).upload_url;
    await server.stallGets(10);
    const pending = [];
    const disconnected = new AbortController();
    if (fail) {
      // A caller can go away while storage still owns the transfer and its buffers.
      pending.push(assert.rejects(mf.dispatchFetch(site + '/harbour/api/v1/file.upload', { method: 'POST',
        headers: { ...admin, 'content-type': 'application/json' }, body: JSON.stringify(large), signal: disconnected.signal,
      }), { name: 'AbortError' }));
    }
    while (pending.length < 10) pending.push(send(large, pending.length % 2 ? writer : admin, fail ? 503 : 200));
    const stop = Date.now() + 5000;
    while (await server.isHeld() !== 10 && Date.now() < stop) await wait(10);
    assert.equal(await server.isHeld(), 10);
    if (fail) disconnected.abort();
    try {
      for (const who of [admin, writer]) {
        const { error } = await send(small, who, 429);
        assert.deepEqual([error.code, error.retry_after, error.message], ['rate_limited', 10,
          'You have 10 files on their way already. Wait until one is there and try again.']);
      }
      // Even before the missing name or empty body. Slot pressure has a different wait from refill.
      assert.equal((await post(mf, files, null, writer, 429)).error.retry_after, 10);
      assert.equal((await post(mf, address, 'hi', {}, 429)).error.retry_after, 10);
      // The serialized and parsed plans plus Server's original messages exceed 14 MB alone.
      assert.equal(await server.fits(budget - 14_000_000), false);
      await send(small, member);
      await call('bikes/file.upload', small, admin);
    } finally { await server.release(fail); }
    await Promise.all(pending);
    await post(mf, address, 'hi');
    await send(large, writer);
    assert.equal(await server.fits(budget), true);
  }
  const url = (await send({ name: 'pressure' }, admin)).upload_url;
  // With just 1 MiB free, neither an unknown-length part nor the encoded request and plan fit.
  await held(server, null, () => server.holdBuffers(budget - 1024 * 1024), async () => {
    const { error } = await send(large, writer, 503);
    assert.equal(error.code, 'unavailable');
    await post(mf, url, new Blob(['hi']).stream(), {}, 503);
    await send(small, writer);
  });
  await post(mf, url, new Blob(['hi']).stream());
  await send(large, writer);
  assert.equal(await server.fits(budget), true);
  console.log('PASS: shared ten-upload limit, other users and workspaces, client cancellation, failure, encoded buffer pressure and retry');
}

async function downloads(mf, server, team, call, file, avatar, png, object) {
  const bucket = await mf.getR2Bucket('FILES');
  const path = site + file.url;
  const issue = (file_id, inline, who, status) => call('harbour/file.download', { file_id, inline }, who, status);
  async function get(url, headers = {}, status = 200, method = 'GET') {
    const response = await mf.dispatchFetch(url, { method, headers });
    assert.equal(response.status, status, `${method} download status`);
    if (method === 'HEAD') assert.equal((await response.arrayBuffer()).byteLength, 0);
    return response;
  }
  const ended = async url => {
    const { error } = await (await get(url, admin, 410)).json();
    assert.deepEqual([error.code, error.message], ['gone', 'This address has ended. Ask for a new one.']);
  };
  const bytes = async response => Buffer.from(await response.arrayBuffer());
  const direct = { cookie: admin.cookie };
  await issue(file.id, false, {}, 401);
  await issue(file.id, true, member, 404);
  await issue(file.id, 'true', admin, 400);
  await issue(file.id, true, { ...admin, origin: 'https://other.example' }, 403);
  await get(path, { ...admin, ...serverToken }, 401);
  await get(path, {}, 401, 'HEAD');
  await get(path, member, 404);
  await get(path.replace('/harbour/', '/bikes/'), { authorization: 'Bearer moot_not-a-real-writer' }, 401);
  for (const id of ['oops', '9007199254740992', '-9223372036854775808', '9223372036854775807', '18446744073709551616']) {
    await get(path.replace(`/files/${file.id}/`, `/files/${id}/`), direct, 404);
  }
  for (const id of [Number.MAX_SAFE_INTEGER, 2 ** 53, Number.MIN_SAFE_INTEGER, -(2 ** 53)]) await issue(id, false, admin, 404);
  const before = Date.now();
  const info = await issue(file.id, true, workspaceToken);
  assert.ok(info.expires_at >= before + 600_000 && info.expires_at <= Date.now() + 600_000);
  const { download_url: url, ...shown } = info;
  assert.ok(url.startsWith(path + '?key=') && /^[\w-]{43}$/.test(url.slice(path.length + 5)));
  assert.deepEqual(shown, { file, expires_at: info.expires_at,
    content: png.toString('base64'), content_is_base64: true });
  const normal = await issue(file.id, false);
  assert.equal(normal.content, null);
  assert.equal(normal.content_is_base64, false);
  const tag = `"${createHash('sha256').update(png).digest('hex')}"`;
  for (const [address, who] of [[path, direct], [path, workspaceToken], [url, {}], [normal.download_url, {}],
    [url.replace('Frame%201.png', 'another'), { ...member, ...serverToken, origin: 'https://other.example' }]]) {
    const response = await get(address, who);
    assert.deepEqual(await bytes(response), png);
    for (const [name, value] of Object.entries({
      'content-type': 'image/png', 'content-length': String(png.length), etag: tag, 'accept-ranges': 'bytes',
      'cache-control': 'private, no-cache', 'x-content-type-options': 'nosniff', 'cross-origin-resource-policy': 'same-origin',
      'content-disposition': `inline; filename="Frame 1.png"; filename*=UTF-8''Frame%201.png`,
      'content-security-policy': "default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'; sandbox",
    })) assert.equal(response.headers.get(name), value, name);
  }
  for (const address of [path + '?key=', path + '?key=bad', url.replace('/harbour/', '/bikes/'),
    url.replace('/harbour/', '/unknown/'), url.replace(`/files/${file.id}/`, `/files/${avatar.id}/`),
    url.replace(`/files/${file.id}/`, '/files/x/')]) await ended(address);
  for (const method of ['GET', 'HEAD']) {
    const range = await get(url, { range: 'bytes=1-3', 'if-range': tag }, 206, method);
    assert.equal(range.headers.get('content-range'), `bytes 1-3/${png.length}`);
    assert.equal(range.headers.get('content-length'), '3');
    if (method === 'GET') assert.deepEqual(await bytes(range), png.subarray(1, 4));
    const cached = await get(url, { 'if-none-match': `"no", W/${tag}`, range: 'bytes=999-' }, 304, method);
    assert.equal(cached.headers.get('etag'), tag);
    const bad = await get(path, { ...direct, range: 'bytes=18446744073709551616-' }, 416, method);
    assert.equal(bad.headers.get('content-range'), `bytes */${png.length}`);
    if (method === 'GET') assert.equal((await bad.json()).error.message, 'This file has no such part.');
  }
  for (const [range, slice] of [['bytes=-3', png.subarray(-3)], ['bytes=3-', png.subarray(3)],
    ['bytes=3-18446744073709551615', png.subarray(3)]]) {
    assert.deepEqual(await bytes(await get(url, { range }, 206)), slice);
  }
  for (const headers of [{ range: 'bytes=1-2,3-4' }, { range: 'bytes=1-2', 'if-range': `W/${tag}` }, { range: 'lines=3-' }]) {
    assert.deepEqual(await bytes(await get(url, headers)), png);
  }
  // Use the time on the issued address, including the last valid millisecond.
  const expires = await issue(file.id, false);
  try {
    await server.at(expires.expires_at - 1);
    assert.deepEqual(await bytes(await get(expires.download_url)), png);
    await server.at(expires.expires_at);
    await ended(expires.download_url);
  } finally { await server.at(null); }
  await team.resetTokenUsage();
  assert.deepEqual(await bytes(await get(url)), png);
  assert.equal(await team.tokenUsage(), null);
  assert.deepEqual(await bytes(await get(path, workspaceToken)), png);
  assert.ok(await team.tokenUsage());
  const temporary = session('temporary');
  await server.temporarySession();
  const temporaryUrl = (await issue(file.id, false, temporary)).download_url;
  await server.renewTemporary();
  await ended(temporaryUrl);
  const renewed = (await issue(file.id, false, session('renewed'))).download_url;
  await server.closeTemporary();
  await ended(renewed);
  // Revoked access must also hide validation responses. An avatar is readable by every active member.
  const shared = await issue(avatar.id, false, member);
  assert.deepEqual(await bytes(await get(shared.download_url)), png);
  // Use real R2 metadata but stall the body after the headers. Waiting only until
  // the binding returns would let the twenty-first download start immediately.
  await server.stallBodies(20);
  const pending = Array.from({ length: 20 }, async (_, i) => {
    const response = i % 2 ? await get(url) : await get(path, i % 4 ? workspaceToken : direct);
    assert.deepEqual(await bytes(response), png);
  });
  const stop = Date.now() + 5000;
  while (await server.isHeld() !== 20 && Date.now() < stop) await wait(10);
  try {
    assert.equal(await server.isHeld(), 20);
    assert.deepEqual(await bytes(await get(shared.download_url)), png);
    await get(url, { 'if-none-match': '*' }, 304);
    const start = Date.now();
    const limited = await get(path, workspaceToken, 429);
    assert.ok(Date.now() - start >= 29_000);
    assert.equal(limited.headers.get('retry-after'), '10');
    assert.match((await limited.json()).error.message, /20 files/);
    const waiting = get(url);
    await wait(50);
    await server.release();
    assert.deepEqual(await bytes(await waiting), png);
  } finally { await server.release(); }
  await Promise.all(pending);
  console.log('PASS: twenty simultaneous downloads, shared wait and timeout, independent user, reuse after stream completion');
  await team.deactivate();
  await ended(shared.download_url);
  await team.reactivate();
  await ended(shared.download_url);
  // No use of the second address while its owner is out: the transition itself ends it.
  const untouched = await issue(avatar.id, false, member);
  await team.deactivate();
  await team.reactivate();
  await ended(untouched.download_url);
  const current = await issue(avatar.id, false, member);
  assert.deepEqual(await bytes(await get(current.download_url)), png);
  await held(server, 'hold get', () => get(current.download_url, {}, 410), async () => {
    await team.deactivate();
    await team.reactivate();
  });
  assert.deepEqual(await bytes(await get(url)), png); // a different user's grant is unaffected
  console.log('PASS: reactivation never revives a grant, even unused or in flight');
  await team.privateMember(false);
  await get(url, { 'if-none-match': tag }, 404);
  await get(path, { ...direct, range: 'bytes=999-' }, 404);
  await team.privateMember(true);
  await server.faultAt('get');
  await get(path, member, 404);
  await get(url, {}, 503);
  await issue(file.id, true, admin, 503);
  await server.faultAt(null);
  await team.changeObject(file.id, '../other');
  await get(url, {}, 404);
  await issue(file.id, true, admin, 404);
  await team.changeObject(file.id, object.split('/').at(-1));
  for (const size of ['0', '9007199254740993']) {
    await team.changeSize(file.id, size);
    await get(url, {}, 503);
    await get(path, member, 404);
  }
  await team.changeSize(file.id, png.length);
  await bucket.put(object, Buffer.alloc(png.length));
  await get(url, {}, 503);
  await issue(file.id, true, admin, 503);
  await bucket.put(object, 'short');
  await get(url, {}, 503);
  await issue(file.id, false, admin, 503);
  await bucket.delete(object);
  await get(url, {}, 404);
  await get(url, {}, 404, 'HEAD');
  for (const inline of [false, true]) await issue(file.id, inline, admin, 404);
  await bucket.put(object, png, { sha256: createHash('sha256').update(png).digest() });
  await held(server, 'hold get', () => get(url, {}, 404), async () => {
    await call('harbour/channel.show', general);
    await team.privateMember(false);
  });
  await team.privateMember(true);
  const writer = { authorization: 'Bearer moot_not-a-real-writer' };
  const tokenUrl = (await issue(file.id, false, writer)).download_url;
  await held(server, 'hold get', () => issue(file.id, true, writer, 401), () => team.revokeWriter());
  await ended(tokenUrl);
  await team.seedWriter();
  assert.deepEqual(await bytes(await get(url)), png);
  console.log('PASS: keyed and direct GET/HEAD, private channel and avatar checks, ranges, headers, revocation and missing R2 bytes');
}

async function inlineFiles(mf, server, call, team) {
  const bucket = await mf.getR2Bucket('FILES');
  const prefix = `workspaces/1/${(await server.info('harbour')).incarnation}/`;
  const counts = async () => JSON.parse(await team.fileCounts());
  const keys = async () => (await bucket.list({ prefix })).objects.map(o => o.key);
  const upload = (body, who, status) => call('harbour/file.upload', body, who, status);
  const show = (file_id, who, status) => call('harbour/file.show', { file_id }, who, status);
  const writer = { authorization: 'Bearer moot_not-a-real-writer' };
  const png = Buffer.from('\x89PNG\r\n\x1a\nand so on', 'latin1');
  const input = { name: '../folder\\Frame 1.png', content: png.toString('base64'), type: 'text/plain', width: 5, height: 6 };
  await team.seedWriter();
  for (const [who, status] of [[{}, 401], [serverToken, 401], [workspaceToken, 403], [session('cal'), 404],
    [{ ...admin, origin: 'https://other.example' }, 403], [{ 'x-moot-user': '1' }, 401]]) await upload(input, who, status);
  await call('bikes/file.upload', input, writer, 401);
  await upload({ ...input, object_key: 'mine' }, admin, 400);
  await upload({ ...input, staged: { name: 'mine' } }, admin, 400);
  await upload({ ...input, user_id: 2 }, admin, 400);
  await upload({ ...input, width: 65536 }, admin, 400);
  assert.equal((await upload({ name: 'url' })).file, null);
  for (const [content, message] of [['!', 'This is not base64.'], [' \n', 'This file is empty.']]) {
    const { error } = await upload({ name: 'a', content }, admin, 400);
    assert.deepEqual([error.message, error.field], [message, 'content']);
  }
  const over = await upload({ name: 'a', content: Buffer.alloc(180001).toString('base64') }, admin, 413);
  assert.deepEqual([over.error.code, over.error.field], ['too_large', 'content']);
  await upload({ name: 'a', content: 'a'.repeat(256 * 1024) }, admin, 413);
  assert.deepEqual(await counts(), { files: 0, objects: 0 });
  assert.deepEqual(await keys(), []);

  const first = await upload(input, { ...writer, 'x-moot-user': '2', 'x-moot-workspace': '2' });
  const id = first.file.id;
  assert.deepEqual(first, { upload_url: null, expires_at: null, file: { id, user_id: 1, message_id: null, name: 'Frame 1.png',
    type: 'image/png', size: png.length, width: 5, height: 6, url: `/harbour/files/${id}/Frame%201.png`, created_at: first.file.created_at } });
  const [original] = await keys();
  assert.match(original.slice(prefix.length), /^[a-f0-9]{64}$/);
  assert.deepEqual(Buffer.from(await (await bucket.get(original)).arrayBuffer()), png);
  assert.equal((await mf.dispatchFetch(site + first.file.url)).status, 401);
  await team.inspectShows(true);
  assert.deepEqual(await show(id, workspaceToken), first.file);
  assert.equal(await team.inspectedBytes(), png.toString('hex'));
  const denied = await show(id, member, 404);
  assert.equal(await team.inspectedBytes(), null);
  assert.deepEqual(denied, await show(999, member, 404));
  for (const id of [Number.MAX_SAFE_INTEGER, 2 ** 53, Number.MIN_SAFE_INTEGER, -(2 ** 53)]) {
    assert.deepEqual(await show(id, admin, 404), denied);
  }
  await show(id, {}, 401);
  await call('bikes/file.show', { file_id: id }, admin, 404);
  assert.equal((await call('harbour/file.delete', { file_id: id }, admin, 400)).error.field, 'sure');

  const copies = await Promise.all([upload(input), upload(input)]);
  assert.notEqual(copies[0].file.id, copies[1].file.id);
  assert.deepEqual(await keys(), [original]);
  await team.shareFixtures(id, copies[0].file.id);
  await show(id, member, 404); // private channel
  assert.equal(await team.inspectedBytes(), null);
  await show(copies[0].file.id, member); // avatar
  assert.equal(await team.inspectedBytes(), png.toString('hex'));

  await downloads(mf, server, team, call, await show(id), copies[0].file, png, original);
  for (const fault of ['get', 'missing reply']) {
    await server.faultAt(fault);
    const failed = await upload(input, admin, 503);
    assert.ok(!JSON.stringify(failed).includes('private'));
  }
  await server.faultAt(null);
  // Even identical bytes without the single-put checksum cannot be downloaded or shared.
  for (const broken of [Buffer.alloc(1), Buffer.alloc(png.length), png]) {
    await bucket.put(original, broken);
    await upload(input, admin, 503);
    assert.deepEqual(await keys(), [original]);
    assert.deepEqual(await counts(), { files: 3, objects: 1 });
  }
  await bucket.delete(original);
  await server.faultAt('put');
  await upload(input, admin, 503);
  assert.deepEqual(await counts(), { files: 3, objects: 1 });
  await server.faultAt(null);
  await upload(input);
  const [replacement] = await keys();
  assert.notEqual(replacement, original);
  await show(id);
  assert.equal(await team.inspectedBytes(), png.toString('hex'));
  await team.inspectShows(false);

  const small = { name: '..', type: 'image/png', content: 'aGk', width: 1, height: 2 };
  await server.faultAt('lost put');
  await upload(small, admin, 503);
  await server.faultAt(null);
  assert.deepEqual(await counts(), { files: 4, objects: 1 });
  assert.equal((await keys()).length, 2); // ambiguous writes are left for a sweep
  await server.faultAt('after publication');
  await upload(small, admin, 503);
  await server.faultAt(null);
  assert.deepEqual(await counts(), { files: 5, objects: 2 });
  const uncertain = await keys();
  assert.equal(uncertain.length, 3); // the committed object survived its lost reply
  await server.faultAt('get');
  await upload(small, admin, 503);
  await server.faultAt(null);
  assert.deepEqual(await keys(), uncertain);
  const retry = (await upload(small)).file;
  assert.deepEqual([retry.name, retry.type, retry.width, retry.height], ['file', 'application/octet-stream', null, null]);
  assert.deepEqual(await keys(), uncertain);
  const lines = Buffer.alloc(180000, 97).toString('base64').match(/.{1,76}/g).join('\r\n');
  const download = (file_id, status) => call('harbour/file.download', { file_id, inline: true }, admin, status);
  const plain = await download(retry.id);
  assert.deepEqual([plain.content, plain.content_is_base64], ['hi', false]);
  const unsafe = (await upload({ name: '"茶.svg', type: 'image/svg+xml', content: 'YQBi' })).file;
  const binary = await download(unsafe.id);
  assert.deepEqual([binary.content, binary.content_is_base64], ['YQBi', true]);
  const svg = await mf.dispatchFetch(binary.download_url);
  assert.equal(svg.headers.get('content-type'), 'application/octet-stream');
  assert.equal(svg.headers.get('content-disposition'), `attachment; filename="__.svg"; filename*=UTF-8''%22%E8%8C%B6.svg`);
  assert.equal(await svg.text(), 'a\0b');
  for (const extra of ['', 'a']) {
    const text = '🎉'.repeat(20_000) + extra;
    const item = (await upload({ name: 'emoji', content: Buffer.from(text).toString('base64') })).file;
    const result = await download(item.id, extra ? 400 : 200);
    if (extra) assert.equal(result.error.field, 'inline');
    else assert.equal(result.content, text);
  }
  const large = (await upload({ name: 'large', content: lines })).file;
  assert.equal(large.size, 180000);
  assert.equal((await download(large.id, 400)).error.field, 'inline');
  const picture = Buffer.concat([png, Buffer.alloc(180000 - png.length)]);
  const frame = (await upload({ name: 'large.png', content: picture.toString('base64') })).file;
  await held(server, null, () => server.holdBuffers(49 * 1024 * 1024), async () => {
    await download(frame.id, 503);
    assert.equal((await download(retry.id)).content, 'hi');
  });
  assert.equal((await download(frame.id)).content, picture.toString('base64'));
  assert.equal(await server.fits(50 * 1024 * 1024), true);
  console.log('PASS: inline text, binary, unsafe media type, UTF-16 limits, bounded inline buffers and retry');
  // Independent pressure cases share the same files, not a burst of attempts.
  await team.expireUploads();
  await uploadCapacity(mf, server, call, writer, { name: 'large', content: lines });
  await team.expireUploads();
  await streamedFiles(mf, server, team, call, writer, png, keys, counts);
  const fresh = { name: 'new', content: 'bmV3' };
  const initial = await keys(), start = await counts();
  await held(server, 'hold put', () => upload(fresh, writer, 401), async () => {
    await call('bikes/channel.show', general);
    await call('harbour/channel.show', general);
    assert.deepEqual(await counts(), start);
    await team.revokeWriter();
  });
  await team.seedWriter();
  await held(server, 'hold get', () => upload(input, writer, 403), async () => {
    await call('bikes/channel.show', general);
    await team.restrictWriter();
  });
  await held(server, 'hold put', () => upload(fresh, member, 404), () => team.deactivate());
  await team.reactivate();
  await held(server, 'hold put', () => upload(fresh, member, 404), async () => {
    await team.deactivate();
    await team.reactivate();
  });
  assert.deepEqual(await counts(), start);
  assert.deepEqual(await keys(), initial);
  const old = (await download(retry.id)).download_url;
  await held(server, 'hold put', () => upload(fresh, admin, 404), async () => {
    assert.equal((await server.remove('harbour'))[0], 200);
    await call('workspace.restore', { address: 'harbour' }); // same user and stamp, newer generation
  });
  assert.equal((await mf.dispatchFetch(old)).status, 410);
  assert.deepEqual(await counts(), start);
  assert.deepEqual(await keys(), initial); // remove only the refused fresh names, never the shared one

  await held(server, 'hold put', () => upload(fresh, admin, 503), async () => {
    await upload(fresh); // another first publication wins while the first put is waiting
    assert.equal((await keys()).length, initial.length + 2);
  });
  const winner = await keys();
  assert.equal(winner.length, initial.length + 1);
  await upload(fresh); // a clean retry verifies and shares the winner
  assert.deepEqual(await keys(), winner);
  assert.deepEqual(await counts(), { files: start.files + 2, objects: start.objects + 1 });
  await held(server, 'hold put', () => upload({ name: 'one', content: 'eA==' }, member, 413), () => team.fillAllowance());
  assert.deepEqual(await keys(), winner);
  const rows = await counts();
  assert.deepEqual(rows, { files: start.files + 3, objects: start.objects + 1 }); // just the synthetic quota row
  for (const content of ['aGk=', 'eA==']) assert.match((await upload({ name: 'a', content }, member, 413)).error.message, /1 GB/);
  assert.deepEqual(await keys(), winner);
  assert.deepEqual(await counts(), rows);
  const bikes = async () => (await bucket.list({ prefix: 'workspaces/2/' })).objects.map(o => o.key);
  const previous = await bikes();
  await held(server, 'hold put', () => call('bikes/file.upload', fresh, session('cal'), 401), () => server.forget(13));
  assert.deepEqual(await bikes(), previous);
  console.log('PASS: held R2 allows other calls, rechecks revoked sessions, token rights, generation, quota and concurrent publication');
  console.log('PASS: HTTP inline uploads, authorized R2 read-back, private files and avatars, limits, verified sharing, repair and lost replies');
  return retry;
}

// Only HTTP requests in this runtime. Holding a test stub to Server across the wait
// would hide workerd putting the idle object to sleep and dropping its address book.
async function idleFileAddresses(_, mf) {
  const call = operations(mf);
  const issue = () => call('harbour/file.upload', { name: 'idle.txt' });
  const state = async () => (await mf.dispatchFetch('http://127.0.0.1/', { headers: { 'file-memory': 'yes' } })).json();
  const first = await issue();
  await post(mf, first.upload_url, null, {}, 400);
  assert.equal((await state()).until, first.expires_at);
  await wait(16_000);
  const file = await post(mf, first.upload_url, 'idle');
  const released = await state();
  assert.equal(released.until, 0);
  await call('harbour/channel.show', general);
  await wait(16_000);
  assert.notEqual((await state()).born, released.born, 'Server should sleep after the last upload');

  const download = await call('harbour/file.download', { file_id: file.id });
  await wait(10);
  const second = await issue();
  assert.ok(second.expires_at > download.expires_at);
  assert.equal((await state()).until, second.expires_at);
  await post(mf, second.upload_url, 'two');
  await call('harbour/channel.show', general);
  assert.equal((await state()).until, download.expires_at);
  await wait(16_000);
  const bytes = await mf.dispatchFetch(download.download_url);
  assert.equal(bytes.status, 200);
  assert.equal(await bytes.text(), 'idle');
  assert.equal((await state()).until, download.expires_at);
  console.log('PASS: idle upload retry and download survive sleep intervals, last use releases Server and never extends a grant');
}

export async function filePages(run, policy) {
  const html = '<!doctype html><title>moot fixture</title><div id="root"></div>';
  const opened = [{ accept: 'text/html,application/xhtml+xml,*/*;q=0.8' }, { accept: '*/*', 'sec-fetch-mode': 'navigate' }];
  const denied = site + '/harbour/files/1/private.txt?detail=not-a-real-secret';
  const headers = { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'public, max-age=3600',
    'content-security-policy': "default-src *", 'set-cookie': 'private=not-real', etag: 'private', 'x-asset': 'private' };
  let calls = 0, clean = true, asset = () => new Response(html, { headers });
  const fetch = request => {
    calls++;
    clean &&= request.method === 'GET' && request.url === site + '/' && !request.body &&
      [...request.headers.keys()].every(name => name === 'host');
    return asset();
  };
  const original = async (response, status, method) => {
    assert.equal(response.status, status);
    assert.equal(response.headers.get('content-type'), 'application/json');
    assert.equal(response.headers.get('cache-control'), 'no-store');
    if (method === 'HEAD') assert.equal(await response.text(), '');
    else return (await response.json()).error;
  };
  await run(async (_, mf) => {
    const { call, create, team, server } = await fixture(mf);
    await server.seed();
    await create('harbour');
    await team(1).seed();
    await call('invite.join', link, member);
    const { file } = await call('harbour/file.upload', { name: 'private.txt', content: 'aGk=' });
    await team(1).attachFiles(1, [file.id], '', null, 2);
    const { download_url: keyed } = await call('harbour/file.download', { file_id: file.id });
    const get = (url, headers, method) => mf.dispatchFetch(url, { method, headers, redirect: 'manual' });
    const page = async (url, who, status, method) => {
      const before = calls;
      const response = await get(url, { range: 'bytes=1-2', 'if-none-match': '*', ...who,
        referer: 'https://other.example/private', 'x-moot-user': 'private' }, method);
      assert.equal(response.status, status);
      assert.equal(await response.text(), method === 'HEAD' ? '' : html);
      assert.equal(calls, before + 1);
      assert.ok(clean, 'the asset request included a caller-controlled value');
      assert.deepEqual(Object.fromEntries([...response.headers].filter(([name]) => name !== 'content-length')), {
        'cache-control': 'no-store', 'content-security-policy': policy, 'content-type': 'text/html; charset=utf-8',
        'referrer-policy': 'same-origin', 'x-content-type-options': 'nosniff',
      });
    };
    for (const method of ['GET', 'HEAD']) {
      for (const open of opened) {
        for (const [who, status] of [[{}, 401], [session('cal'), 404], [member, 404], [{ ...admin, ...serverToken }, 401]]) {
          for (const url of [denied, site + '/harbour/files/999/none', site + '/nowhere/files/1/none',
            site + '/harbour/files/9223372036854775807/none', site + '/harbour/files/18446744073709551616/none']) {
            await page(url, { ...open, ...who }, status, method);
          }
        }
      }
    }
    console.log('PASS: GET and HEAD file pages for signed-out, nonmember, hidden, missing and oversized ids use only the trusted root and native policy');

    for (const method of ['GET', 'HEAD']) {
      // Native matches the literal path before decoding parameters. These are ordinary missing workspaces.
      for (const first of ['%61pi', '%66iles', '%61ssets', 'API', 'settings']) {
        await page(`${site}/${first}/files/%31/a%2Fb`, opened[0], 401, method);
      }
      const before = calls;
      await server.faultAt('before Call');
      for (const first of ['api', 'files']) {
        for (const [suffix, who] of [['1/a', opened[0]], ['%31/a%2Fb', { ...admin, ...opened[1] }],
          ['1/a', member], ['1/a?key=not-a-real-key', opened[0]]]) {
          const response = await get(`${site}/${first}/files/${suffix}`, who, method);
          const error = await original(response, 404, method);
          assert.equal(response.headers.get('x-content-type-options'), 'nosniff');
          assert.equal(response.headers.get('referrer-policy'), 'same-origin');
          if (method === 'GET') assert.deepEqual([error.code, error.message, error.open_url],
            ['not_found', 'There is nothing here.', null]);
        }
      }
      await server.faultAt(null);
      // /assets/ instead gets the native missing-asset response only in place of a page.
      const path = site + '/assets/files/1/a';
      for (const who of [opened[0], { ...admin, ...opened[1] }]) {
        const response = await get(path, who, method);
        assert.equal(response.status, 404);
        assert.equal(response.headers.get('content-type'), null);
        assert.equal(response.headers.get('cache-control'), 'no-cache');
        assert.equal(response.headers.get('x-content-type-options'), 'nosniff');
        assert.equal(response.headers.get('referrer-policy'), 'same-origin');
        assert.equal(await response.text(), '');
      }
      await original(await get(path, {}, method), 401, method);
      await original(await get(path, admin, method), 404, method);
      await original(await get(path + '?key=not-a-real-key', opened[0], method), 410, method);
      assert.equal(calls, before, 'a reserved prefix must not request the shell');
    }
    console.log('PASS: literal api and files precede file admission; assets suppresses only pages, never JSON or ended addresses');

    const before = calls;
    for (const method of ['GET', 'HEAD']) {
      for (const within of [{}, { accept: '*/*' }, { accept: 'image/avif,image/webp,*/*;q=0.8', 'sec-fetch-mode': 'no-cors' }]) {
        await original(await get(denied, within, method), 401, method);
        await original(await get(denied, { ...member, ...within }, method), 404, method);
      }
      await original(await get(denied + '&key=not-a-real-key', { ...admin, ...opened[0] }, method), 410, method);
      for (const [url, who] of [[denied, admin], [keyed, {}]]) {
        const direct = await get(url, { ...who, ...opened[0] }, method);
        assert.equal(direct.status, 200);
        assert.ok(direct.headers.get('content-security-policy').endsWith('; sandbox'));
        assert.equal(await direct.text(), method === 'HEAD' ? '' : 'hi');
        for (const [ranges, status] of [[{ range: 'bytes=1-' }, 206], [{ 'if-none-match': '*' }, 304], [{ range: 'bytes=99-' }, 416]]) {
          const bytes = await get(url, { ...who, ...opened[1], ...ranges }, method);
          assert.equal(bytes.status, status);
          assert.ok(!bytes.headers.get('content-type')?.includes('html'));
          await bytes.arrayBuffer();
        }
      }
      for (const url of [site + '/files/1/a', site + '/harbour/%66iles/1/a', site + '/harbour/files/1', site + '/harbour/files/1/a/b',
        site + '/harbour/api/v1/file.download', site + '/worker.mjs', site + '/moot_cloudflare_bg.wasm',
        site + '/assets/worker.mjs', site + '/index.html', 'https://other.example/harbour/files/1/a']) {
        const response = await get(url, opened[0], method);
        assert.equal(response.status, 404);
        assert.equal(await response.text(), '');
      }
    }
    await call('harbour/file.download', { file_id: file.id }, { ...member, ...opened[0] }, 404);
    assert.equal((await get(denied, opened[0], 'POST')).status, 404);
    await server.faultAt('get');
    await original(await get(denied, { ...admin, ...opened[0] }, 'GET'), 503, 'GET');
    await server.faultAt(null);
    assert.equal(calls, before);
    const bucket = await mf.getR2Bucket('FILES');
    await bucket.delete((await bucket.list()).objects[0].key);
    await page(keyed, { ...opened[0], 'if-none-match': '"miss"' }, 404, 'GET'); // A real key must not reach the binding either.
    console.log('PASS: no shell for API, pictures, programs, successful files, ranges, failed storage, ended keys, other origins or Worker sources; no key forwarded on missing bytes');

    const plain = await original(await get(denied, member, 'GET'), 404, 'GET');
    for (const broken of [() => new Response('private', { status: 404, headers }),
      () => new Response('private', { headers: { 'content-type': 'text/htmlx' } }),
      () => new Response('private', { headers: { ...headers, 'content-range': 'bytes 0-6/100' } }),
      () => new Response('private', { status: 302, headers: { ...headers, location: site + '/elsewhere' } }),
      () => new Response('', { headers }), () => new Response(Uint8Array.of(255), { headers }),
      () => new Response('x'.repeat(256 * 1024 + 1), { headers })]) {
      asset = broken;
      const before = calls;
      assert.deepEqual(await original(await get(denied, { ...member, ...opened[0] }, 'GET'), 404, 'GET'), plain);
      await original(await get(denied, opened[1], 'HEAD'), 401, 'HEAD');
      assert.equal(calls, before + 2, 'never follow an asset redirect');
    }
  }, fetch);
  await run(async (_, mf) => {
    await original(await mf.dispatchFetch(denied, { headers: opened[0] }), 401, 'GET');
    console.log('PASS: missing, redirected, invalid, oversized and failed assets preserve the original file refusal');
    const start = performance.now();
    const result = await mf.dispatchFetch('http://127.0.0.1/', {
      headers: { 'slow-assets': 'yes' }, signal: AbortSignal.timeout(40_000),
    });
    assert.deepEqual(await result.json(), [Array(4).fill([401, 'unauthorized']), ['late', 'rejected', 'slow']]);
    assert.ok(performance.now() - start >= 29_000);
    console.log('PASS: one shell deadline covers fetch and body, cancels even late bodies and releases buffers without waiting for cancellation');
  });
}

export async function routing(run) {
  await run(async (_, mf) => {
    const { server, call, create, team } = await fixture(mf);
    await server.seed();
    const first = await create('harbour');
    assert.equal(first.id, 1);
    assert.equal((await create('bikes')).id, 2);
    await team(1).seed();
    assert.equal((await call('harbour/channel.show', general)).name, 'general');
    assert.equal((await call('bikes/channel.show', general)).name, 'general');
    await call('harbour/channel.show', general, { 'x-moot-user': '1', 'x-moot-account': '11' }, 401);
    await call('harbour/channel.show', general, session('cal'), 404);
    await call('harbour/channel.show', general, { ...admin, origin: 'https://elsewhere.example' }, 403);
    await call('harbour/channel.show', general, { cookie: admin.cookie }, 403);
    await call('harbour/channel.show', general, { ...admin, ...serverToken }, 401);
    for (const address of ['harbour', 'missing']) {
      for (const [headers, expected] of [[serverToken, 401], [member, 404]]) {
        for (const type of [{}, { 'content-type': 'application/json' }]) {
          for (const byte of [123, 255]) {
            const response = await mf.dispatchFetch(`${site}/${address}/api/v1/channel.show`, {
              method: 'POST', headers: { ...headers, ...type }, body: new Uint8Array([byte]),
            });
            assert.equal(response.status, expected);
            // Consume Miniflare's shared response stream before another await lets Undici reclaim it.
            const { error } = await response.json();
            assert.equal(await server.lastLookup(), address === 'harbour' ? '1:Call' : '0:Call');
            if (expected === 401) assert.equal(error.open_url, `${site}/${address}/settings/tokens`);
            else assert.equal(error.code, 'not_found');
          }
        }
      }
    }
    const invalid = await mf.dispatchFetch(`${site}/harbour/api/v1/channel.show`, {
      method: 'POST', headers: { ...admin, 'content-type': 'application/json' }, body: new Uint8Array([255]),
    });
    assert.equal(invalid.status, 400);
    assert.equal((await call('invite.join', link, {}, 401)).error.open_url, link.url);
    const foreign = { url: link.url.replace('moot.', 'another.') };
    assert.equal((await call('invite.join', foreign, {}, 401)).error.open_url, `${site}/account/tokens`);
    await call('account.show', {}, { ...admin, ...workspaceToken }, 401);
    await call('bikes/channel.show', general, workspaceToken, 401);
    await call('harbour/channel.show', general, workspaceToken);
    await call('workspace.list', {}, serverToken, 403);
    await call('account.show', {}, serverToken);
    await call('workspace.create', { name: 'Never', address: 'never' }, serverToken, 403);
    await call('workspace.list', {}, member, 403);
    await call('workspace.delete', { address: 'harbour' }, admin, 403);
    for (const path of ['/receive', '/server', '/workspaces/1', '/api/internal/receive']) {
      assert.equal((await mf.dispatchFetch(site + path, { method: 'POST', headers: admin })).status, 404);
    }
    assert.equal((await mf.dispatchFetch('https://elsewhere.example/api/v1/account.show', { method: 'POST', headers: admin })).status, 404);
    assert.equal((await call('invite.show', link, {})).me, 'none');
    await call('invite.join', { url: link.url.replace('moot.', 'another.') }, member, 400);
    await server.faultAt('after Join');
    await call('invite.join', link, member, 503);
    await server.faultAt(null);
    // Another account joins before alarm repair. It must not erase the first join's repair marker.
    await call('invite.join', link, admin);
    assert.equal((await server.info('harbour')).memberships, 2);
    assert.equal(await server.runRepair(), true);
    assert.equal((await call('invite.join', link, member)).address, 'harbour');
    assert.equal((await call('invite.show', link, member)).me, 'in');
    assert.equal(JSON.parse(await team(1).state()).used, 1);
    assert.deepEqual((await call('account.show', {}, member)).workspaces.map(w => w.address), ['harbour']);
    assert.deepEqual((await call('account.show', {})).workspaces.map(w => w.address), ['bikes', 'harbour']);
    await call('harbour/channel.show', general, member);
    await call('bikes/channel.show', general, member, 404);
    await call('harbour/channel.show', { channel: 'plans' }, admin);
    await call('harbour/channel.show', { channel: 'plans' }, member, 404);
    await team(2).seed();
    const bikes = { url: link.url.replace('/harbour/', '/bikes/') };
    await server.faultAt('after Join');
    await call('invite.join', bikes, session('cal'), 503);
    await server.faultAt(null);
    const [status, deleted] = await server.remove('bikes');
    assert.equal(status, 200);
    assert.equal(deleted.people_count, 2);
    assert.equal((await server.info('bikes')).memberships, 2);
    assert.ok((await call('account.show', {}, session('cal'))).workspaces[0].deleted_at);
    await call('workspace.restore', { address: 'bikes' });
    console.log('PASS: trusted routing, UID membership, private channel, token scope, origin, switching and retry after lost invite reply');
    await server.faultAt('after Initialize');
    await create('repair', 503);
    assert.equal(await server.armed(), true);
    assert.equal((await server.info('repair')).ready, 0);
  });
  let saved, expired, expiredUpload;
  await run(async (_, mf) => {
    const { server, call, team } = await fixture(mf);
    saved = await inlineFiles(mf, server, call, team(1));
    expiredUpload = (await call('harbour/file.upload', { name: 'restart' })).upload_url;
    expired = (await call('harbour/file.download', { file_id: saved.id })).download_url;
  });
  await run(async (_, mf) => {
    const { server, call, create, team } = await fixture(mf);
    assert.equal((await mf.dispatchFetch(expired, { headers: admin })).status, 410);
    await post(mf, expiredUpload, 'x', admin, 410);
    const restored = await mf.dispatchFetch(site + saved.url, { headers: admin });
    assert.equal(await restored.text(), 'hi');
    console.log('PASS: a new Server instance forgets file keys, not R2 bytes');
    await team(1).inspectShows(true);
    assert.deepEqual(await call('harbour/file.show', { file_id: saved.id }), saved);
    assert.equal(await team(1).inspectedBytes(), Buffer.from('hi').toString('hex'));
    await team(1).inspectShows(false);
    await server.faultAt('before Probe');
    assert.equal(await server.runRepair(), false);
    await create('repair', 409);
    await call('repair/channel.show', general, admin, 404);
    await server.faultAt(null);
    for (const [address, fault] of [['repair'], ['reserve', 'before Probe'], ['empty', 'before Initialize'], ['publish', 'after Reconcile']]) {
      if (fault) {
        await server.faultAt(fault);
        await create(address, 503);
        await server.faultAt(null);
      }
      const before = await server.info(address);
      assert.deepEqual([before.ready, before.memberships, before.actions], [0, 0, 0]);
      assert.deepEqual(await Promise.all([server.runRepair(), server.runRepair()]), [true, true]);
      const after = await server.info(address);
      assert.deepEqual([after.id, after.ready, after.memberships, after.actions], [before.id, 1, 1, 1]);
      assert.deepEqual(JSON.parse(await team(after.id).state()), { bytes: 32, users: 1, members: 1, events: 5, used: null });
      await create(address, 409); // also the outcome when publication succeeded but its HTTP reply was lost
    }
    await server.faultAt('after Initialize');
    await create('alarm', 503);
    await server.faultAt(null);
    await server.armNow();
    const stop = Date.now() + 5000;
    while (!(await server.info('alarm')).ready && Date.now() < stop) await wait(25);
    assert.equal((await server.info('alarm')).actions, 1);
    console.log('PASS: persistent reservations, failed probe, lost replies, concurrent repair, exactly one membership and action, actual alarm delivery');

    const started = performance.now();
    const result = await mf.dispatchFetch('http://127.0.0.1/', {
      headers: { 'slow-json': 'yes' }, signal: AbortSignal.timeout(40_000),
    });
    assert.deepEqual(await result.json(), [503, 401, 403, 400, 'The request broke off.', 3]);
    assert.ok(performance.now() - started >= 29_000);
    console.log('PASS: incomplete inline JSON releases buffers and reports timeout only after admission');

    const rawStart = performance.now();
    const raw = await mf.dispatchFetch('http://127.0.0.1/', {
      headers: { 'slow-raw': 'yes' }, signal: AbortSignal.timeout(40_000),
    });
    const tooBig = [413, 'plan.pdf is too big. The limit is 50 MB.'];
    assert.deepEqual(await raw.json(), [tooBig, tooBig,
      [400, 'The request broke off.'], [400, 'The request broke off.'], [200, 3]]);
    assert.ok(performance.now() - rawStart >= 29_000);
    assert.equal(await server.fits(50 * 1024 * 1024), true);
    console.log('PASS: oversized Content-Length and chunked body, short body and raw idle deadline release buffers and allow same-key retry');

    const bucket = await mf.getR2Bucket('FILES');
    const before = await server.info('harbour');
    const prefix = `workspaces/1/${before.incarnation}/`;
    const other = [`workspaces/1/other/file`, `workspaces/11/${before.incarnation}/file`, `workspaces/2/${(await server.info('bikes')).incarnation}/file`];
    for (const key of [prefix + 'file', ...other]) await bucket.put(key, 'private');
    assert.equal((await server.remove('harbour'))[0], 200);
    await call('harbour/channel.show', general, admin, 404);
    await call('harbour/channel.show', general, workspaceToken, 401);
    await call('invite.show', link, member, 404);
    assert.ok((await call('account.show', {}, member)).workspaces[0].deleted_at);
    await server.age('harbour', 13, false);
    assert.equal(await server.runRepair(), true);
    await server.faultAt('before Advance');
    await call('workspace.restore', { address: 'harbour' }, admin, 503);
    await server.faultAt(null);
    assert.ok((await call('account.show', {})).workspaces.some(w => w.address === 'bikes'));
    await call('harbour/channel.show', general, serverToken, 401);
    assert.equal(await server.lastLookup(), '0:Call');
    const absent = await call('invite.show', { url: link.url.replace('/harbour/', '/absent/') }, {}, 404);
    assert.equal(await server.lastLookup(), '0:Invite');
    assert.deepEqual(await call('invite.show', link, {}, 404), absent);
    await call('workspace.restore', { address: 'harbour' });
    await call('harbour/channel.show', general, member);
    await call('harbour/channel.show', general, workspaceToken);
    assert.ok(await bucket.head(prefix + 'file'));
    await team(1).deactivate();
    await call('harbour/channel.show', general, member, 404);
    await server.forget(12);
    await call('account.show', {}, member, 401);
    assert.equal((await server.remove('harbour'))[0], 200);
    await server.age('harbour', 15, true);
    assert.equal(await server.runRepair(), true);
    assert.equal((await server.info('harbour')).purging, 0);
    // Install each refusal before making the next purge step possible.
    await team(1).replaceStamp('not-this-object');
    await server.age('harbour', 15, false);
    assert.equal(await server.runRepair(), false);
    assert.ok(await bucket.head(prefix + 'file'));
    await server.faultAt('after Forget');
    await team(1).replaceStamp(before.incarnation);
    await server.armNow();
    // The alarm dispatches the drain in waitUntil. Wait for both durable writes, not just the seal.
    await until(async () => (await server.info('harbour'))?.files_gone && await team(1).state() === null,
      'lost Forget did not leave the purging directory entry and an empty workspace');
    assert.equal(await server.lastLookup(), '1:Forget');
    assert.equal(await server.runRepair(), false);
    assert.equal((await server.info('harbour')).purging, 1);
    await call('workspace.restore', { address: 'harbour' }, admin, 503);
    await server.faultAt(null);
    assert.equal(await server.runRepair(), true);
    assert.equal(await server.info('harbour'), undefined);
    assert.equal(await team(1).state(), null);
    assert.equal(await bucket.head(prefix + 'file'), null);
    for (const key of other) assert.ok(await bucket.head(key));
    await call('bikes/channel.show', general);
    assert.ok((await create('harbour')).id > 2);
    console.log('PASS: delete, restore, grace after a clock jump, stale-object refusal, retry after purge, unrelated objects and files untouched');

    // Seven active workspaces. Free one place and fill the four slots while one probe is uncertain.
    assert.equal((await server.remove('bikes'))[0], 200);
    await server.faultAt('before Probe');
    for (const address of ['north', 'south', 'west', 'east']) await create(address, 503);
    await server.faultAt(null);
    assert.equal(await server.runRepair(), true);
    await server.faultAt('before Reconcile');
    await call('workspace.restore', { address: 'bikes' }, admin, 409);
    await server.faultAt(null);
    assert.equal((await call('workspace.list', {})).items.length, 11);
    assert.equal((await server.remove('north'))[0], 200);
    await call('workspace.restore', { address: 'bikes' });
    await call('bikes/channel.show', general);
    console.log('PASS: pending work counts toward capacity; a refused restore does not touch the closed workspace');
    const missing = await server.info('north');
    const orphan = `workspaces/${missing.id}/${missing.incarnation}/file`;
    await bucket.put(orphan, 'private');
    await team(missing.id).erase();
    await server.age('north', 15, false);
    assert.equal(await server.runRepair(), false);
    assert.ok(await bucket.head(orphan));
    assert.equal((await server.info('north')).id, missing.id);
    assert.equal(await team(missing.id).state(), null);
    console.log('PASS: an empty database is not permission to remove any files or release the address');
  });
  await run(idleFileAddresses);
}

export async function uploadLimits(run) {
  const writer = { authorization: 'Bearer moot_not-a-real-writer' };
  const other = { authorization: 'Bearer moot_not-a-real-other' };
  const name = { name: 'note' }, inline = { ...name, content: 'aGk=' }, invalid = { ...name, content: '!' };
  const direct = files + '?name=note';
  const limit = 256 * 1024;
  const oversized = { ...name, content: 'a'.repeat(limit + 1 - JSON.stringify({ ...name, content: '' }).length) };
  const tooLarge = ({ error }) => assert.deepEqual([error.code, error.message, error.field],
    ['too_large', 'That is too much for one request.', null]);
  const limited = ({ error }) => assert.deepEqual([error.code, error.retry_after, error.message],
    ['rate_limited', 1, 'Too many tries. Wait 1 second and try again.']);
  const now = Date.now() + 60_000;
  const freeze = async (server, ws, elapsed) => {
    await server.at(now + elapsed);
    await ws.freezeAdmission(now + elapsed);
  };
  await run(async (_, mf) => {
    const { call, create, team, server } = await fixture(mf);
    await server.seed();
    await create('harbour');
    await create('bikes');
    const ws = team(1);
    await ws.seed();
    await ws.seedWriter();
    await ws.seedWriter('other');
    await call('invite.join', link, member);
    await freeze(server, ws, 0);
    const upload = (body, who, status) => call('harbour/file.upload', body, who, status);
    // Exactly 256 KiB still fits. Above it, admission precedes the input error, even with bad content type.
    const url = site + '/harbour/api/v1/file.upload';
    await post(mf, url, JSON.stringify(name).padEnd(limit), { ...admin, 'content-type': 'application/json' });
    tooLarge(await post(mf, url, new Blob([JSON.stringify(oversized)]).stream(), writer, 413));
    for (const [who, status] of [[{}, 401], [serverToken, 401], [session('cal'), 404], [workspaceToken, 403],
      [{ ...admin, origin: 'https://other.example' }, 403]]) await upload(oversized, who, status);
    assert.equal((await upload({ ...name, oversized: true }, admin, 400)).error.field, 'oversized');
    await upload(name, { ...writer, oversized: 'true' });
    // A session and two writers share a user. Publishing a shared object costs nothing more.
    const key = (await upload(name, admin)).upload_url;
    await upload(inline, admin);
    await upload(inline, writer);
    await upload({}, writer, 400);
    await upload(invalid, workspaceToken, 403);
    await post(mf, key, 'keyed');
    await post(mf, direct, 'direct', writer);
    await post(mf, direct, 'direct', admin);
    await post(mf, files, null, workspaceToken, 403); // raw counts before token rights
    await post(mf, key, 'already used', admin, 410);
    // Six attempts: two inline and four raw. No cost for issuance, bad fields or forbidden JSON.
    for (let i = 6; i < 60; i++) {
      assert.equal((await upload(invalid, other, 400)).error.field, 'content');
    }
    tooLarge(await upload(oversized, writer, 413)); // no uploader charge, even at the limit
    await upload(invalid, workspaceToken, 403); // JSON rights before the extra bucket
    limited(await upload(invalid, other, 429)); // before decoding
    limited(await post(mf, files, null, writer, 429)); // before header checks
    limited(await post(mf, direct, 'another', workspaceToken, 429));
    const retry = (await upload(name, other)).upload_url; // issuance still works
    limited(await post(mf, retry, 'wait', {}, 429));
    await upload(inline, member);
    await call('bikes/file.upload', inline, member, 404);
    await post(mf, direct.replace('harbour', 'bikes'), 'another workspace', admin);
    await freeze(server, ws, 999);
    limited(await post(mf, retry, 'still waiting', {}, 429));
    await freeze(server, ws, 1000);
    await post(mf, retry, 'retry');
    limited(await post(mf, direct, 'second', writer, 429));
    console.log('PASS: one upload per attempt across sessions and tokens, inline before decode, raw before rights, one-second refill and key retry');
  });
  await run(async (_, mf) => {
    const { call, team, server } = await fixture(mf);
    // The uploader debt survives a restart. Refill both buckets for an exact second burst.
    await freeze(server, team(1), 1000);
    limited(await post(mf, direct, 'after restart', admin, 429));
    await freeze(server, team(1), 61_000);
    const upload = (body, who, status) => call('harbour/file.upload', body, who, status);
    for (const who of [admin, writer]) {
      const key = (await upload(name, who)).upload_url;
      await upload(inline, who);
      await post(mf, direct, 'raw', who);
      // Ordinary counts JSON once, including overflow, but not raw or any storage recheck.
      tooLarge(await upload(oversized, who, 413));
      for (let i = 3; i < 300; i++) await upload({}, who, 400);
      limited(await upload(oversized, who, 429));
      limited(await upload(name, who, 429));
      await post(mf, key, 'keyed');
      await post(mf, direct, 'raw', who);
    }
    limited(await call('missing/file.upload', name, admin, 429));
    await upload(oversized, workspaceToken, 403);
    for (let i = 1; i < 300; i++) await upload({}, workspaceToken, 403);
    limited(await upload(oversized, workspaceToken, 429)); // ordinary before token rights
    console.log('PASS: oversized JSON counts once against session or token, never the uploader; sign-in, ordinary and rights precede 413');

    // Ben is in harbour, not bikes. A direct raw lookup with no user falls back to this session.
    const ws = team(1);
    const key = (await upload(name, member)).upload_url;
    const absent = [direct.replace('harbour', 'bikes'), direct.replace('harbour', 'missing')];
    for (const url of absent) await post(mf, url, 'absent', member, 404);
    for (let i = 3; i < 300; i++) await upload({}, member, 400);
    limited(await upload(name, member, 429));
    for (const url of absent) limited(await post(mf, url, 'absent', member, 429));
    await post(mf, direct, 'still a member', member);
    // Neither an initial gate refusal nor membership loss during publication is a lookup miss at Start.
    await server.changeGeneration('harbour', 1);
    try { await post(mf, direct, 'gate', member, 404); }
    finally { await server.changeGeneration('harbour', -1); }
    await held(server, 'hold put', () => post(mf, direct, 'recheck', member, 404), () => ws.deactivate());
    await post(mf, key, 'ended', {}, 410);
    await ws.reactivate();
    console.log('PASS: raw nonmember and missing address count once against the session, not a gate refusal, ended key or recheck');
    await upload(name, other);
    await freeze(server, team(1), 61_049);
    limited(await upload(invalid, writer, 429));
    await freeze(server, team(1), 61_050);
    await upload(inline, writer);
    await upload(inline, admin);
    limited(await upload(name, writer, 429));
    console.log('PASS: restart preserves uploader debt; 300 JSON calls per session or token, no raw or publication recharge, 50 ms refill');
  });
}

export async function uploadCleanup(run) {
  const day = 86_400_000, hour = 3_600_000;
  const empty = { files: 0, loose: 0, live: 0, staged: 0, pending: 0 };
  const input = text => ({ name: 'note', content: Buffer.from(text).toString('base64') });
  let first, orphan, prefix;
  await run(async (_, mf) => {
    const { call, create, team, server } = await fixture(mf);
    await server.seed();
    await create('harbour');
    const ws = team(1);
    const state = async () => JSON.parse(await ws.cleanup());
    const bucket = await mf.getR2Bucket('FILES');
    prefix = `workspaces/1/${(await server.info('harbour')).incarnation}/`;
    const keys = async () => (await bucket.list({ prefix })).objects.map(o => o.key);
    assert.equal(await ws.wake(), null);
    await ws.interruptPlan();
    await call('harbour/file.upload', input('no stage reply'), admin, 503);
    const guard = await ws.wake();
    assert.ok(guard && guard <= Date.now() + 60_000);
    assert.deepEqual(await keys(), []);
    assert.deepEqual(await state(), { ...empty, staged: 1 });
    await ws.sweep(guard);
    const earlier = Date.now() + 10 * 60_000;
    await ws.wakeAt(earlier);
    await server.faultAt('after Stage');
    await call('harbour/file.upload', input('no write'), admin, 503);
    assert.equal(await ws.wake(), earlier);
    assert.deepEqual(await keys(), []);
    assert.deepEqual(await state(), { ...empty, staged: 2 });
    await ws.sweep(earlier);
    assert.ok(await ws.wake() > earlier);
    await server.faultAt('lost put');
    await post(mf, files + '?name=lost', 'orphan', admin, 503);
    [orphan] = await keys();
    assert.ok(orphan);
    await server.faultAt('after publication');
    await call('harbour/file.upload', input('kept'), admin, 503);
    await server.faultAt(null);
    await wait(5);
    first = (await call('harbour/file.upload', input('kept'))).file;
    assert.deepEqual(await state(), { files: 2, loose: 2, live: 1, staged: 3, pending: 0 });
    assert.ok(await ws.wake() <= Date.now() + hour);
  });
  await run(async (_, mf) => {
    const { call, team, server } = await fixture(mf);
    const ws = team(1);
    const state = async () => JSON.parse(await ws.cleanup());
    const bucket = await mf.getR2Bucket('FILES');
    const keys = async () => (await bucket.list({ prefix })).objects.map(o => o.key);
    const upload = async (text, status) => (await call('harbour/file.upload', input(text), admin, status)).file;
    const now = Date.now();
    const later = now + 3 * day;
    await ws.wakeAt(later);
    await ws.sweep(now + hour);
    assert.equal(await bucket.head(orphan), null);
    assert.deepEqual(await state(), { files: 2, loose: 2, live: 1, staged: 0, pending: 3 });
    assert.equal(await (await mf.dispatchFetch(site + first.url, { headers: admin })).text(), 'kept');
    await bucket.put(orphan, 'late completion');
    await ws.sweep(first.created_at + day - 1);
    assert.deepEqual(await state(), { files: 1, loose: 1, live: 1, staged: 0, pending: 3 });
    assert.equal(await ws.wake(), first.created_at + day);
    const old = (await keys()).find(key => key !== orphan);
    await held(ws, 'hold delete', () => ws.sweep(first.created_at + day), async () => {
      assert.deepEqual(await state(), { ...empty, pending: 4 });
      await upload('kept'); // same digest, new object while the old removal is waiting
      assert.equal((await keys()).length, 3);
    });
    assert.equal(await bucket.head(old), null);
    await ws.sweep(now + day + hour);
    assert.deepEqual(await keys(), []);
    assert.deepEqual(await state(), empty);
    assert.equal(await ws.wake(), later);
    await ws.sweep(later);
    assert.equal(await ws.wake(), null);
    console.log('PASS: staging before R2, restart, lost publication and storage replies, two-pass removal, earliest alarm and concurrent reupload');

    // A malformed legacy mapping must neither block the batch nor authorize an R2 delete.
    const valid = 'a'.repeat(64);
    for (const name of ['old', valid]) {
      await bucket.put(prefix + name, 'retired');
      await ws.retired(name);
    }
    await ws.sweep(later);
    assert.deepEqual(await keys(), [prefix + 'old']);
    assert.deepEqual(await state(), empty);
    assert.equal(await ws.wake(), null);
    await bucket.delete(prefix + 'old');
    console.log('PASS: a malformed retirement leaves R2 untouched for that name without blocking valid cleanup or idle sleep');

    const bytes = Buffer.alloc(5 * 1024 * 1024 + 1, 97);
    await ws.seedWriter();
    const writer = { authorization: 'Bearer moot_not-a-real-writer' };
    for (const restore of [true, false]) {
      for (const [headers, status, code] of [[{}, 410, 'gone'], [admin, 404, 'not_found'], [writer, 401, 'unauthorized']]) {
        const keyed = status === 410;
        const url = keyed ? (await call('harbour/file.upload', { name: 'parts' })).upload_url : files + '?name=parts';
        if (keyed) {
          await server.faultAt('before Stage');
          await post(mf, url, 'retryable', {}, 503);
          await server.faultAt(null);
          assert.ok((await server.fileMemory()).until);
        }
        const refused = await held(server, 'hold part', () => post(mf, url, bytes, headers, status), async () => {
          assert.equal((await server.remove('harbour'))[0], 200);
          if (restore) await call('workspace.restore', { address: 'harbour' });
        });
        assert.equal(refused.error.code, code);
        if (status === 401) assert.equal(refused.error.open_url, site + '/harbour/settings/tokens');
        if (!restore) await call('workspace.restore', { address: 'harbour' });
        if (keyed) {
          assert.equal((await server.fileMemory()).until, 0);
          await post(mf, url, 'old', {}, 410);
        }
        assert.deepEqual(await state(), empty);
        assert.deepEqual(await keys(), []);
        assert.equal(await ws.wake(), null);
      }
    }
    // A concurrent session revocation still takes precedence over a direct 404.
    await server.temporarySession();
    const expired = await held(server, 'hold part', () => post(mf, files + '?name=old', bytes, session('temporary'), 401), async () => {
      await server.renewTemporary();
      assert.equal((await server.remove('harbour'))[0], 200);
    });
    assert.equal(expired.error.open_url, site + '/harbour/settings/tokens');
    await server.closeTemporary();
    await call('workspace.restore', { address: 'harbour' });
    // Inline repair reaches Stage after a confirmed miss, not during the initial admission.
    await upload('repair');
    await bucket.delete(await keys());
    for (const [headers, status] of [[admin, 404], [writer, 401]]) {
      await held(server, 'hold get', () => call('harbour/file.upload', input('repair'), headers, status), async () => {
        assert.equal((await server.remove('harbour'))[0], 200);
        await call('workspace.restore', { address: 'harbour' });
      });
      assert.deepEqual(await state(), { ...empty, files: 1, loose: 1, live: 1 });
      assert.deepEqual(await keys(), []);
    }
    await ws.sweep(Date.now() + day);
    assert.deepEqual(await state(), empty);
    console.log('PASS: close or restore during multipart input or inline repair ends keys and preserves session and bearer refusals');
    const body = await call('harbour/file.upload', { name: 'parts' });
    await held(server, 'hold part', () => post(mf, body.upload_url, bytes, {}, 503), async () => {
      await ws.sweep(body.expires_at + day); // still taking parts: no publication deadline yet
      assert.deepEqual(await state(), empty);
      assert.equal(await ws.wake(), null);
      await server.faultAt('lost complete');
    });
    await server.faultAt(null);
    assert.equal((await keys()).length, 1);
    assert.deepEqual(await state(), { ...empty, staged: 1 });
    await ws.sweep(Date.now() + 2 * hour);
    assert.deepEqual(await keys(), []);
    await ws.sweep(Date.now() + 2 * day);
    assert.deepEqual(await state(), empty);
    console.log('PASS: no publication deadline while taking parts, lost multipart completion retired by the workspace');

    const grant = await call('harbour/file.upload', { name: 'delayed' });
    await held(server, 'hold put', () => post(mf, grant.upload_url, 'delayed', {}, 503), async () => {
      assert.deepEqual(await state(), { ...empty, staged: 1 });
      const at = await ws.wake();
      await ws.sweep(grant.expires_at + 1);
      assert.equal((await keys()).length, 1);
      assert.equal(await ws.wake(), at);
      await ws.sweep(at);
      assert.deepEqual(await keys(), []);
    });
    assert.deepEqual(await state(), { ...empty, pending: 1 });
    await post(mf, grant.upload_url, 'delayed'); // confirmed fence refusal, not an ambiguous commit
    await held(server, 'hold put', () => upload('slow inline', 503), async () => {
      await ws.sweep(Date.now() + 2 * hour);
    });
    assert.deepEqual(await state(), { files: 1, loose: 1, live: 1, staged: 0, pending: 2 });
    assert.equal((await server.remove('harbour'))[0], 200);
    assert.equal(await ws.wake(), null);
    await ws.sweep(now + 2 * day);
    assert.equal((await keys()).length, 1);
    await call('workspace.restore', { address: 'harbour' });
    assert.ok(await ws.wake());
    await ws.sweep(now + 2 * day);
    assert.deepEqual(await keys(), []);
    assert.deepEqual(await state(), empty);
    console.log('PASS: generation fences stop delayed inline and raw publication after a clock jump, close pauses expiry, restore rearms');

    await upload('old generation');
    await held(ws, 'hold delete', () => ws.sweep(Date.now() + day), async () => {
      assert.equal((await server.remove('harbour'))[0], 200);
      await call('workspace.restore', { address: 'harbour' });
      await upload('old generation');
    });
    assert.deepEqual(await state(), { files: 1, live: 1, loose: 1, pending: 1, staged: 0 });
    assert.equal((await keys()).length, 1);
    await ws.sweep(Date.now() + 2 * day);
    assert.deepEqual(await state(), empty);

    const start = Date.now();
    await ws.fillBatch(start);
    await upload('quota', 413);
    await ws.faultAt('delete');
    await ws.sweep(start + day);
    assert.deepEqual(await state(), { ...empty, files: 1, loose: 1, live: 1, pending: 50 });
    const backlog = await ws.wake();
    assert.equal(backlog, start + day + 100);
    await ws.at(backlog + 1);
    const replacement = await upload('quota');
    assert.ok(await ws.wake() <= backlog);
    await ws.at(null);
    await ws.faultAt('lost delete');
    await ws.sweep(start + day + 1000);
    assert.deepEqual(await state(), { ...empty, pending: 52 });
    assert.equal(await ws.wake(), start + day + 60_000);
    await ws.faultAt(null);
    await ws.sweep(start + day + 61_000);
    assert.deepEqual(await state(), { ...empty, pending: 2 });
    await ws.sweep(start + day + 62_000);
    assert.deepEqual(await state(), empty);
    assert.equal(await ws.wake(), null);
    await call('harbour/file.show', { file_id: replacement.id }, admin, 404);
    await upload('actual alarm');
    await ws.dueNow();
    const stop = Date.now() + 5000;
    while ((await state()).live && Date.now() < stop) await wait(10);
    while ((await ws.wake()) !== null && Date.now() < stop) await wait(10);
    assert.deepEqual(await state(), empty);
    assert.deepEqual(await keys(), []);
    assert.equal(await ws.wake(), null);
    console.log('PASS: bounded loose expiry frees quota, a lost delete retries without postponing a backlog, real alarm goes idle');
  });
}

export async function workspacePurge(run) {
  await run(async (_, mf) => {
    const { call, create, team, server } = await fixture(mf);
    const bucket = await mf.getR2Bucket('FILES');
    const close = async address => {
      const { id } = await create(address);
      assert.equal((await server.remove(address))[0], 200);
      return { ws: team(id), prefix: `workspaces/${id}/${(await server.info(address)).incarnation}/` };
    };
    await server.seed();
    await create('open');
    const first = await close('first');
    await bucket.put(first.prefix + 'old', 'private');
    await server.faultAt('hold list');
    await server.age('first', 15, false);
    await server.armNow();
    await until(() => server.isHeld(), 'real alarm did not start a listing');
    const earlier = Date.now() + 30_000;
    try {
      // Direct RPCs to both owners and an unrelated operation must still run.
      assert.equal(await first.ws.sealed(), true);
      assert.equal(await first.ws.lateOpen(), false);
      assert.equal((await server.info('first')).files_gone, 0);
      assert.ok(await server.alarmTime() > earlier);
      await call('open/channel.show', general);
      await call('workspace.restore', { address: 'first' }, admin, 503);
      await create('first', 409);
      await server.faultAt('after Initialize');
      await create('pending', 503);
      await server.faultAt(null);
      await server.armNow();
      await until(async () => (await server.info('pending')).ready, 'a stalled list blocked the next alarm');
      assert.equal(await server.isHeld(), 1);
      assert.ok(await bucket.head(first.prefix + 'old'));
      await server.armAt(earlier);
    } finally { await server.release(); }
    await until(async () => !await server.info('first'), 'purge did not finish');
    assert.equal(await first.ws.state(), null);
    assert.equal(await bucket.head(first.prefix + 'old'), null);
    assert.equal(await server.alarmTime(), earlier);
    console.log('PASS: real purge alarm releases both gates, another alarm repairs a workspace and an earlier wake survives');

    const second = await close('second');
    const third = await close('third');
    await bucket.put(second.prefix + 'held', 'private');
    await bucket.put(third.prefix + 'old', 'private');
    const stale = await held(server, 'hold delete', async () => {
      await server.age('second', 15, false);
      await server.age('third', 15, false);
      return server.runRepair();
    }, async () => {
      assert.equal(await second.ws.sealed(), true);
      await call('open/channel.show', general);
      await until(async () => !await server.info('third'), 'a held delete blocked another prefix');
      await server.changeGeneration('second', 1);
    });
    assert.equal(stale, false);
    assert.equal((await server.info('second')).files_gone, 0);
    assert.equal(await second.ws.sealed(), true);
    await server.changeGeneration('second', -1);
    assert.equal(await server.runRepair(), true);
    assert.equal(await second.ws.state(), null);
    console.log('PASS: independent sealed prefixes drain concurrently and a stale completion cannot authorize Forget');

    const pages = await close('pages');
    const foreign = pages.prefix.replace(/\/$/, '-other/old');
    await bucket.put(foreign, 'other');
    for (let i = 0; i < 500; i += 20) {
      await Promise.all(Array.from({ length: 20 }, (_, j) => bucket.put(pages.prefix + (i + j), 'private')));
    }
    await bucket.put(pages.prefix + 'last', 'private');
    const left = async () => (await bucket.list({ prefix: pages.prefix })).objects.length;
    for (const fault of ['before VerifyPurge', 'after VerifyPurge', 'before list', 'after list', 'before delete']) {
      await server.faultAt(fault);
      if (fault === 'before VerifyPurge') await server.age('pages', 15, false);
      assert.equal(await server.runRepair(), false, fault);
      assert.equal(await left(), 501);
      assert.equal((await server.info('pages')).files_gone, 0);
      assert.equal(await server.armed(), true);
    }
    await server.faultAt(null);
    // Force a scheduled retry between fault switches. It must not consume the first page.
    await server.armAt(Date.now());
    await until(async () => !await server.armed(), 'manual repair fixture did not isolate the scheduled retry');
    assert.equal(await left(), 501);
    assert.equal(await server.runRepair(), false);
    assert.equal(await left(), 1);
    assert.equal(await pages.ws.sealed(), true);
    assert.equal((await server.info('pages')).files_gone, 0);
    await server.faultAt('after delete');
    assert.equal(await server.runRepair(), false);
    assert.equal(await left(), 0);
    assert.equal((await server.info('pages')).files_gone, 0);
    assert.ok(await bucket.head(foreign));
    await server.faultAt('before Forget');
    assert.equal(await server.runRepair(), false);
    assert.equal((await server.info('pages')).files_gone, 1);
    assert.equal(await pages.ws.sealed(), true);
    await server.faultAt('after Forget');
    assert.equal(await server.runRepair(), false);
    assert.equal(await pages.ws.state(), null);
    assert.equal((await server.info('pages')).files_gone, 1);
    await call('workspace.restore', { address: 'pages' }, admin, 503);
    console.log('PASS: bounded 500-object purge pages, exact scope and retries before and after seal, list, delete and Forget');
  });
  await run(async (_, mf) => {
    const { create, server, team } = await fixture(mf);
    assert.equal((await server.info('pages')).files_gone, 1);
    await server.faultAt('before list'); // no new authorization or listing after a lost Forget
    assert.equal(await server.runRepair(), true);
    assert.equal(await server.info('pages'), undefined);
    await server.faultAt(null);
    const { id } = await create('pages');
    const prefix = `workspaces/${id}/${(await server.info('pages')).incarnation}/`;
    const bucket = await mf.getR2Bucket('FILES');
    await bucket.put(prefix + 'old', 'old');
    assert.equal((await server.remove('pages'))[0], 200);
    await server.faultAt('before Probe');
    await create('unavailable', 503);
    await server.age('pages', 15, false);
    assert.equal(await server.runRepair(), false);
    assert.equal((await server.info('unavailable')).ready, 0);
    assert.equal(await server.info('pages'), undefined);
    assert.equal(await team(id).state(), null);
    assert.equal(await bucket.head(prefix + 'old'), null);
    await server.faultAt(null);
    assert.equal(await server.runRepair(), true);
    console.log('PASS: restart resumes a lost Forget without re-listing and an unrelated repair failure cannot strand a sealed prefix');
  });
}

export async function fileDelete(run) {
  const writer = { authorization: 'Bearer moot_not-a-real-writer' };
  // Keep the real automatic sweep later than manual failure/restart assertions.
  const now = Date.now() + 3_600_000;
  const open = async mf => {
    const { call, create, team, server } = await fixture(mf);
    const ws = team(1);
    const freeze = async at => { await server.at(at); await ws.freezeAdmission(at); };
    await freeze(now);
    const upload = async (text, who = admin, name = 'note.txt') => (await call('harbour/file.upload', {
      name, content: Buffer.from(text).toString('base64'),
    }, who)).file;
    const remove = (file_id, who = admin, status = 200, flags = {}) =>
      call('harbour/file.delete', { file_id, sure: true, ...flags }, who, status);
    const history = async () => JSON.parse(await ws.deletionHistory('file'));
    const state = async () => JSON.parse(await ws.cleanup());
    return { call, create, team, ws, server, freeze, upload, remove, history, state };
  };
  let oldName, guard, last, cold;
  await run(async (_, mf) => {
    const { call, create, team, ws, server, upload, remove, history, state } = await open(mf);
    await server.seed();
    await create('harbour');
    await create('bikes');
    cold = (await call('bikes/file.upload', { name: 'cold', content: 'eA==' })).file;
    const bikes = team(2);
    await bikes.seedWriter();
    await bikes.forgetWake(); // like an upgrade with an unsent file but no alarm
    await ws.seed();
    await ws.seedWriter();
    await call('invite.join', link, member);
    const bucket = await mf.getR2Bucket('FILES');
    const loose = await upload('hi', member, 'a”\n\u202e".txt');
    const gone = await remove(999, admin, 404);
    assert.equal(gone.error.message, 'That file is gone.');
    assert.equal(gone.error.about, null);
    assert.deepEqual(await remove(loose.id, admin, 404), gone); // even an owner cannot see a loose upload
    for (const [who, status] of [[{}, 401], [serverToken, 401], [workspaceToken, 403], [session('cal'), 404],
      [{ cookie: member.cookie }, 403]]) assert.equal((await remove(loose.id, who, status)).error.about, null);
    for (const id of [-1, 0, Number.MAX_SAFE_INTEGER, 2 ** 53, -(2 ** 53)]) {
      assert.deepEqual(await remove(id, member, 404), gone);
    }
    for (const id of ['9007199254740993', '9223372036854775807', '-9223372036854775808']) {
      assert.deepEqual(await post(mf, site + '/harbour/api/v1/file.delete', `{"file_id":${id},"sure":true}`,
        { ...member, 'content-type': 'application/json' }, 404), gone);
    }
    for (const [input, field] of [[{}, 'file_id'], [{ file_id: '1' }, 'file_id'], [{ file_id: 1, sure: 1 }, 'sure'],
      [{ file_id: 1, checked: {} }, 'checked'], [{ file_id: 1, only_unsent: 1 }, 'only_unsent']]) {
      const { error } = await call('harbour/file.delete', input, member, 400);
      assert.deepEqual([error.field, error.about], [field, null]);
    }
    const overflow = { file_id: loose.id, extra: 'x'.repeat(256 * 1024) };
    await call('harbour/file.delete', overflow, workspaceToken, 403);
    await call('harbour/file.delete', overflow, member, 413);
    const { error } = await call('harbour/file.delete', { file_id: loose.id }, member, 400);
    assert.equal(error.field, 'sure');
    assert.equal(error.message, 'Delete a file for everyone? Nothing happened yet. Send sure when you mean it.');
    assert.deepEqual(error.about, { action: 'Delete a file for everyone', workspace: 'Team harbour',
      input: { file_id: loose.id, only_unsent: false }, lines: ["“a' '.txt”, 2 bytes, from @ben, not sent yet"] });
    const original = await history();
    const copy = await upload('hi');
    assert.deepEqual(await remove(loose.id, member, 200, { only_unsent: true }), {});
    assert.deepEqual(await history(), original);
    assert.deepEqual(await remove(loose.id, member, 404), gone);
    assert.equal((await state()).pending, 0);
    [oldName] = (await bucket.list({ prefix: 'workspaces/1/' })).objects.map(o => o.key);
    const first = await upload('alone', member);
    const other = await upload('hi', member);
    last = await upload('hi', member);
    const root = await ws.attachFiles(2, [first.id, other.id], 'Keep the words');
    const reply = await ws.attachFiles(2, [last.id], '', root);
    const own = await ws.attachFiles(1, [copy.id]);
    await ws.archiveGeneral(true);
    await ws.sweep(now);
    assert.equal(await ws.wake(), null);
    assert.equal((await remove(copy.id, member, 403)).error.about, null);
    const restricted = await remove(first.id, writer, 403); // owner token without manage
    assert.equal(restricted.error.open_url, site + '/harbour/settings/tokens');
    assert.equal(restricted.error.about, null);
    for (const sure of [false, true]) {
      const conflict = await remove(first.id, member, 409, { only_unsent: true, sure });
      assert.equal(conflict.error.about, null);
    }
    const preview = await remove(first.id, admin, 400, { sure: false });
    assert.deepEqual(preview.error.about.lines, ['“note.txt”, 5 bytes, from @ben in #general']);
    console.log('PASS: shared file.delete preview, exact ids, invisible loose uploads, rights, only_unsent and safe quoted lines');

    const before = await history(), beforeState = await state();
    await ws.faultAt('rollback action');
    await remove(first.id, admin, 500);
    await ws.faultAt(null);
    assert.deepEqual(await history(), before);
    assert.deepEqual(await state(), beforeState);
    assert.equal(await ws.wake(), null);
    await server.faultAt('after Commit');
    await remove(first.id, admin, 503);
    await server.faultAt(null);
    assert.deepEqual(await remove(first.id, admin, 404), gone);
    assert.equal((await state()).pending, 1);
    await ws.sweep(now + 1000);
    assert.deepEqual((await bucket.list({ prefix: 'workspaces/1/' })).objects.map(o => o.key), [oldName]);
    const updated = await history();
    assert.deepEqual(updated.actions, [{ by_id: 1, key: 'session', token_id: null, target_id: first.id, owner_id: 2, channel_id: 1 }]);
    const roots = updated.frames.filter(e => e.data.message.id === root);
    assert.deepEqual(roots.map(e => e.type), ['message.created', 'message.updated']);
    assert.deepEqual(roots[0].data.message, roots[1].data.message);
    assert.deepEqual(roots[1].data.message.files.map(f => f.id), [other.id]);
    assert.equal(roots[1].data.message.edited_at, null);
    await remove(other.id, member);
    await remove(copy.id, writer);
    assert.equal((await state()).pending, 0);
    assert.equal((await history()).actions.length, 1); // only other people's files are noted
    const address = (await call('harbour/file.download', { file_id: last.id })).download_url;
    assert.equal(await (await mf.dispatchFetch(address)).text(), 'hi');
    const token = await ws.manageWriter();
    await ws.interruptPlan('Commit'); // lose the token deletion reply before replanning the alarm
    await remove(last.id, writer, 503);
    guard = await ws.wake();
    assert.equal(guard, now + 60_000);
    assert.equal((await mf.dispatchFetch(address)).status, 404);
    assert.deepEqual(await state(), { files: 0, loose: 0, live: 0, staged: 0, pending: 1 });
    assert.ok(await bucket.head(oldName));
    const { frames, actions } = await history();
    assert.equal(actions.length, 2);
    assert.deepEqual(actions[1], { by_id: 1, key: 'token', token_id: token, target_id: last.id, owner_id: 2, channel_id: 1 });
    assert.ok(frames.every(e => !e.data.message.files.length));
    for (const e of frames) {
      const m = e.data.message;
      if (m.id === root) assert.deepEqual([m.text, m.deleted_at], ['Keep the words', null]);
      if ([own, reply].includes(m.id)) assert.equal(m.deleted_at, now);
    }
    const deleted = frames.at(-1);
    assert.deepEqual([deleted.type, deleted.data.message.id, deleted.data.thread.id, deleted.data.thread.reply_count],
      ['message.deleted', reply, root, 0]);
    await ws.archiveGeneral(false);
    console.log('PASS: archived attachment deletion, rollback after action insert, lost reply, replay rewrites and last-file thread tombstone');
  });
  await run(async (_, mf) => {
    const { call, team, server } = await fixture(mf);
    const bikes = team(2);
    await server.at(now);
    await bikes.freezeAdmission(now);
    await bikes.faultAt('alarm');
    const input = { file_id: cold.id, sure: true };
    for (const address of ['bikes', 'missing']) {
      await call(`${address}/file.delete`, input, workspaceToken, 401); // not issued here
      await call(`${address}/file.delete`, input, member, 404);
    }
    assert.equal(await bikes.alarmAttempts(), 0);
    await call('bikes/file.show', { file_id: cold.id });
    assert.ok(await bikes.alarmAttempts() > 0);
    assert.equal(await bikes.wake(), null);
    await bikes.faultAt(null);
    await call('bikes/file.show', { file_id: cold.id });
    assert.equal(await bikes.wake(), cold.created_at + 86_400_000);
    await bikes.faultAt('alarm');
    await call('bikes/file.delete', input, workspaceToken, 401);
    await call('bikes/file.delete', input, member, 404);
    await call('bikes/file.delete', { file_id: cold.id }, writer, 400);
    assert.equal(await bikes.alarmAttempts(), 0);
    await call('bikes/file.delete', input, writer, 503); // prearm failed: no commit
    await call('bikes/file.show', { file_id: cold.id });
    await bikes.faultAt('replan');
    await call('bikes/file.delete', input, writer);
    assert.equal(await bikes.alarmAttempts(), 2);
    assert.equal(await bikes.wake(), now + 60_000);
    await bikes.faultAt(null);
    await bikes.sweep(now + 60_000);
    await call('bikes/file.delete', input, writer, 404);
    assert.equal(await bikes.wake(), null);
    console.log('PASS: rejected identities never arm file cleanup, cold scheduling retries, a failed prearm stops deletion and a failed replan preserves the reply');
  });
  await run(async (_, mf) => {
    const { call, ws, server, upload, remove, state } = await open(mf);
    const bucket = await mf.getR2Bucket('FILES');
    assert.equal(await ws.wake(), guard);
    assert.equal((await state()).pending, 1);
    await ws.faultAt('lost delete');
    await ws.sweep(guard);
    assert.equal((await state()).pending, 1);
    assert.equal(await ws.wake(), guard + 60_000);
    await held(ws, 'hold delete', () => ws.sweep(guard + 60_000), async () => {
      const replacement = await upload('hi'); // same digest, new object while deletion is held
      assert.equal(await (await mf.dispatchFetch(site + replacement.url, { headers: admin })).text(), 'hi');
      await call('bikes/channel.show', general);
    });
    assert.equal(await bucket.head(oldName), null);
    assert.equal((await state()).pending, 0);
    assert.equal((await bucket.list({ prefix: 'workspaces/1/' })).objects.length, 1);
    await remove(last.id, writer, 404);
    console.log('PASS: interrupted token cleanup prearm survives restart; lost R2 reply retries outside both turns without removing the new name');

    const secret = await upload('private');
    await ws.attachFiles(1, [secret.id], '', null, 2);
    assert.equal((await remove(secret.id, admin, 400, { sure: false })).error.about.lines[0],
      '“note.txt”, 7 bytes, from @ana in #plans');
    await ws.faultAt('downgrade'); // restrict the token between the destructive charge and the write
    assert.equal((await remove(secret.id, writer, 403)).error.open_url, site + '/harbour/settings/tokens');
    await ws.manageWriter();
    await ws.faultAt('lose access');
    await remove(secret.id, admin, 404);
    await ws.faultAt(null);
    assert.deepEqual(await remove(secret.id, admin, 404), await remove(9999, admin, 404));
    await ws.privateMember(true);
    const picture = await upload('avatar');
    await ws.faultAt('avatar');
    await remove(picture.id, admin, 400);
    await ws.faultAt(null);
    const invalid = await remove(picture.id, admin, 400, { sure: false });
    assert.deepEqual([invalid.error.message, invalid.error.about], ['This is somebody’s picture. Change it in their profile.', null]);
    for (const only_unsent of [true, false]) {
      const sent = await upload('sent');
      await ws.faultAt('attach');
      const conflict = await remove(sent.id, admin, 409, { only_unsent });
      await ws.faultAt(null);
      assert.equal(conflict.error.message, only_unsent ? 'This file is on a message now, so it stays.' : 'This changed since you looked. Look again.');
      assert.ok((await call('harbour/file.show', { file_id: sent.id })).message_id);
    }
    const returned = await upload('back', member);
    await ws.faultAt('return');
    await remove(returned.id, member, 409);
    await ws.faultAt(null);
    await server.temporarySession();
    await server.faultAt('renew session');
    await remove(secret.id, session('temporary'), 401);
    await server.faultAt('change route');
    await remove(secret.id, admin, 404);
    await server.changeGeneration('harbour', -1);
    await server.faultAt(null);
    await call('harbour/file.show', { file_id: secret.id });
    await ws.interruptPlan('Commit');
    await remove(secret.id, admin, 503);
    assert.equal(await ws.wake(), now + 60_000);
    assert.equal((await state()).pending, 1);
    await ws.sweep(now + 60_000);
    assert.equal((await state()).pending, 0);
    console.log('PASS: file.delete commit rechecks original session, generation, membership epoch, channel, avatar and newly attached files; session cleanup is prearmed');
  });
  await run(async (_, mf) => {
    const { call, freeze, upload, remove } = await open(mf);
    const other = (await call('bikes/file.upload', { name: 'other', content: 'eA==' })).file;
    const ready = [];
    for (const who of [admin, writer]) {
      await freeze(now + (ready.length + 1) * 600_000);
      const ids = [];
      for (let i = 0; i < 31; i++) ids.push((await upload('copy', who)).id);
      ready.push([who, ids]);
    }
    const start = now + 1_800_000;
    await freeze(start);
    for (const [who, ids] of ready) {
      await remove(ids[0], who, 400, { sure: false });
      await remove(9999, who, 404);
      for (const id of ids.slice(0, 30)) await remove(id, who);
      const limited = await remove(ids[30], who, 429);
      assert.equal(limited.error.retry_after, 10);
      assert.equal((await remove(ids[30], who, 400, { sure: false })).error.field, 'sure');
      // 34 ordinary attempts above. Commit never spends a second one.
      for (let i = 34; i < 300; i++) await remove(9999, who, 404);
      assert.equal((await remove(ids[30], who, 429)).error.retry_after, 1);
    }
    await freeze(start + 9999);
    assert.equal((await call('bikes/file.delete', { file_id: other.id, sure: true }, admin, 429)).error.retry_after, 1);
    await freeze(start + 10_000);
    for (const [who, ids] of ready) await remove(ids[30], who);
    console.log('PASS: 300 ordinary file.delete calls, 30 confirmed changes per credential, session shared across workspaces, exact refill and no double charge');
  });
}

export async function messageDelete(run) {
  const writer = { authorization: 'Bearer moot_not-a-real-writer' };
  const now = Date.now() + 3_600_000; // Manual sweeps run ahead of real alarms.
  const open = async mf => {
    const { call, create, team, server } = await fixture(mf);
    const ws = team(1);
    const freeze = async at => { await server.at(at); await ws.freezeAdmission(at); };
    await freeze(now);
    const upload = async (text, who = member, status = 200) => (await call('harbour/file.upload', {
      name: 'private.txt', content: Buffer.from(text).toString('base64'),
    }, who, status)).file;
    const remove = (message_id, who = admin, status = 200, sure = true) =>
      call('harbour/message.delete', { message_id, sure }, who, status);
    const preview = async (id, who) => (await remove(id, who, 400, false)).error.about.lines;
    const history = async () => JSON.parse(await ws.deletionHistory('message'));
    const state = async () => JSON.parse(await ws.cleanup());
    return { call, create, ws, server, freeze, upload, remove, preview, history, state };
  };
  const december = Date.UTC(2024, 11, 31, 23, 59, 59, 999);
  let root, older, newer, keep, guard;
  await run(async (_, mf) => {
    const { call, create, ws, server, upload, remove, preview, history, state } = await open(mf);
    await server.seed();
    await create('harbour');
    await ws.seed();
    await ws.seedWriter();
    await call('invite.join', link, member);
    const gone = await remove(999, admin, 404);
    assert.deepEqual([gone.error.message, gone.error.about], ['That message is gone.', null]);
    for (const id of ['-1', '0', '9007199254740991', '9007199254740993', '9223372036854775807', '-9223372036854775808']) {
      assert.deepEqual(await post(mf, site + '/harbour/api/v1/message.delete', `{"message_id":${id},"sure":true}`,
        { ...member, 'content-type': 'application/json' }, 404), gone);
    }
    for (const [input, field] of [[{}, 'message_id'], [{ message_id: '1' }, 'message_id'], [{ message_id: 1, sure: 1 }, 'sure'],
      [{ message_id: 1, checked: {} }, 'checked']]) {
      const { error } = await call('harbour/message.delete', input, member, 400);
      assert.deepEqual([error.field, error.about], [field, null]);
    }
    await ws.faultAt('alarm');
    for (const [who, status] of [[{}, 401], [serverToken, 401], [workspaceToken, 403], [session('cal'), 404],
      [{ cookie: member.cookie }, 403]]) assert.equal((await remove(999, who, status)).error.about, null);
    const overflow = { message_id: 1, extra: 'x'.repeat(256 * 1024) };
    await call('harbour/message.delete', overflow, workspaceToken, 403);
    await call('harbour/message.delete', overflow, writer, 413);
    assert.equal(await ws.alarmAttempts(), 0);
    await ws.faultAt(null);

    await ws.freezeAdmission(december);
    await ws.at(now);
    const note = await ws.attachFiles(2, [], 'Line”\n\u202e"two', null, await ws.notesToSelf());
    assert.deepEqual(await remove(note, admin, 404, false), gone);
    const { error } = await call('harbour/message.delete', { message_id: note }, member, 400);
    assert.equal(error.field, 'sure');
    assert.equal(error.message, 'Delete a message for everyone? Nothing happened yet. Send sure when you mean it.');
    assert.deepEqual(error.about, { action: 'Delete a message for everyone', workspace: 'Team harbour',
      input: { message_id: note }, lines: ["@ben in a direct message, 31 December: “Line' 'two”"] });
    await ws.faultAt('new year');
    assert.deepEqual(await remove(note, member), {});
    await ws.faultAt(null);
    assert.equal(JSON.parse(await ws.messageState(note, 'Line')).deleted_at, december + 1);
    await ws.freezeAdmission(now);
    const byBen = await ws.attachFiles(2, [], 'ordinary member');
    assert.equal((await remove(byBen, writer, 403)).error.open_url, site + '/harbour/settings/tokens');
    const secret = await ws.attachFiles(1, [], 'private', null, 2);
    assert.deepEqual(await remove(secret, member, 404), gone);
    await ws.faultAt('lose access');
    await remove(secret, admin, 404);
    await ws.faultAt(null);
    assert.deepEqual(await remove(secret, admin, 404, false), gone);
    await ws.privateMember(true);
    await ws.faultAt('downgrade');
    assert.equal((await remove(secret, writer, 403)).error.open_url, site + '/harbour/settings/tokens');
    await ws.faultAt(null);
    await ws.manageWriter();
    const edited = await ws.attachFiles(2, [], 'x'.repeat(100));
    const quoted = await preview(edited, member);
    await ws.faultAt('edit');
    assert.equal((await remove(edited, member, 409)).error.message, 'This changed since you looked. Look again.');
    await ws.faultAt(null);
    assert.deepEqual(await preview(edited, member), quoted); // the edit fell beyond the abbreviated quote
    await ws.faultAt('return');
    await remove(edited, member, 409);
    await ws.faultAt(null);
    await server.temporarySession();
    await server.faultAt('renew session');
    await remove(edited, session('temporary'), 401);
    await server.faultAt('change route');
    await remove(edited, admin, 404);
    await server.changeGeneration('harbour', -1);
    await server.faultAt(null);
    assert.deepEqual(await preview(edited, member), quoted);
    console.log('PASS: message.delete exact ids, hidden DM and private messages, year boundary, edits beyond the quote and commit-time identity and access');

    const files = [];
    for (const text of ['shared', 'gone', 'gone', 'shared']) files.push(await upload(text));
    keep = await upload('shared', admin);
    const text = 'Irreplaceable @ana';
    await ws.freezeAdmission(december);
    root = await ws.attachFiles(2, files.map(file => file.id), text);
    await ws.reactTo(root);
    await ws.freezeAdmission(december + 1);
    older = await ws.attachFiles(1, [keep.id], '', root);
    await ws.freezeAdmission(december + 2);
    newer = await ws.attachFiles(2, [], 'last reply', root);
    await ws.freezeAdmission(now);
    await ws.archiveGeneral(true);
    await call('harbour/file.delete', { file_id: files[3].id, sure: true }, member);
    const day = new Date(now).getUTCFullYear() === 2024 ? '31 December' : '31 December 2024';
    assert.deepEqual(await preview(root), [`@ben in #general, ${day}: “${text}”`, 'and 3 files']);
    assert.match((await preview(older))[0], /: 1 file$/);
    assert.equal((await remove(older, member, 403)).error.message, 'Only an admin can do this, or the person who wrote it.');
    assert.equal(await ws.wake(), null);
    const details = async () => JSON.parse(await ws.messageState(root, 'Irreplaceable'));
    const before = await details(), original = await history(), stored = await state();
    assert.deepEqual(before, { text, deleted_at: null, reply_count: 2, last_reply_at: december + 2, mentions: 1, reactions: 1, matches: 1 });
    assert.deepEqual(stored, { files: 4, loose: 0, live: 2, staged: 0, pending: 0 });
    assert.equal(original.actions.length, 0);
    await ws.faultAt('rollback action');
    await remove(root, admin, 500);
    await ws.faultAt(null);
    assert.deepEqual(await details(), before);
    assert.deepEqual(await state(), stored);
    assert.deepEqual(await history(), original);
    assert.equal(await ws.wake(), null);
    await ws.faultAt('alarm');
    await remove(root, admin, 503);
    await ws.faultAt(null);
    assert.deepEqual(await details(), before);
    await ws.fillAllowance(); // an unrelated unsent file still counts after the sent ones are deleted
    await upload('not yet', member, 413);
    await ws.interruptPlan('Commit');
    await remove(root, admin, 503);
    guard = await ws.wake();
    assert.equal(guard, now + 60_000);
    assert.deepEqual(await remove(root, admin, 404), gone); // even with replies
    await upload('still full', member, 413);
    await ws.removeAllowanceFixture();
    assert.deepEqual(await details(), { ...before, text: '', deleted_at: now, mentions: 0, reactions: 0, matches: 0 });
    assert.deepEqual(await state(), { files: 1, loose: 0, live: 1, staged: 0, pending: 1 });
    const { frames, actions } = await history();
    assert.deepEqual(actions, [{ by_id: 1, key: 'session', token_id: null, target_id: root, owner_id: 2, channel_id: 1 }]);
    const roots = frames.filter(e => e.data.message.id === root);
    assert.deepEqual(roots.map(e => e.type), ['message.created', 'message.updated', 'message.deleted']);
    const left = roots.at(-1).data.message;
    for (const event of roots) assert.deepEqual(event.data.message, left);
    assert.deepEqual([left.text, left.deleted_at, left.reply_count, left.files, left.reactions, left.named_user_ids, left.for_user_ids],
      ['', now, 2, [], [], [], []]);
    assert.equal((await mf.dispatchFetch(site + files[0].url, { headers: admin })).status, 404);
    console.log('PASS: archived message deletion rolls back files, mentions, reactions, search, events and audit together; lost reply leaves one retirement and preserves loose quota');
  });
  await run(async (_, mf) => {
    const { ws, server, call, remove, upload, history, state } = await open(mf);
    const bucket = await mf.getR2Bucket('FILES');
    assert.equal(await ws.wake(), guard);
    assert.equal((await bucket.list()).objects.length, 2);
    await ws.faultAt('lost delete');
    await ws.sweep(guard);
    assert.equal((await state()).pending, 1);
    const read = async file => (await mf.dispatchFetch(site + file.url, { headers: member })).text();
    assert.equal(await read(keep), 'shared');
    let fresh;
    await held(ws, 'hold delete', () => ws.sweep(guard + 60_000), async () => {
      fresh = await upload('gone');
      await call('harbour/channel.show', general);
    });
    assert.equal(await read(fresh), 'gone');
    assert.equal((await state()).pending, 0);
    assert.equal((await bucket.list()).objects.length, 2);
    const token = await ws.manageWriter();
    await server.faultAt('after Commit');
    await remove(newer, writer, 503);
    await server.faultAt(null);
    await remove(newer, writer, 404);
    const after = await history();
    assert.deepEqual(after.actions[1], { by_id: 1, key: 'token', token_id: token, target_id: newer, owner_id: 2, channel_id: 1 });
    assert.deepEqual(after.frames.at(-1).data.thread, { id: root, reply_count: 1, last_reply_at: december + 1, reply_user_ids: [1] });
    assert.deepEqual(await remove(older, writer), {});
    const end = await history();
    assert.equal(end.actions.length, 2);
    assert.deepEqual(end.frames.at(-1).data.thread, { id: root, reply_count: 0, last_reply_at: null, reply_user_ids: [] });
    assert.equal((await state()).pending, 1);
    await ws.sweep(now + 1000);
    assert.equal((await state()).pending, 0);
    assert.equal((await bucket.list()).objects.length, 1);
    console.log('PASS: restart and lost R2 reply preserve shared files, same-digest reupload, token audit and thread counts until the last reply');
  });
  await run(async (_, mf) => {
    const { call, ws, freeze, upload, remove } = await open(mf);
    await call('harbour/channel.show', general);
    await ws.archiveGeneral(false);
    for (const [index, who] of [admin, writer].entries()) {
      const start = now + (index + 1) * 600_000;
      const file = await upload('one', who);
      await freeze(start);
      const target = await ws.attachFiles(1, [], 'still here');
      await remove(target, who, 400, false);
      await remove(9999, who, 404);
      for (let n = 0; n < 30; n++) await remove(await ws.attachFiles(1, [], 'another'), who);
      assert.equal((await remove(target, who, 429)).error.retry_after, 10);
      assert.equal((await call('harbour/file.delete', { file_id: file.id, sure: true }, who, 429)).error.retry_after, 10);
      // 34 ordinary attempts above. Neither a preview nor a missing target took a destructive slot.
      for (let n = 34; n < 300; n++) await remove(9999, who, 404);
      assert.equal((await remove(target, who, 429)).error.retry_after, 1);
      await freeze(start + 9999);
      assert.equal((await remove(target, who, 429)).error.retry_after, 1);
      await freeze(start + 10_000);
      await remove(target, who);
    }
    console.log('PASS: message.delete counts once per session or token and shares the destructive allowance with file.delete');
  });
}

export async function profileRetry(run) {
  const now = Date.now() + 3_600_000;
  const writer = { authorization: 'Bearer moot_not-a-real-writer' };
  const robot = { authorization: 'Bearer moot_not-a-real-bot-cal' };
  const input = { user: '@cal', handle: 'builds' };
  const open = async mf => {
    const { call, create, team, server } = await fixture(mf);
    const ws = team(1);
    await server.at(now);
    await ws.freezeAdmission(now);
    const update = (fields, who = admin, status = 200) => call('harbour/user.update', fields, who, status);
    return { call, create, server, ws, update };
  };
  let bot, next, history, cleanup;
  await run(async (_, mf) => {
    const { call, create, server, ws, update } = await open(mf);
    await server.seed();
    await create('harbour');
    await ws.seed();
    await ws.seedWriter();
    bot = await ws.seedBot('cal');
    await server.faultAt('after Directory');
    await update(input, admin, 503);
    await server.faultAt(null);
    const after = await update({ user: bot });
    assert.equal(after.user.handle, 'builds');
    const first = await ws.profileHistory(bot);
    assert.deepEqual(await update(input), after);
    const missing = await update({ user: 'nobody' }, admin, 404);
    for (const who of [writer, robot]) assert.deepEqual(await update(input, who, 404), missing);
    for (const change of [{ user: 'cal' }, { ...input, status: '' }, { ...input, notify: 'mentions' },
      { ...input, remove_avatar: true }, { ...input, handle: 'other' }, { ...input, user: '@@cal' }]) {
      assert.deepEqual(await update(change, admin, 404), missing);
    }
    for (const field of ['replay', 'proof', 'notify']) {
      assert.equal((await update({ ...input, [field]: 'no' }, admin, 400)).error.field, field);
    }
    await ws.manageWriter();
    assert.deepEqual(await update({ user: ' CAL ', handle: '@Builds' }, writer), after);
    await ws.faultAt('lose admin');
    assert.deepEqual(await update(input, admin, 404), missing);
    await ws.owner(true);
    await ws.faultAt('downgrade');
    await update(input, writer, 403);
    await ws.faultAt(null);
    await ws.manageWriter();
    assert.equal(await ws.profileHistory(bot), first);
    console.log('PASS: lost bot rename reply, normalized retry by the same caller, no alias for other requests, private fields, role and token rechecks');

    const upload = async bytes => (await call('harbour/file.upload', {
      name: 'portrait.gif', content: Buffer.from('GIF89a' + bytes).toString('base64'),
    })).file.id;
    await update({ user: bot, avatar_id: await upload('before') });
    assert.deepEqual(await update(input, admin, 404), missing);
    next = { user: ' @BUILDS ', handle: 'forge', name: ' Build  bot ', status: 'On\nduty',
      notify: 'none', avatar_id: await upload('after') };
    const before = await ws.cleanup();
    await ws.faultAt('rollback profile');
    await update(next, writer, 500);
    await ws.faultAt(null);
    assert.equal((await update({ user: bot })).user.handle, 'builds');
    assert.equal(await ws.cleanup(), before);
    assert.equal(await ws.receipts(), 0);
    await server.faultAt('after Directory');
    await update(next, writer, 503);
    await server.faultAt(null);
    assert.equal(await ws.receipts(), 1);
    history = await ws.profileHistory(bot);
    cleanup = await ws.cleanup();
    assert.equal(JSON.parse(cleanup).pending, 1);
  });
  await run(async (_, mf) => {
    const { ws, update } = await open(mf);
    const after = await update({ user: bot });
    assert.deepEqual([after.user.handle, after.user.status, after.notify], ['forge', 'On duty', 'none']);
    await ws.faultAt('alarm');
    assert.deepEqual(await update({ ...next, name: 'Build bot', status: 'On duty', user: 'builds' }), after);
    assert.equal(await ws.alarmAttempts(), 0);
    await ws.faultAt(null);
    for (const field of ['name', 'status', 'notify', 'avatar_id']) {
      const changed = { ...next };
      delete changed[field];
      await update(changed, writer, 404);
    }
    await update({ ...next, remove_avatar: true }, writer, 400);
    assert.deepEqual(await update(next, writer), after);
    assert.equal(await ws.profileHistory(bot), history);
    assert.equal(await ws.cleanup(), cleanup);
    assert.equal(await ws.receipts(), 1);
    console.log('PASS: rename receipt commits with profile and avatar, survives restart, rejects partial retries and never repeats audit, events or retirement');

    // Stand in for a different write in the gap between Workspace turns.
    await ws.faultAt('change notify');
    await update(next, writer, 404);
    await ws.faultAt(null);
    assert.equal((await update({ user: bot })).notify, 'all');
    const own = { user: 'forge', handle: 'builder', remove_avatar: true };
    const changed = await update(own, robot);
    assert.deepEqual(await update(own, robot), changed);
    await update(own, admin, 404);
    await update(next, writer, 404);
    assert.equal(await ws.receipts(), 1);
    const other = await ws.seedBot('other');
    await ws.faultAt('reuse old handle');
    await update(own, robot, 403);
    await ws.faultAt(null);
    assert.equal((await update({ user: 'forge' })).user.id, other);
    assert.equal((await update({ user: other })).user.status, '');
    assert.deepEqual(await update({ user: bot }), changed);
    console.log('PASS: stored result including private notification and current owner are checked again across the directory handoff');
  });
}

export async function profileUpdate(run) {
  const now = Date.now() + 3_600_000; // Manual failure and recovery checks run ahead of real alarms.
  const writer = { authorization: 'Bearer moot_not-a-real-writer' };
  const robot = { authorization: 'Bearer moot_not-a-real-bot-cal' };
  const png = Buffer.from('\x89PNG\r\n\x1a\nprofile', 'latin1');
  const open = async mf => {
    const { call, create, team, server } = await fixture(mf);
    const ws = team(1);
    const freeze = async at => { await server.at(at); await ws.freezeAdmission(at); };
    await freeze(now);
    const update = (fields = {}, who = admin, status = 200) => call('harbour/user.update', fields, who, status);
    const name = async (who = admin) => (await call('account.show', {}, who)).account.name;
    const history = async (user = 1) => JSON.parse(await ws.profileHistory(user));
    const state = async () => JSON.parse(await ws.cleanup());
    const upload = async (who, bytes = png, status = 200) => (await call('harbour/file.upload', {
      name: 'portrait.png', content: bytes.toString('base64'),
    }, who, status)).file;
    return { call, create, ws, server, freeze, update, name, history, state, upload };
  };
  let bot, other, guard;
  await run(async (_, mf) => {
    const { call, create, ws, server, update, name, history } = await open(mf);
    await server.seed();
    await create('harbour');
    await create('bikes');
    await ws.seed();
    await ws.seedWriter();
    await call('invite.join', link, member);
    bot = await ws.seedBot('cal'); // a bot may keep a handle later taken by an account elsewhere
    other = await ws.seedBot('other');
    await server.keepHandle('retained', now + 1);
    await server.keepHandle('released', now);
    await ws.faultAt('alarm');
    for (const [who, status] of [[{}, 401], [serverToken, 401], [workspaceToken, 403], [session('cal'), 404],
      [{ cookie: admin.cookie }, 403]]) await update({ avatar_id: 1 }, who, status);
    assert.equal(await ws.alarmAttempts(), 0);
    await ws.faultAt(null);
    const overflow = { status: 'x'.repeat(256 * 1024) };
    await update(overflow, workspaceToken, 403);
    await update(overflow, member, 413);
    for (const [fields, field] of [[{ name: ' \u202e' }, 'name'], [{ name: 'é'.repeat(81) }, 'name'],
      [{ handle: 'bad handle' }, 'handle'], [{ handle: 'ben' }, 'handle'], [{ status: 'é'.repeat(81) }, 'status'],
      [{ notify: 'some' }, 'notify'], [{ role: 'owner' }, 'role'], [{ avatar_id: '1' }, 'avatar_id'],
      [{ remove_avatar: true, avatar_id: 1 }, 'remove_avatar'], [{ of_an_account: false }, 'of_an_account'],
      [{ pending: {} }, 'pending']]) assert.equal((await update(fields, member, 400)).error.field, field);
    assert.equal((await update({ user: 'nobody' }, member, 404)).error.message, 'That person doesn’t exist.');
    for (const id of ['9007199254740993', '-9223372036854775808', '9223372036854775807']) {
      for (const field of ['user', 'avatar_id']) {
        const { error } = await post(mf, site + '/harbour/api/v1/user.update', `{"${field}":${id}}`,
          { ...member, 'content-type': 'application/json' }, 404);
        assert.equal(error.message, field === 'user' ? 'That person doesn’t exist.' : 'That file is gone.');
      }
    }
    await update({ user: ' 9007199254740993 ' }, member, 404);
    for (const who of [admin, writer, robot]) {
      assert.equal((await update({ user: '@ben', avatar_id: 1 }, who, 403)).error.message, 'Only they can change this.');
    }
    for (const who of [member, robot]) {
      assert.equal((await update({ user: other, notify: 'all' }, who, 403)).error.message, 'Only an admin can do this.');
    }
    assert.equal((await update({ user: bot, name: 'No' }, writer, 403)).error.open_url, site + '/harbour/settings/tokens');
    assert.deepEqual(await history(), { frames: [], actions: [] });
    const me = await update({ name: '  Ben   Jones ', status: 'At\nwork', notify: 'all', user: '2' }, member);
    assert.deepEqual(me, { user: { id: 2, kind: 'human', handle: 'ben', name: 'Ben Jones', role: 'member',
      status: 'At work', avatar_url: null, created_at: me.user.created_at, deactivated_at: null }, notify: 'all' });
    assert.equal(await name(member), 'Ben Jones');
    assert.equal(await name(), 'ana');
    const mine = await history(2);
    assert.deepEqual(mine.frames.map(e => e.type), ['user.updated', 'notify.updated']);
    assert.deepEqual(mine.frames.map(e => e.data), [{ user: me.user }, { notify: 'all', membership: null }]);
    assert.deepEqual(await history(), { frames: [mine.frames[0]], actions: [] });
    assert.deepEqual(await update({ user: '@Ben', status: 'At   work', notify: 'all', name: 'Ben Jones' }, member), me);
    assert.deepEqual(await history(2), mine);
    assert.equal((await update({ notify: 'none' }, member)).notify, 'none');
    assert.deepEqual((await history()).frames, [mine.frames[0]]);
    assert.equal((await update({ status: '' }, member)).user.status, '');
    const self = await update({ name: ' Ana  Maria ', status: 'Ready' }, writer);
    assert.equal(await name(), self.user.name);
    assert.equal((await call('bikes/user.update', {})).user.name, 'ana');
    await create('next');
    assert.equal((await call('next/user.update', {})).user.name, 'Ana Maria');
    console.log('PASS: user.update validation, exact ids, self, bot and token rights, scoped notifications and a normalized name for future workspaces');

    const kept = await update({ user: 'cal', handle: '@CAL', name: 'Build service', notify: 'none' });
    assert.equal(kept.user.id, bot);
    assert.deepEqual((await history()).actions, [{ by_id: 1, key: 'session', token_id: null, target_id: bot, owner_id: bot }]);
    assert.equal((await history(bot)).frames.at(-1).type, 'notify.updated');
    assert.equal((await history()).frames.at(-1).type, 'user.updated');
    assert.equal(await name(), 'Ana Maria');
    const own = await update({ handle: ' @RELEASED ', status: 'busy' }, robot);
    assert.equal(own.user.handle, 'released');
    const before = await history(bot);
    for (const handle of ['@CAL', 'retained', 'other', 'ben']) {
      const { error } = await update({ user: bot, handle, name: 'No', notify: 'all' }, admin, 409);
      assert.deepEqual([error.message, error.field], ['That handle is taken.', 'handle']);
    }
    await server.faultAt('handle check');
    await update({ handle: 'builds' }, robot, 500);
    await server.faultAt(null);
    assert.deepEqual(await update({}, robot), own);
    assert.deepEqual(await history(bot), before);
    await ws.faultAt('swap handle');
    await update({ user: '@released', status: 'No' }, admin, 409);
    await ws.faultAt(null);
    assert.equal((await update({ user: 'released' })).user.id, other);
    assert.equal((await update({ user: other })).user.status, '');
    assert.equal((await update({}, robot)).user.status, 'busy');
    await ws.faultAt('bot returns');
    await update({ user: bot, status: 'No' }, admin, 409);
    await ws.faultAt('lose admin');
    await update({ user: bot, status: 'No' }, admin, 403);
    await ws.owner(true);
    await update({ status: 'No' }, robot, 401); // the bot's token maker loses the right during the handoff
    await ws.owner(true);
    await ws.faultAt('return');
    await update({ status: 'No' }, member, 503);
    await ws.faultAt('change uid');
    await update({ name: 'No' }, writer, 409);
    await ws.account(11);
    assert.equal(await name(session('cal')), 'cal');
    await ws.faultAt('downgrade');
    await update({ status: 'No' }, writer, 403);
    await ws.faultAt(null);
    const token = await ws.manageWriter();
    await server.temporarySession();
    await server.faultAt('renew session');
    await update({ name: 'No' }, session('temporary'), 401);
    await server.faultAt('change route');
    await update({ name: 'No' }, admin, 404);
    await server.changeGeneration('harbour', -1);
    await update({ name: 'No' }, writer, 401);
    await server.changeGeneration('harbour', -1);
    await server.faultAt(null);
    assert.deepEqual(await history(bot), before);
    assert.equal((await update({ user: bot, handle: 'builds', name: 'Helper' }, writer)).user.handle, 'builds');
    const action = { by_id: 1, key: 'token', token_id: token, target_id: bot, owner_id: bot };
    assert.deepEqual((await history()).actions.at(-1), action);
    assert.equal(await name(), 'Ana Maria');
    console.log('PASS: current and retained account handles, bot self changes, exact target after handle reassignment, membership epochs, session, generation and role rechecks');
  });
  await run(async (_, mf) => {
    const { call, ws, server, update, name, history } = await open(mf);
    await ws.faultAt('alarm');
    const invalid = { authorization: 'Bearer moot_not-a-real-invalid' };
    for (const address of ['harbour', 'missing']) {
      await call(`${address}/user.update`, { avatar_id: 1 }, invalid, 401);
      await call(`${address}/user.update`, { avatar_id: 1 }, session('cal'), 404);
    }
    await update({ user: bot, remove_avatar: true }, member, 403);
    assert.equal(await ws.alarmAttempts(), 0);
    await ws.faultAt(null);
    const before = await history();
    await server.faultAt('before Directory');
    await update({ name: 'Never committed' }, admin, 503);
    await server.faultAt(null);
    assert.deepEqual(await history(), before);
    assert.equal(await name(), 'Ana Maria');
    await server.faultAt('after Directory');
    await update({ name: 'Committed' }, writer, 503);
    await server.faultAt(null);
    assert.equal((await update()).user.name, 'Committed');
    assert.equal(await name(), 'Ana Maria');
    const committed = await history();
    assert.equal(committed.frames.length, before.frames.length + 1);
    await update({ name: 'Committed' }, writer);
    assert.equal(await name(), 'Committed');
    assert.deepEqual(await history(), committed);
    await server.faultAt('name copy');
    assert.equal((await update({ name: 'Local only' })).user.name, 'Local only');
    await server.faultAt(null);
    assert.equal(await name(), 'Committed');
    const local = await history();
    await update({ name: 'Local only' });
    assert.equal(await name(), 'Local only');
    assert.deepEqual(await history(), local);
    let next;
    await held(ws, 'hold profile', () => update({ name: 'First' }), async () => {
      next = call('bikes/user.update', { name: 'Second' });
      assert.equal(await Promise.race([next.then(() => 'early'), wait(50, 'waiting')]), 'waiting');
    });
    assert.equal((await next).user.name, 'Second');
    assert.equal((await update()).user.name, 'First');
    assert.equal(await name(), 'Second');
    console.log('PASS: rejected profile requests never arm cleanup; refused, lost and failed copies preserve the workspace result, idempotent retry and name order');
  });
  await run(async (_, mf) => {
    const { call, ws, update, name, history, state, upload } = await open(mf);
    const selected = await upload(member);
    await ws.fillAllowance(1_000_000_000 - selected.size);
    await upload(member, png, 413);
    const input = { name: 'New Ben', avatar_id: selected.id, notify: 'all' };
    const before = await history(2);
    await ws.faultAt('alarm');
    await update(input, member, 503);
    await ws.faultAt(null);
    assert.deepEqual(await history(2), before);
    assert.equal(await name(member), 'Ben Jones');
    assert.equal((await state()).loose, 2);
    const chosen = await update(input, member);
    assert.equal(chosen.user.avatar_url, selected.url);
    const told = await history(2);
    assert.deepEqual(told.frames.slice(-2).map(e => e.type), ['user.updated', 'notify.updated']);
    assert.equal((await state()).loose, 1);
    const loose = await upload(member);
    await upload(member, png, 413);
    await ws.removeAllowanceFixture();
    const seen = await mf.dispatchFetch(site + selected.url, { headers: admin });
    assert.deepEqual(Buffer.from(await seen.arrayBuffer()), png);
    await ws.faultAt('alarm');
    assert.deepEqual(await update(input, member), chosen);
    assert.equal(await ws.alarmAttempts(), 0);
    await ws.faultAt(null);
    assert.deepEqual(await history(2), told);
    const missing = await update({ avatar_id: 9999 }, admin, 404);
    assert.deepEqual([missing.error.field, missing.error.message], ['avatar_id', 'That file is gone.']);
    for (const avatar_id of [loose.id, selected.id]) assert.deepEqual(await update({ user: bot, avatar_id }, admin, 404), missing);
    const sent = await upload(admin);
    await ws.faultAt('attach');
    assert.deepEqual(await update({ avatar_id: sent.id, name: 'Never' }, admin, 404), missing);
    await ws.faultAt(null);
    assert.deepEqual(await update({ avatar_id: sent.id }, admin, 404), missing);
    await call('harbour/file.delete', { file_id: sent.id, sure: true });
    assert.equal((await update()).user.name, 'First');
    assert.equal(await name(), 'Second');
    const text = await upload(member, Buffer.from('not a picture'));
    const { error } = await update({ avatar_id: text.id, name: 'No', notify: 'none' }, member, 400);
    assert.deepEqual([error.message, error.field], ['Use a PNG, JPEG, GIF or WebP picture.', 'avatar_id']);
    const large = Buffer.alloc(2_000_001);
    png.copy(large);
    const send = bytes => post(mf, files + '?name=full.png', bytes, member);
    const big = await send(large);
    assert.equal((await update({ avatar_id: big.id }, member, 400)).error.message, 'That picture is too big. The limit is 2 MB.');
    assert.deepEqual(await update({}, member), chosen);
    assert.equal(await name(member), 'New Ben');
    assert.deepEqual(await history(2), told);
    await ws.sweep(now + 86_400_000);
    assert.deepEqual(await state(), { files: 1, loose: 0, live: 1, staged: 0, pending: 0 });
    assert.equal(await ws.wake(), null);
    assert.deepEqual(await update({ avatar_id: loose.id }, member, 404), missing);
    assert.deepEqual(await update({}, member), chosen);
    const shared = await upload(admin);
    const profile = await update({ user: bot, avatar_id: shared.id });
    assert.equal(profile.user.avatar_url, shared.url);
    const atLimit = await send(large.subarray(0, 2_000_000));
    assert.equal((await update({ avatar_id: atLimit.id }, member)).user.avatar_url, atLimit.url);
    assert.equal((await state()).pending, 0); // the bot still has the first picture's bytes
    assert.equal((await mf.dispatchFetch(site + selected.url, { headers: member })).status, 404);
    const picture = await mf.dispatchFetch(site + shared.url, { headers: member });
    assert.deepEqual(Buffer.from(await picture.arrayBuffer()), png);
    console.log('PASS: only a caller’s loose picture becomes an avatar, 2 MB boundary, rollback, quota release, expiry, visibility and shared references');

    const replacement = await upload(admin, Buffer.from('GIF89areplacement'));
    const change = { user: bot, avatar_id: replacement.id, status: 'Changed', notify: 'all' };
    const current = await state(), events = await history(bot);
    await ws.faultAt('rollback profile');
    await update(change, writer, 500);
    await ws.faultAt(null);
    assert.deepEqual(await update({}, robot), profile);
    assert.deepEqual(await state(), current);
    assert.deepEqual(await history(bot), events);
    await ws.interruptPlan('Directory');
    await update(change, writer, 503);
    guard = await ws.wake();
    assert.equal(guard, now + 60_000);
    assert.deepEqual(await state(), { files: 2, loose: 0, live: 2, staged: 0, pending: 1 });
    const changed = await history(bot);
    assert.equal(changed.actions.length, events.actions.length + 1);
    assert.deepEqual(changed.frames.slice(-2).map(e => e.type), ['user.updated', 'notify.updated']);
    assert.equal((await update(change, writer)).user.avatar_url, replacement.url);
    assert.deepEqual(await history(bot), changed);
    assert.equal((await mf.dispatchFetch(site + shared.url, { headers: member })).status, 404);
    console.log('PASS: profile, picture, events, audit and last-reference retirement roll back together; interrupted commit acknowledgement leaves a durable wake');
  });
  await run(async (_, mf) => {
    const { ws, update, state, history, upload, freeze } = await open(mf);
    const bucket = await mf.getR2Bucket('FILES');
    assert.equal(await ws.wake(), guard);
    await ws.faultAt('lost delete');
    await ws.sweep(guard);
    assert.equal((await state()).pending, 1);
    let fresh;
    await held(ws, 'hold delete', () => ws.sweep(guard + 60_000), async () => {
      fresh = await upload(admin);
      await update({ avatar_id: fresh.id });
    });
    assert.equal((await state()).pending, 0);
    const seen = await mf.dispatchFetch(site + fresh.url, { headers: member });
    assert.deepEqual(Buffer.from(await seen.arrayBuffer()), png);
    await ws.faultAt('replan');
    assert.equal((await update({ remove_avatar: true }, robot)).user.avatar_url, null);
    assert.equal(await ws.alarmAttempts(), 2);
    assert.equal(await ws.wake(), now + 60_000);
    await ws.faultAt(null);
    const after = await history(bot);
    await update({ remove_avatar: true }, robot);
    assert.deepEqual(await history(bot), after);
    await ws.sweep(now + 60_000);
    for (const bytes of [Buffer.from('RIFF0000WEBP'), Buffer.from([255, 216, 255])]) {
      const image = await upload(admin, bytes);
      assert.equal((await update({ avatar_id: image.id })).user.avatar_url, image.url);
    }
    await update({ remove_avatar: true });
    await update({ remove_avatar: true }, member);
    await ws.sweep(now + 60_000);
    assert.deepEqual(await state(), { files: 0, loose: 0, live: 0, staged: 0, pending: 0 });
    assert.equal(await ws.wake(), null);
    assert.equal((await bucket.list()).objects.length, 0);
    console.log('PASS: interrupted avatar cleanup survives restart and lost R2 replies; unlocked retry, late replan failure, all four formats and idempotent removal');

    const start = now + 600_000;
    await freeze(start);
    for (const who of [admin, writer]) {
      await update({ status: 'x'.repeat(256 * 1024) }, who, 413);
      await update({ user: 'ben' }, who, 403);
      for (let i = 2; i < 300; i++) await update({ status: String(i) }, who);
      assert.equal((await update({}, who, 429)).error.retry_after, 1);
    }
    await freeze(start + 50);
    for (const who of [admin, writer]) {
      assert.equal((await update({}, who)).user.status, '299');
      await update({}, who, 429);
    }
    console.log('PASS: 300 profile attempts per session or token, including oversized and unauthorized targets, exactly one ordinary charge and no destructive charge');
  });
}
