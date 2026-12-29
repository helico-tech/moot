import assert from 'node:assert/strict';
import { setTimeout as wait } from 'node:timers/promises';

const site = 'https://moot.example';
const session = name => ({ cookie: `__Host-moot_session=not-a-real-session-${name}`, origin: site });
const admin = session('ana');
const member = session('ben');
const serverToken = { authorization: 'Bearer moot_server_not-a-real-token' };
const workspaceToken = { authorization: 'Bearer moot_not-a-real-token' };
const general = { channel: 'general' };
const link = { url: `${site}/harbour/invite#not-a-real-invite` };

async function fixture(mf) {
  const server = (await mf.getDurableObjectNamespace('SERVER')).getByName('server');
  const teams = await mf.getDurableObjectNamespace('WORKSPACES');
  const team = id => teams.getByName(String(id));
  async function call(path, body, who = admin, expected = 200) {
    const url = site + '/' + path.replace(/^(.*\/)?([^/]+)$/, (_, prefix, op) => `${prefix ?? ''}api/v1/${op}`);
    const response = await mf.dispatchFetch(url, { method: 'POST', headers: { 'content-type': 'application/json', ...who },
      body: JSON.stringify(body) });
    const value = await response.json();
    if (expected === 429) assert.equal(response.headers.get('retry-after'), String(value.error.retry_after));
    assert.equal(response.status, expected, `${path}: ${JSON.stringify(value)}`);
    return value;
  }
  const create = (address, expected = 200) => call('workspace.create', { name: `Team ${address}`, address }, admin, expected);
  return { server, call, create, team };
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

async function uploadCapacity(mf, server, call, writer, large) {
  const budget = 50 * 1024 * 1024;
  const small = { name: 'small', content: 'aGk=' };
  const send = (body, who, status) => call('harbour/file.upload', body, who, status);
  for (const fail of [true, false]) {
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
      // The serialized and parsed plans plus Server's original messages exceed 14 MB alone.
      assert.equal(await server.fits(budget - 14_000_000), false);
      await send(small, member);
      await call('bikes/file.upload', small, admin);
    } finally { await server.release(fail); }
    await Promise.all(pending);
    await send(large, writer);
    assert.equal(await server.fits(budget), true);
  }
  // With just 1 MiB free, the decoded file fits but not the encoded request and plan.
  await held(server, null, () => server.holdBuffers(budget - 1024 * 1024), async () => {
    const { error } = await send(large, writer, 503);
    assert.equal(error.code, 'unavailable');
    await send(small, writer);
  });
  await send(large, writer);
  assert.equal(await server.fits(budget), true);
  console.log('PASS: shared ten-upload limit, other users and workspaces, client cancellation, failure, encoded buffer pressure and retry');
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
  const started = performance.now();
  const result = await mf.dispatchFetch('http://127.0.0.1/', {
    headers: { 'slow-json': 'yes' }, signal: AbortSignal.timeout(40_000),
  });
  assert.deepEqual(await result.json(), [503, 401, 403, 400, 'The request broke off.', 3]);
  assert.ok(performance.now() - started >= 29_000);
  console.log('PASS: incomplete inline JSON releases buffers and reports timeout only after admission');
  for (const [who, status] of [[{}, 401], [serverToken, 401], [workspaceToken, 403], [session('cal'), 404],
    [{ ...admin, origin: 'https://other.example' }, 403], [{ 'x-moot-user': '1' }, 401]]) await upload(input, who, status);
  await call('bikes/file.upload', input, writer, 401);
  await upload({ ...input, object_key: 'mine' }, admin, 400);
  await upload({ ...input, staged: { name: 'mine' } }, admin, 400);
  await upload({ ...input, user_id: 2 }, admin, 400);
  await upload({ ...input, width: 65536 }, admin, 400);
  await upload({ name: 'url' }, admin, 503);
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
  assert.equal((await mf.dispatchFetch(site + first.file.url)).status, 404);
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
  for (const inline of [false, true]) await call('harbour/file.download', { file_id: id, inline }, admin, 503);
  await call('harbour/file.delete', { file_id: id, sure: true }, admin, 503);

  const copies = await Promise.all([upload(input), upload(input)]);
  assert.notEqual(copies[0].file.id, copies[1].file.id);
  assert.deepEqual(await keys(), [original]);
  await team.shareFixtures(id, copies[0].file.id);
  await show(id, member, 404); // private channel
  assert.equal(await team.inspectedBytes(), null);
  await show(copies[0].file.id, member); // avatar
  assert.equal(await team.inspectedBytes(), png.toString('hex'));

  for (const fault of ['get', 'missing reply']) {
    await server.faultAt(fault);
    const failed = await upload(input, admin, 503);
    assert.ok(!JSON.stringify(failed).includes('private'));
  }
  await server.faultAt(null);
  for (const broken of [Buffer.alloc(1), Buffer.alloc(png.length)]) {
    await bucket.put(original, broken);
    await upload(input, admin, 503);
    assert.deepEqual(await keys(), [original]);
  }
  assert.deepEqual(await counts(), { files: 3, objects: 1 });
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
  assert.equal((await upload({ name: 'large', content: lines })).file.size, 180000);
  await uploadCapacity(mf, server, call, writer, { name: 'large', content: lines });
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
  await held(server, 'hold put', () => upload(fresh, admin, 404), async () => {
    assert.equal((await server.remove('harbour'))[0], 200);
    await call('workspace.restore', { address: 'harbour' }); // same user and stamp, newer generation
  });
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
            assert.equal(await server.lastLookup(), address === 'harbour' ? '1:Call' : '0:Call');
            if (expected === 401) assert.equal((await response.json()).error.open_url, `${site}/${address}/settings/tokens`);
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
  let saved;
  await run(async (_, mf) => {
    const { server, call, team } = await fixture(mf);
    saved = await inlineFiles(mf, server, call, team(1));
  });
  await run(async (_, mf) => {
    const { server, call, create, team } = await fixture(mf);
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
    await server.age('harbour', 15, false);
    await team(1).replaceStamp('not-this-object');
    assert.equal(await server.runRepair(), false);
    assert.ok(await bucket.head(prefix + 'file'));
    await team(1).replaceStamp(before.incarnation);
    await server.faultAt('after Forget');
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
}
