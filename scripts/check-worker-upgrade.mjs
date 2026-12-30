// Run with check-worker-upgrade.sh. Separate local isolates let the entry and both object kinds
// run different builds while their namespace names, private bucket and origin stay fixed.
import assert from 'node:assert/strict';
import { createHash, randomBytes } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { resolve } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import { Log, LogLevel, Miniflare } from 'miniflare';
import { authenticator } from './check-authenticator.mjs';

const read = path => readFileSync(path, 'utf8');
const version = read('Cargo.toml').match(/^version = "([^"]+)"$/m)[1];
const esm = path => ({ type: 'esm', contents: read(path) });
function build(folder, version, id) {
  const path = `${import.meta.dirname}/${folder}/moot_cloudflare`;
  const wasm = readFileSync(`${path}_bg.wasm`);
  const names = WebAssembly.Module.exports(new WebAssembly.Module(wasm)).map(item => item.name);
  assert.ok(names.includes('database_numbered_request') && !names.some(name => /^(check_|database_seed|mcp_wire)/.test(name)));
  const modules = Object.fromEntries(['worker', 'push', 'storage', 'r2', 'streams', 'presence', 'memory'].map(name =>
    [`${name}.mjs`, esm(`crates/moot-cloudflare/${name}.mjs`)]));
  modules['moot_cloudflare.js'] = esm(`${path}.js`);
  modules['moot_cloudflare_bg.wasm'] = { type: 'wasm', contents: wasm };
  const digest = createHash('sha256').update(wasm).digest('hex');
  console.log(`Local ${folder.toUpperCase()}: ${version}, Wasm SHA-256 ${digest}`);
  return { modules, digest, version, id };
}
const a = build('a', `${version}-upgrade-test`, '00000000-0000-4000-8000-000000000001');
const b = build('b', version, '00000000-0000-4000-8000-000000000002');
assert.notEqual(a.digest, b.digest);

const site = 'https://upgrade.example';
const key = () => randomBytes(32).toString('base64url');
const setup = { token: key(), workspace_name: 'Team', workspace_address: 'team', name: 'Owner', handle: 'owner' };
const rescue = { token: key() };
const bytes = 'private-upgrade-file';
const providerSecret = key();
const privateSettings = [setup.token, rescue.token, providerSecret];
const secrets = [...privateSettings, bytes, 'private-upgrade-message', '__Host-moot_session'];
const logs = [];
let outbound = 0;
const outboundService = { type: 'fetcher', handler() { outbound++; return new Response(null, { status: 403 }); } };
const text = value => ({ type: 'text', value });
const root = mkdtempSync(resolve(import.meta.dirname, 'local-'));
let mf, phase, lastCall;
async function boot(label, entry, server = entry, workspace = entry, inspect = false) {
  await mf?.dispose();
  phase = label;
  lastCall = 'start';
  function worker(name, build) {
    const modules = { ...build.modules };
    if (inspect) {
      for (const file of ['check-storage.mjs', 'check-worker-upgrade.mjs']) modules[file] = esm(`crates/moot-server/src/store/${file}`);
    }
    const config = {
      name, compatibilityDate: '2026-12-17', compatibilityFlags: ['global_fetch_strictly_public'],
      manifest: { mainModule: inspect ? 'check-worker-upgrade.mjs' : 'worker.mjs', modules },
      exports: Object.fromEntries(['Server', 'Workspace'].map(kind => [kind, { type: 'durable-object', storage: 'sqlite' }])),
      env: {
        MOOT_URL: text(site), MOOT_SETUP_KEY: text(setup.token), MOOT_MAX_UPLOAD: text('7MB'), MOOT_LOG_SLOW: text('2s'),
        ...(inspect && { FIRST: text(read('crates/moot-server/migrations/workspace/0001_start.sql')) }),
        MOOT_OIDC_ISSUER: text('https://id.example'), MOOT_OIDC_NAME: text('Local ID'),
        MOOT_OIDC_CLIENT_ID: text('moot'), MOOT_OIDC_CLIENT_SECRET: text(providerSecret),
        ...(build.recovery && { MOOT_RESCUE_KEY: text(build.recovery) }), VERSION: { type: 'json', value: { id: build.id } },
        SERVER: { type: 'durable-object', worker: 'directory', exportName: 'Server' },
        WORKSPACES: { type: 'durable-object', worker: 'rooms', exportName: 'Workspace' },
        FILES: { type: 'r2', name: 'private-upgrade' },
      },
    };
    return { config, dev: { outboundService } };
  }
  mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false, resourcePersistencePath: root,
    log: new Log(LogLevel.NONE), handleStructuredLogs: line => logs.push(line.message),
    workers: [worker('entry', entry), worker('directory', server), worker('rooms', workspace)] });
}
const owner = {}, member = {};
async function call(path, input = {}, who = owner, status = 200, receipt) {
  lastCall = path;
  const url = `${site}/${path.replace(/[^/]+$/, 'api/v1/$&')}`;
  const response = await mf.dispatchFetch(url, { method: 'POST', redirect: 'manual', headers: { origin: site, ...who,
    'content-type': 'application/json' }, body: JSON.stringify(input) });
  lastCall = `${path} HTTP ${response.status}`;
  assert.equal(response.status, status);
  if (receipt) assert.equal(response.headers.get('moot-deployment'), receipt);
  if (response.headers.has('set-cookie')) {
    const cookie = response.headers.get('set-cookie');
    assert.match(cookie, /^__Host-moot_session=.+; Path=\/; HttpOnly; SameSite=Lax; .*; Secure$/);
    who.cookie = cookie.split(';')[0];
    secrets.push(who.cookie.split('=')[1]);
  }
  const result = await response.text();
  const headers = JSON.stringify([...response.headers]);
  assert.ok(privateSettings.every(value => !result.includes(value) && !headers.includes(value)));
  const body = JSON.parse(result);
  if (body.attempt) secrets.push(body.attempt, body.options.publicKey.challenge);
  return body;
}
async function info(build, needsSetup = false) {
  const result = await call('server.info', {}, {}, 200, build.id);
  assert.deepEqual([result.version, result.needs_setup, result.provider], [build.version, needsSetup, 'Local ID']);
}
async function identity(who) {
  const { account, workspaces } = await call('account.show', {}, who);
  const session = (await call('auth.list_sessions', {}, who)).items.find(item => item.current);
  return { account, session: session.id, passkey: session.passkey_id,
    workspaces: workspaces.map(({ id, address, role }) => [id, address, role]) };
}
async function stored() {
  const bucket = await mf.getR2Bucket('FILES');
  const { objects, truncated } = await bucket.list();
  assert.ok(!truncated && objects.length === 1);
  const [{ key }] = objects;
  secrets.push(key);
  assert.equal(await (await bucket.get(key)).text(), bytes);
  return key;
}

