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
    assert.equal(response.status, expected, `${path}: ${JSON.stringify(value)}`);
    return value;
  }
  const create = (address, expected = 200) => call('workspace.create', { name: `Team ${address}`, address }, admin, expected);
  return { server, call, create, team };
}

const handles = async (team, id) => JSON.parse(await team.handles(id));

async function accounts(server, call, team) {
  const token = grant => ({ authorization: `Bearer moot_server_not-a-real-token-${grant}` });
  // The token works at admission, then expires while account.show waits for a workspace.
  await server.faultAt('expire server token');
  await call('account.show', {}, token('idle'));
  await server.faultAt(null);
  await call('account.show', {}, token('idle'), 401);
  for (const op of ['account.list', 'account.update']) {
    await call(op, {}, {}, 401);
    await call(op, {}, { ...admin, ...workspaceToken }, 401);
    await call(op, {}, { ...admin, ...serverToken }, 403);
    await call(`harbour/${op}`, {}, admin, 404);
  }
  for (const who of [member, token('member'), token('write'), token('expired')]) {
    await call('account.list', { cursor: 'bad' }, who, 403);
  }
  const first = await call('account.list', { limit: 2 }, token('manage'));
  assert.deepEqual([first.count, first.truncated, first.next_cursor], [2, true, '12']);
  assert.deepEqual(first.items.map(a => [a.handle, a.workspace_addresses]),
    [['ana', ['bikes', 'harbour']], ['ben', ['harbour']]]);
  const ben = (await call('account.show', {}, member)).account;
  assert.deepEqual(first.items[1], { ...ben, last_used_at: ben.created_at, workspace_addresses: ['harbour'] });
  const last = await call('account.list', { cursor: first.next_cursor });
  assert.deepEqual([last.count, last.limit, last.truncated, last.next_cursor, last.items[0].handle], [1, 200, false, null, 'cal']);
  assert.equal((await call('account.list', { limit: 5000 })).limit, 1000);
  assert.equal((await call('account.list', { cursor: '9223372036854775807' })).count, 0);
  for (const cursor of ['0', '-1', 'x', '9223372036854775808']) {
    assert.equal((await call('account.list', { cursor }, admin, 400)).error.field, 'cursor');
  }
  await call('account.list', { limit: 0 }, admin, 400);
  const rename = (handle, who, status) => call('account.update', { handle }, who, status);
  for (const handle of ['@all', '123', 'x'.repeat(33)]) {
    assert.equal((await rename(handle, member, 400)).error.field, 'handle');
  }
  await call('account.update', { account: 'ben', handle: 'other' }, admin, 400);
  await team(2).bot('robot');
  for (const handle of ['@Ben', '@Robot']) {
    const { error } = await rename(handle, token('write'), 409);
    assert.deepEqual([error.field, error.message], ['handle', 'That handle is taken.']);
  }
  // The account has no user in bikes, so the bot there keeps its handle and does not block this change.
  assert.equal((await rename('robot', { ...admin, ...token('member') })).id, 12);
  assert.deepEqual((await call('account.list', {})).items.map(a => a.handle), ['ana', 'robot', 'cal']);
  assert.deepEqual(await handles(team(2), 3), ['robot', []]);
  await rename('ben', member);
  await server.faultAt('after HandleOfBot');
  await rename('never', admin, 503);
  assert.equal((await call('account.show', {})).account.handle, 'ana');
  assert.equal((await server.info('harbour')).dirty, 0);
  await server.disarm();
  await server.faultAt('before Reconcile');
  assert.equal((await rename(' @Ana-L ', token('write'))).handle, 'ana-l');
  assert.equal(await server.armed(), true);
  for (const address of ['harbour', 'bikes']) assert.equal((await server.info(address)).dirty, 1);
  assert.deepEqual(await handles(team(1), 1), ['ana', []]);
  await server.faultAt(null);
  // An existing member retrying a join must not clear the pending handle repair without copying it.
  await call('invite.join', link, member);
  assert.equal((await server.info('harbour')).dirty, 0);
  assert.deepEqual(await handles(team(1), 1), ['ana-l', ['ana-l']]);
  assert.equal(await server.runRepair(), true);
  await rename('ana', member, 409);
  await server.faultAt('after Reconcile');
  await rename('ana-m', token('expired')); // A former manage grant can still write.
  await server.faultAt(null);
  for (const address of ['harbour', 'bikes']) assert.equal((await server.info(address)).dirty, 1);
  assert.equal(await server.runRepair(), true);
  await rename('ana-m');
  for (const id of [1, 2]) assert.deepEqual(await handles(team(id), 1), ['ana-m', ['ana-l', 'ana-m']]);
  for (const handle of ['a'.repeat(32), 'ana-4', 'ana-5']) await rename(handle);
  assert.match((await rename('ana-6', admin, 409)).error.message, /5 times this month/);
  await rename('ana-l');
  await rename('ana-6', admin, 409);
  console.log('PASS: account pages, roles, token grants, handle conflicts and retention, armed repair before and after a lost copy');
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
            const { error } = await response.json();
            if (expected === 401) assert.equal(error.open_url, `${site}/${address}/settings/tokens`);
            assert.equal(await server.lastLookup(), address === 'harbour' ? '1:Call' : '0:Call');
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
    await call('workspace.delete', { address: 'harbour', question: 'not-a-real-question' }, admin, 410);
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
    const deleted = await call('workspace.delete', { address: 'bikes' });
    assert.equal(deleted.people_count, 2);
    assert.equal((await server.info('bikes')).memberships, 2);
    assert.ok((await call('account.show', {}, session('cal'))).workspaces[0].deleted_at);
    await call('workspace.restore', { address: 'bikes' });
    console.log('PASS: trusted routing, UID membership, private channel, token scope, origin, switching and retry after lost invite reply');
  });
  await run(async (_, mf) => {
    // Use the directory, grants and workspace copies that survived the restart.
    const { server, call, create, team } = await fixture(mf);
    await accounts(server, call, team);
    await server.faultAt('after Initialize');
    await create('repair', 503);
    assert.equal(await server.armed(), true);
    assert.equal((await server.info('repair')).ready, 0);
  });
  await run(async (_, mf) => {
    const { server, call, create, team } = await fixture(mf);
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
    await call('workspace.delete', { address: 'harbour' });
    assert.deepEqual((await call('account.list', {})).items[1].workspace_addresses, []);
    await call('account.update', { handle: 'ben-closed' }, member);
    assert.equal((await handles(team(1), 2))[0], 'ben');
    await call('harbour/channel.show', general, admin, 404);
    await call('harbour/channel.show', general, workspaceToken, 401);
    await call('invite.show', link, member, 404);
    assert.ok((await call('account.show', {}, member)).workspaces[0].deleted_at);
    await server.age('harbour', 13, false);
    assert.equal(await server.runRepair(), true);
    await server.faultAt('before Advance');
    await call('workspace.restore', { address: 'harbour' }, admin, 503);
    await server.faultAt(null);
    await call('account.update', { handle: 'ben-opening' }, member);
    assert.deepEqual((await call('account.list', {})).items[1].workspace_addresses, []);
    assert.equal((await server.info('harbour')).dirty, 1);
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
    assert.equal((await handles(team(1), 2))[0], 'ben-opening');
    await team(1).deactivate();
    await team(1).bot('keeper');
    await team(1).deactivate(3);
    await call('account.update', { handle: 'ben-out' }, member);
    assert.equal((await handles(team(1), 2))[0], 'ben-out');
    assert.deepEqual((await call('account.list', {})).items[1].workspace_addresses, []);
    await call('account.update', { handle: 'keeper' }, member, 409);
    await call('harbour/channel.show', general, member, 404);
    await server.forget(12);
    await call('account.show', {}, member, 401);
    await call('workspace.delete', { address: 'harbour' });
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
    await call('workspace.delete', { address: 'bikes' });
    await server.faultAt('before Probe');
    for (const address of ['north', 'south', 'west', 'east']) await create(address, 503);
    await server.faultAt(null);
    assert.equal(await server.runRepair(), true);
    await server.faultAt('before Reconcile');
    await call('workspace.restore', { address: 'bikes' }, admin, 409);
    await server.faultAt(null);
    assert.equal((await call('workspace.list', {})).items.length, 11);
    await call('workspace.delete', { address: 'north' });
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