async function installation() {
  await boot('setup', a);
  await info(a, true);
  const sign = authenticator(site);
  await call('setup.finish', sign(await call('setup.start', setup)));
  const token = new URL((await call('team/invite.create')).url).hash.slice(1);
  secrets.push(token);
  const start = await call('team/invite.start', { token, name: 'Reader', handle: 'reader' }, member);
  await call('team/invite.finish', authenticator(site)(start), member);
  const other = await call('workspace.create', { name: 'Spare', address: 'spare' });
  await call('spare/message.send', { channel: 'general', text: 'Separate', nonce: 'separate' });
  const channel = await call('team/channel.create', { name: 'plans', kind: 'private' });
  const { file } = await call('team/file.upload', { name: 'note.txt', content: Buffer.from(bytes).toString('base64') });
  const note = { channel: 'plans', text: 'private-upgrade-message', nonce: 'before', file_ids: [file.id] };
  const original = await call('team/message.send', note);
  const { secret } = await call('team/token.create', { name: 'Local', may: 'read' });
  secrets.push(secret);
  const program = { authorization: `Bearer ${secret}` };
  const team = await call('team/client.boot');
  const object = await stored();
  const first = await identity(owner), second = await identity(member);
  assert.notEqual(first.account.id, second.account.id);
  assert.ok(first.passkey && second.passkey);
  assert.deepEqual([team.version, first.workspaces.length, second.workspaces.length], [a.version, 2, 1]);
  console.log('PASS: A created two passkey sessions, two workspaces and a private attachment in R2');

  async function check(server, workspace) {
    await info(server);
    assert.deepEqual(await identity(owner), first);
    assert.deepEqual(await identity(member), second);
    const current = await call('team/client.boot');
    assert.equal(current.version, workspace.version);
    assert.equal(current.max_upload, 7_000_000);
    assert.deepEqual(current.workspace, team.workspace);
    assert.deepEqual(current.users, team.users);
    assert.equal(current.channels.find(item => item.name === 'plans').id, channel.id);
    assert.equal((await call('spare/client.boot')).workspace.id, other.id);
    assert.equal((await call('spare/message.list', { channel: 'general' })).items[0].text, 'Separate');
    assert.deepEqual(await call('team/message.show', { message_id: original.id }, program), original);
    await call('team/message.show', { message_id: original.id }, member, 404);
    await call('team/file.download', { file_id: file.id }, member, 404);
    const download = await call('team/file.download', { file_id: file.id, inline: true });
    secrets.push(new URL(download.download_url).searchParams.get('key'));
    assert.equal(download.content, bytes);
    assert.equal(await stored(), object);
    const report = await call('server.check');
    assert.equal(report.workspaces.find(w => w.id === team.workspace.id).files, Buffer.byteLength(bytes));
    assert.deepEqual([report.log.log, report.log.slow], ['info', '2s']);
    assert.equal(report.log.expires_at, null);
    await call('setup.start', setup, {}, 409);
    await call('auth.use_link', rescue, {}, 404);
    const wrongSite = await mf.dispatchFetch('https://other.example/api/v1/server.info', { method: 'POST', redirect: 'manual' });
    assert.equal(wrongSite.status, 404);
  }

  const rescueBuild = { ...a, id: '00000000-0000-4000-8000-000000000003', recovery: `owner:${Date.now()}:${rescue.token}` };
  await boot('recovery on A', rescueBuild);
  await info(rescueBuild);
  const recovered = {};
  await call('auth.use_link', rescue, recovered);
  assert.equal((await identity(recovered)).account.id, first.account.id);
  await boot('B entry, A server, B workspace', b, a, b);
  await check(a, b);
  assert.ok((await call('server.set_log', { log: 'http=debug', for: '5m' })).expires_at);
  const interrupted = sign(await call('auth.start', {}, {}));
  const pending = { channel: 'plans', text: 'During rollout', nonce: 'during' };
  await call('team/message.send', pending); // Discard the first result; retry only with the same nonce.
  await boot('A entry, B server, A workspace', a, b, a);
  await check(b, a);
  await call('auth.finish', interrupted, {}, 400);
  const fresh = {};
  await call('auth.finish', sign(await call('auth.start', {}, fresh)), fresh);
  assert.equal((await identity(fresh)).account.id, first.account.id);
  const creations = async () => (await call('team/event.list', { since: team.seq })).items.filter(e => e.type === 'message.created');
  const committed = await creations();
  assert.equal(committed.length, 1);
  const saved = committed[0].data.message;
  assert.deepEqual([saved.text, saved.channel_id], [pending.text, channel.id]);
  const replay = await call('team/message.send', pending);
  assert.equal(replay.id, saved.id);
  assert.deepEqual(await creations(), committed);
  console.log('PASS: both mixed directions, Server receipt and run reset, interrupted passkey, nonce retry and one event');

  await boot('upgrade', b);
  await check(b, b);
  const after = await call('team/message.send', { ...pending, nonce: 'after', text: 'After upgrade' });
  // Even restoring the old deployment with its used rescue binding cannot reactivate it.
  await boot('compatible rollback', rescueBuild);
  await check(rescueBuild, rescueBuild);
  assert.deepEqual(await call('team/message.show', { message_id: after.id }), after);
  const rollback = await call('team/message.send', { ...pending, nonce: 'rollback', text: 'After rollback' });
  await boot('redeploy', b);
  await check(b, b);
  assert.deepEqual(await call('team/message.show', { message_id: rollback.id }), rollback);
  console.log('PASS: B, compatible rollback to A, B again; retained writes, identities, access, bindings, settings and bytes');
  return { team: String(team.workspace.id), object };
}

async function inspect(build, kind, name) {
  await boot(`private ${kind} check`, build, build, build, true);
  const objects = await mf.getDurableObjectNamespace(kind === 'server' ? 'SERVER' : 'WORKSPACES');
  return objects.getByName(name);
}

const snapshot = async object => JSON.parse(await object.fingerprint());

async function workspaceAlarms(room) {
  const due = Date.now() + 600_000;
  await room.arm(due);
  const before = await snapshot(room);
  lastCall = 'unconfirmed stamp';
  assert.equal(await room.cold(due, 'before'), 'refused');
  assert.deepEqual(await snapshot(room), before);
  lastCall = 'failed open after compatible stamp';
  assert.equal(await room.cold(due, 'commit'), 'refused');
  const { guard, membership } = await room.deadlines();
  assert.deepEqual([guard, membership, (await snapshot(room)).alarm], [due + 60_000, due + 30_000, due + 30_000]);
  lastCall = 'failed cleanup after open';
  assert.equal(await room.cold(guard, 'cleanup'), 'refused');
  const retry = guard + 60_000;
  assert.equal((await snapshot(room)).alarm, retry);
  assert.equal((await room.deadlines()).guard, retry);
  lastCall = 'retry';
  assert.equal(await room.cold(retry), 'ok');
  assert.equal((await room.deadlines())?.guard, undefined);
  lastCall = 'alarm after removal';
  await room.erase();
  const empty = await snapshot(room);
  assert.equal(await room.cold(), 'ok');
  assert.deepEqual(await snapshot(room), empty);
  console.log('PASS: no writes before validation, failed compatible open keeps retry and earlier wake, no recreation after removal');
}

async function schemas({ team, object }) {
  const migrations = read('crates/moot-server/src/store/migrations.rs');
  const paths = [...migrations.matchAll(/include_str!\(".*?migrations\/([^"]+\.sql)"\)/g)].map(match => match[1]);
  const count = {};
  for (const [kind, prefix] of [['server', 21], ['workspace', 24]]) {
    const files = paths.filter(path => path.startsWith(`${kind}/`) || path.startsWith(`worker/${kind}/`));
    count[kind] = files.length;
    assert.ok(count[kind] > prefix);
    const name = `interrupted-${kind}`;
    const old = await inspect(a, kind, name);
    if (kind === 'workspace') {
      const empty = await snapshot(old);
      assert.equal(await old.cold(), 'ok');
      assert.deepEqual(await snapshot(old), empty);
    }
    await old.prefix(kind, files.slice(0, prefix).map(path => read(`crates/moot-server/migrations/${path}`)));
    const before = await snapshot(old);
    assert.equal(await old.migrate(kind, 'commit'), 'Could not open the database.');
    const retry = await inspect(b, kind, name);
    assert.deepEqual(await snapshot(retry), before);
    assert.equal(await retry.migrate(kind), count[kind]);
    assert.equal(await retry.migrate(kind), count[kind]);
    if (kind === 'server') assert.deepEqual(await retry.serverPrefix(prefix), [4, 50, 1000, 100]);
    else {
      assert.deepEqual(await retry.tokenKinds(), [0, 1]);
      await workspaceAlarms(retry);
    }
  }
  console.log(`PASS: interrupted populated prefixes, restart and atomic retry to ${count.server}/${count.workspace}`);

  for (const kind of ['workspace', 'server']) {
    const name = kind === 'workspace' ? team : 'server';
    const current = await inspect(b, kind, name);
    assert.equal(await current.migrate(kind), count[kind]);
    lastCall = 'compatible cold alarm';
    assert.equal(await current.cold(), 'ok');
    const due = Date.now() + 600_000;
    await current.arm(due);
    assert.equal(await current.future(kind), count[kind] + 1);
    const before = await snapshot(current);
    await boot(`future ${kind}`, a);
    if (kind === 'workspace') {
      await call('team/message.send', { channel: 'general', text: 'Refuse this' }, owner, 503);
      await call('spare/client.boot');
    } else await call('server.info', {}, {}, 503);
    const refused = await inspect(a, kind, name);
    assert.equal(await refused.migrate(kind), 'This database needs a newer moot.');
    assert.deepEqual(await snapshot(refused), before);
    // Direct delivery must not displace a still-scheduled alarm. Workerd itself consumes a real one.
    lastCall = 'cold alarm with pending wake';
    assert.equal(before.alarm, due);
    assert.equal(await refused.cold(due), 'refused');
    assert.deepEqual(await snapshot(refused), before);
    lastCall = 'workerd alarm';
    await refused.fire();
    const stop = Date.now() + 5000;
    while (!await refused.delivered() && Date.now() < stop) await wait(10);
    assert.equal(await refused.delivered(), 'refused');
    assert.deepEqual(await snapshot(refused), { ...before, alarm: null });
    assert.equal(await stored(), object);
    console.log(`PASS: future ${kind} cold alarm preserved pending wake; actual delivery consumed only the platform alarm`);
  }
  console.log('PASS: both future schemas refused; application tables, rows, key-value data and R2 unchanged');
}

try {
  await schemas(await installation());
  await mf.dispose();
  mf = undefined;
  assert.equal(outbound, 0);
  assert.ok(logs.some(line => line.includes('action.done')));
  assert.ok(logs.every(line => secrets.every(value => value && !line.includes(value))));
  console.log('PASS: no outbound requests or private markers in the captured local logs');
} catch (error) {
  // Miniflare exceptions and assertion diffs may include binding values or private records.
  const line = error.stack?.match(/check-worker-upgrade\.mjs:(\d+):/)?.[1];
  console.error(`FAIL: ${phase}, ${lastCall}, check-worker-upgrade.mjs:${line ?? '?'}`);
  process.exitCode = 1;
} finally {
  await mf?.dispose();
  rmSync(root, { recursive: true, force: true });
}
