// Launched by access::worker::both_hosts. Use the same rows, fixtures and callers in both hosts.
import assert from 'node:assert/strict';
import { request } from 'node:http';
import { randomBytes } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { isDeepStrictEqual } from 'node:util';
import { authenticator } from './check-authenticator.mjs';
import { isolated } from './check-outbound.mjs';

const { site, version, port, setup, rows, statuses, operations, steps, words, allowances } = JSON.parse(readFileSync(0, 'utf8'));
const statusOf = new Map(statuses);
const table = new Map(rows.map(row => [row.id, row]));
assert.equal(table.size, operations + steps);
assert.equal(rows.filter(row => row.tool).length, operations);
const build = new URL('../target/check-worker/', import.meta.url);
const { Miniflare } = createRequire(build)('miniflare');

function worker(key) {
  const modules = {};
  for (const name of ['worker', 'storage', 'r2', 'push', 'streams', 'presence', 'memory']) {
    const path = new URL(`../crates/moot-cloudflare/${name}.mjs`, import.meta.url);
    modules[`${name}.mjs`] = { type: 'esm', contents: readFileSync(path, 'utf8') };
  }
  modules['moot_cloudflare.js'] = { type: 'esm', contents: readFileSync(new URL('default/moot_cloudflare.js', build), 'utf8') };
  modules['moot_cloudflare_bg.wasm'] = { type: 'wasm', contents: readFileSync(new URL('default/moot_cloudflare_bg.wasm', build)) };
  const object = exportName => ({ type: 'durable-object', worker: 'access', exportName });
  const config = {
    name: 'access', compatibilityDate: '2026-12-17', compatibilityFlags: ['global_fetch_strictly_public'],
    manifest: { mainModule: 'worker.mjs', modules },
    exports: Object.fromEntries(['Server', 'Workspace'].map(name => [name, { type: 'durable-object', storage: 'sqlite' }])),
    env: { MOOT_URL: { type: 'text', value: site }, MOOT_SETUP_KEY: { type: 'text', value: key },
      VERSION: { type: 'json', value: { id: '00000000-0000-4000-8000-000000000001' } },
      SERVER: object('Server'), WORKSPACES: object('Workspace'), FILES: { type: 'r2' } },
  };
  return new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
    handleStructuredLogs: () => {}, workers: [isolated({ config })] });
}

const mismatches = [];
const levels = ['read', 'write', 'manage'];
const channelRules = ['CanRead', 'InChannel', 'AdminWhoCanRead', 'CreatorOrAdmin', 'Author', 'AuthorOrAdmin'];
const success = { code: 'ok' };
const approval = { code: 'needs_person' };
const forbidden = message => ({ code: 'forbidden', message });
const hidden = { code: 'not_found', hidden: true };

// The native rule and sample are the oracle for a missing attempt, invite, passkey, provider, etc.
// A different refusal (or admitting nobody to a row) must not pass just because both hosts agree.
function expected(host, { id, workspace, access: { rule, refusal }, right }, { name, may, scope }, target) {
  const secret = target?.kind === 'private';
  const admin = ['admin', 'owner'].includes(name);
  const inside = ['author', 'inside', 'bot'].includes(name);
  const publicRow = rule === 'Anyone' || rule === 'AnyoneWith';
  const validToken = scope === (workspace ? 'workspace' : 'server');
  // There is no demo mode on the Worker. It hides this step before even checking the bearer.
  if (id === 'auth.demo' && host === 'Worker') return { code: 'no_operation', message: refusal.replace('VERSION', version) };
  if (!publicRow) {
    if (name === 'nobody' || (may && !validToken)) return { code: 'unauthorized' };
    if (workspace && ['gone', 'elsewhere', 'server_admin'].includes(name)) return { code: 'not_found', message: words.missing };
    if (rule === 'ServerAdmin' && name !== 'server_admin') return forbidden('Only a server admin can do this.');
    if (['Admin', 'AdminWhoCanRead'].includes(rule) && !admin) return forbidden(words.admins);
  }
  const key = forbidden(name === 'bot' ? words.botKey : 'This token may not do that. Make one that can: ');
  if (validToken) {
    if (!workspace && !right) return forbidden(words.browser);
    if (name === 'bot' && ['Passkey', 'Browser'].includes(right)) return forbidden(words.noBots);
    const least = right === 'Read' ? 'read' : !right || right === 'Write' ? 'write' : 'manage';
    if (levels.indexOf(may) < levels.indexOf(least)) return key;
    if (target?.kind === 'other') {
      if (!admin) return target.memberRefusal;
      if (may !== 'manage') return key;
    }
    if (rule === 'WithASession') return forbidden(words.browser);
    if (rule === 'Person' && name === 'bot') return forbidden('Only a person can do this.');
  }
  if (id === 'passkey.create' || rule === 'PersonInTheBrowser') return approval;
  if (refusal) return { message: refusal.replace('VERSION', version) };
  if (validToken && right === 'Passkey') return approval;
  if (secret && !inside) return hidden;
  if (rule === 'InChannel' && !inside) return forbidden('Join #');
  if (rule === 'Author' && name !== 'author') return forbidden('Only the person who wrote it can do this.');
  if (['CreatorOrAdmin', 'AuthorOrAdmin'].includes(rule) && name !== 'author') {
    if (!admin) return forbidden('Only an admin can do this, or the person');
    if (may && may !== 'manage') return key;
  }
  if (secret && id === 'channel.add_member' && may === 'write') return key;
  return success;
}

async function matrix(host, send, setupKey) {
  const nobody = { name: 'nobody', headers: {} };
  let requests = 0;
  async function post(actor, row, input, tool = false, address = 'test') {
    const base = row.workspace ? `/${address}` : '';
    const path = base + (tool ? '/mcp' : `/api/v1/${row.id}`);
    const body = tool ? { jsonrpc: '2.0', method: 'tools/call', id: 1, params: { name: row.tool, arguments: input } } : input;
    const headers = {
      'content-type': 'application/json', accept: 'application/json, text/event-stream',
      ...(!row.tool && { origin: site }), ...actor.headers,
      // Independent synthetic clients, not a single address spending the link and anonymous allowances.
      'cf-connecting-ip': `192.0.2.${actor.ip ?? 1}`,
    };
    if (headers.origin === null) delete headers.origin;
    const res = await send(path, { method: 'POST', headers, body: JSON.stringify(body), redirect: 'error' });
    requests++;
    const json = await res.json().catch(() => { throw Error(`non-JSON response (${res.status})`); });
    if (tool) {
      assert.equal(res.status, 200);
      assert.equal(json.result?.isError, !!json.result?.structuredContent?.error);
    }
    const result = tool ? json.result.structuredContent : json;
    const error = result.error;
    if (!tool) assert.equal(res.status, error ? statusOf.get(error.code) : 200, `${row.id}: HTTP ${res.status}`);
    if (error) {
      assert.ok(error.request && error.request === res.headers.get('x-request-id'));
      delete error.request;
      assert.ok(!['internal', 'unavailable'].includes(error.code), `${row.id}: ${error.code}`);
      if (error.code === 'rate_limited') {
        assert.ok(actor.exhaust, `${row.id}: unexpected rate limit`);
        assert.equal(error.retry_after, 1);
        assert.equal(res.headers.get('retry-after'), '1');
      }
    }
    return { status: res.status, result, cookie: res.headers.get('set-cookie')?.split(';')[0] };
  }
  async function call(actor, id, input = {}, address) {
    const { status, result, cookie } = await post(actor, table.get(id), input, false, address);
    assert.equal(status, 200, `${host} fixture ${id} as ${actor.name}: ${status} ${result.error?.code} ${result.error?.field}`);
    if (cookie) actor.headers.cookie = cookie;
    return result;
  }

  const people = {};
  async function register(name, address = 'test') {
    const person = { name, proof: authenticator(site), headers: { origin: site }, ip: Object.keys(people).length + 2 };
    people[name] = person;
    const handle = name.replace('_', '-');
    if (name === 'olga') {
      const start = await call(person, 'setup.start', { ...table.get('setup.start').input, token: setupKey });
      await call(person, 'setup.finish', person.proof(start));
    } else {
      const { url } = await call(people.olga, 'invite.create', {}, address);
      const start = await call(person, 'invite.start', { name, handle, token: new URL(url).hash.slice(1) }, address);
      await call(person, 'invite.finish', person.proof(start), address);
    }
    assert.ok(person.headers.cookie);
    return person;
  }
  async function token(name, may, scope = 'workspace', address = 'test') {
    const bot = name === 'bot';
    const maker = people[bot ? 'olga' : name];
    const made = await call(maker, scope === 'server' ? 'account.create_token' : 'token.create',
      { name: 'Matrix', may, ...(bot && { user: name }) }, address);
    return { name, may, scope, headers: { authorization: `Bearer ${made.secret}` }, ip: maker.ip + 20 };
  }
  const root = await register('olga');
  await call(root, 'workspace.create', { name: 'Elsewhere', address: 'elsewhere' });
  const elsewhere = await register('elsewhere', 'elsewhere');
  const serverAdmin = await register('server_admin', 'elsewhere');
  await call(root, 'account.set_admin', { account: 'server-admin', server_admin: true });
  await call(root, 'user.deactivate', { user: 'server-admin', sure: true }, 'elsewhere');
  await call(root, 'workspace.create', table.get('workspace.create').input); // Dock, for deletion and restoration.
  await call(root, 'user.set_role', { user: 'elsewhere', role: 'owner' }, 'elsewhere');
  const foreign = { ...await token('elsewhere', 'write', 'foreign', 'elsewhere'), name: 'foreign' };
  const actors = [nobody, foreign, elsewhere, serverAdmin];
  for (const name of ['gone', 'author', 'inside', 'outsider', 'admin', 'owner']) actors.push(await register(name));
  await register('other');
  for (const role of ['owner', 'admin']) await call(root, 'user.set_role', { user: role, role });
  await call(root, 'user.deactivate', { user: 'gone', sure: true });
  const bot = await call(root, 'user.create_bot', { handle: 'bot', name: 'Bot' });
  for (const may of levels) {
    if (may !== 'manage') actors.push(await token('bot', may));
    for (const name of ['inside', 'admin', 'owner']) actors.push(await token(name, may));
    for (const name of ['inside', 'server_admin']) actors.push(await token(name, may, 'server'));
  }

  // A workspace bearer never unlocks a server step or falls back to the accompanying session.
  const mixed = { name: 'mixed', headers: { ...root.headers, ...foreign.headers } };
  // A fresh server bearer and address: the ordinary and link allowances must both be
  // charged before the browser-only refusal, even when a valid cookie came along.
  const valid = { ip: 250, exhaust: true, headers: { ...root.headers, ...(await token('olga', 'read', 'server')).headers } };
  for (const [id, size] of Object.entries(allowances)) {
    const row = table.get(id);
    // Allow for refills while we ask, as in the native limits tests.
    let used = 0;
    for (; used < 2 * size; used++) {
      const refused = await post(valid, row, row.input);
      if (refused.status === 429) break;
      assert.equal(refused.status, 403);
      assert.ok(refused.result.error.message === words.browser);
    }
    if (used < size || used === 2 * size) {
      mismatches.push(`${host}: ${id} expected 429 after ${size} calls plus refills, got ${used} refusals`);
    } else console.log(`${host}: ${id} returned 429 after ${used} browser-only refusals`);
    const noOrigin = await post({ headers: { origin: null } }, row, row.input);
    if (host === 'native') assert.equal(noOrigin.status, id === 'auth.start' ? 200 : 401);
    else {
      assert.equal(noOrigin.status, 403);
      // The site check still comes first, even with an exhausted bearer.
      for (const actor of [mixed, valid]) {
        for (const change of [{ origin: null }, { origin: 'https://other.example' }, { 'sec-fetch-site': 'cross-site' }]) {
          const cross = await post({ ...actor, headers: { ...actor.headers, ...change } }, row, row.input);
          assert.equal(cross.status, 403);
          assert.ok(cross.result.error.message === 'This request came from another site.');
        }
      }
    }
  }
  const report = table.get('client.report');
  assert.equal((await post(mixed, report, report.input)).status, 401);
  // Even a fresh proof for this same account must open another session, not rotate the ignored cookie.
  await call(mixed, 'auth.finish', root.proof(await call(mixed, 'auth.start')));
  assert.ok(mixed.headers.cookie !== root.headers.cookie);
  assert.equal((await call(root, 'auth.list_sessions')).count, 2);

  // A deleted address is indistinguishable from an unused one to both the owner and an old token.
  await call(root, 'workspace.create', { name: 'Deleted', address: 'deleted' });
  const former = await token('olga', 'write', 'workspace', 'deleted');
  await call(root, 'workspace.delete', { address: 'deleted' });
  for (const row of rows.filter(row => row.workspace && row.access.rule !== 'AnyoneWith')) {
    for (const actor of [root, former]) {
      const gone = await post(actor, row, row.input, false, 'deleted');
      const absent = await post(actor, row, row.input, false, 'nowhere');
      assert.equal(gone.status, actor === root ? 404 : 401, row.id);
      // The recovery link echoes the requested workspace and nothing about its existence.
      const error = gone.result.error;
      if (error.open_url) error.open_url = error.open_url.replace('/deleted/', '/nowhere/');
      assert.ok(isDeepStrictEqual(error, absent.result.error), `${host}: deleted workspace visible to ${row.id}`);
    }
  }

  const { author, other, inside, admin } = people;
  // Check real targets as well as a member revoking their own item in the table below.
  const theirs = (await call(other, 'invite.create')).invite;
  const key = (await call(other, 'token.create', { name: 'Private' })).token;
  for (const actor of [inside, admin]) {
    const invites = await call(actor, 'invite.list');
    assert.equal(invites.items.some(item => item.id === theirs.id), actor === admin);
    const list = await post(actor, table.get('token.list'), { user: 'other' });
    assert.equal(list.status, 403);
    for (const [id, field, target] of [['invite.revoke', 'invite_id', theirs], ['token.revoke', 'token_id', key]]) {
      if (actor === admin && id === 'invite.revoke') {
        await call(actor, id, { invite_id: target.id, sure: true });
        continue;
      }
      const revoke = value => post(actor, table.get(id), { [field]: value, sure: true });
      const hidden = await revoke(target.id);
      assert.equal(hidden.status, 404);
      assert.ok(isDeepStrictEqual(hidden.result, (await revoke(999999)).result), `${id} discloses another person's item`);
    }
  }
  assert.ok((await call(other, 'token.list')).items.some(item => item.id === key.id));

  async function channel(kind, name) {
    const { id } = await call(author, 'channel.create', { name, kind });
    for (const user of ['inside', 'bot', 'olga']) await call(author, 'channel.add_member', { channel: id, user, sure: true });
    return id;
  }
  const channels = [];
  for (const kind of ['public', 'private']) {
    const id = await channel(kind, `plans-${kind}`);
    const message = await call(author, 'message.send', { channel: id, text: `hello ${kind}` });
    channels.push({ id, kind, message: message.id, membership: await channel(kind, `join-${kind}`) });
  }
  async function attach(target) {
    const { file } = await call(author, 'file.upload', table.get('file.upload').input);
    await call(author, 'message.send', { channel: target.id, file_ids: [file.id] });
    target.file = file.id;
  }
  let unique = 0;
  async function prepare(row, actor, target, allowed) {
    const { id } = row;
    const input = { ...row.input };
    if (target?.kind === 'other') return target.makeInput();
    if (target) {
      if ('channel' in input) input.channel = ['channel.join', 'channel.leave'].includes(id) ? target.membership : target.id;
      if ('message_id' in input) input.message_id = target.message;
      if ('file_id' in input) {
        if (!target.file) await attach(target);
        input.file_id = target.file;
      }
    }
    if ('passkey_id' in input) input.passkey_id = 999999;
    if (id === 'invite.show' || id === 'invite.join') input.url = `${site}/test/invite#nothing`;
    if (id === 'channel.list' || id === 'message.search') input.limit = 100;
    if (id === 'account.set_admin') input.account = 'other';
    if (id === 'account.update') input.handle = actor.name.replace('_', '-');
    if (['user.set_role', 'user.deactivate', 'user.reactivate'].includes(id)) input.user = 'other';
    if (id === 'user.set_role') input.role = 'admin';
    if (!allowed) return input;
    switch (id) {
      case 'workspace.create': input.address = `dock-${++unique}`; break;
      case 'channel.create': input.name = `new-${++unique}`; break;
      case 'user.create_bot': input.handle = `new-bot-${++unique}`; break;
      case 'invite.revoke': input.invite_id = (await call(people[actor.name], 'invite.create')).invite.id; break;
      case 'token.revoke': input.token_id = (await call(people[actor.name], 'token.create', { name: 'End' })).token.id; break;
      case 'webhook.delete': input.webhook_id = (await call(root, 'webhook.create', table.get('webhook.create').input)).webhook.id; break;
      case 'message.delete': input.message_id = (await call(author, 'message.send', { channel: target.id, text: 'Remove' })).id; break;
      case 'file.delete': target.file = null; break;
      case 'push.keep': input.endpoint += `-${actor.name}`; break;
    }
    return input;
  }

  const covered = new Map(actors.map(actor => [actor, new Set()]));
  const answers = new Map();
  async function exercise(row, target, actor, want) {
    const { id, workspace } = row;
    const allowed = want === success;
    const where = [actor.name, actor.scope, actor.may, target?.kind].filter(Boolean).join(' ');
    const tools = row.tool && (actor === nobody || actor.scope === (workspace ? 'workspace' : 'server'));
    let http;
    for (const tool of tools ? [false, true] : [false]) {
      const label = `${id} as ${where} ${tool ? 'MCP' : 'HTTP'}`;
      try {
        const caller = tool && id === 'auth.logout' && actor.may ? await token(actor.name, actor.may, 'server') : actor;
        const input = await prepare(row, caller, target, allowed);
        const { result, status } = await post(caller, row, input, tool);
        const { error } = result;
        const code = error?.code ?? 'ok';
        if ((want.code && code !== want.code) || (want.message && !error?.message.startsWith(want.message))) {
          mismatches.push(`${host}: ${label}: expected ${want.code ?? 'sample refusal'}, received ${code}`);
        }
        if (code === 'no_operation') assert.ok(id === 'auth.demo', `${host}: no handler for ${id}`);
        if (code === 'needs_person') {
          assert.ok(error.question && error.open_url.startsWith(`${site}/account/allow#`) && error.expires_at);
          const secret = new URL(error.open_url).hash.slice(1);
          await call(people[actor.name], 'allow.answer', { secret, allow: false });
          // Keep the preview and refusal for comparison, never the temporary credentials.
          delete error.question;
          delete error.open_url;
          delete error.expires_at;
        }
        if (want.hidden) {
          const missing = { ...input };
          for (const key of ['channel', 'message_id', 'file_id']) if (key in input) missing[key] = 999999;
          const none = await post(caller, row, missing, tool);
          assert.ok(isDeepStrictEqual(error, none.result.error), 'private item is distinguishable');
        }
        if (want.message === words.missing) {
          const none = await post(caller, row, input, false, 'nowhere');
          assert.ok(isDeepStrictEqual(error, none.result.error), 'workspace is distinguishable');
        }
        if (allowed && ['channel.list', 'client.boot', 'event.list', 'message.search'].includes(id)
            && !['inside', 'author', 'bot'].includes(actor.name)) {
          assert.ok(!/plans-private|hello private/.test(JSON.stringify(result)), 'private channel leaked');
        }
        if (id === 'account.show' && allowed) {
          assert.equal('server_wrong' in result, actor.name === 'server_admin');
          if (actor.name === 'server_admin') assert.equal(result.workspaces.length, 0);
        }
        if (target?.kind === 'other' && allowed) {
          if (id === 'token.list') assert.ok(result.items.length && result.items.every(item => item.user_id === bot.id));
          if (id === 'user.update') assert.equal(result.user.id, bot.id);
        }
        if (id === 'channel.leave' && allowed && target.kind === 'private') {
          await call(root, 'channel.add_member', { channel: target.membership, user: actor.name, sure: true });
        }
        if (id === 'push.keep' && allowed) await call(actor, 'push.unsubscribe', { endpoint: input.endpoint });
        const answer = error ?? Object.keys(result).sort();
        if (tool) assert.ok(isDeepStrictEqual(answer, http), 'MCP disagrees with HTTP');
        else http = answer;
        answers.set(label, { status, answer });
        if (target?.kind !== 'other') covered.get(actor).add(`${tool ? 'MCP' : 'HTTP'} ${id}`);
      } catch (error) {
        console.error(`${host}: ${label}`);
        throw error;
      }
    }
  }

  const observer = await token('olga', 'read');
  const cursor = async () => (await call(observer, 'event.list')).seq;
  // As in a_token_does_to_the_things_of_others_what_it_may. The channel cases below
  // already target the author's things. These four need a different target from the ordinary sample.
  const others = {
    'invite.revoke': {
      makeInput: async () => ({ invite_id: (await call(other, 'invite.create')).invite.id, sure: true }),
      memberRefusal: { code: 'not_found', message: 'That invite doesn’t exist.' },
    },
    'token.revoke': {
      makeInput: async () => {
        const made = await call(root, 'token.create', { name: 'End', user: bot.id });
        return { token_id: made.token.id, sure: true };
      },
      memberRefusal: { code: 'not_found', message: 'That token doesn’t exist.' },
    },
    'token.list': { makeInput: () => ({ user: bot.id }), memberRefusal: forbidden(words.admins) },
    'user.update': { makeInput: () => ({ user: bot.id, status: `Away ${++unique}` }), memberRefusal: forbidden(words.admins) },
  };
  const targetCallers = actors.filter(actor => actor.scope === 'workspace' && ['inside', 'admin'].includes(actor.name));
  assert.equal(targetCallers.length, 2 * levels.length);
  // Archive after sending attachments. The server admin stays outside all workspaces until
  // workspace.create makes them an owner. Sign out last, once per credential.
  const last = ['channel.archive', 'channel.unarchive', 'workspace.create', 'auth.logout'];
  const order = rows.filter(row => !last.includes(row.id)).concat(last.map(id => table.get(id)));
  for (const row of order) {
    const { id, access } = row;
    const targets = channelRules.includes(access.rule) ? [...channels] : [null];
    if (others[id]) targets.push({ kind: 'other', ...others[id] });
    for (const target of targets) {
      const callers = target?.kind === 'other' ? targetCallers : actors;
      const cases = callers.map(actor => ({ actor, want: expected(host, row, actor, target) }));
      if (id === 'auth.logout') cases.reverse();
      // No successful mutation between the cursor checks, including during pending approvals.
      if ('file_id' in row.input && !target.file) await attach(target);
      const before = await cursor();
      for (const allowed of [false, true]) {
        for (const { actor, want } of cases) {
          if ((want === success) !== allowed) continue;
          await exercise(row, target, actor, want);
        }
        if (!allowed || row.reads) assert.equal(await cursor(), before, `${host} ${id} wrote an unexpected event`);
      }
    }
  }
  for (const actor of actors) {
    const seen = covered.get(actor);
    for (const row of rows) {
      assert.ok(seen.has(`HTTP ${row.id}`), `${host}: missing ${row.id} as ${actor.name}`);
      if (row.tool && (actor === nobody || actor.scope === (row.workspace ? 'workspace' : 'server'))) {
        assert.ok(seen.has(`MCP ${row.id}`), `${host}: missing tool ${row.tool} as ${actor.name}`);
      }
    }
  }
  console.log(`${host}: ${operations} operations and ${steps} steps, ${actors.length} callers, ${answers.size} access cases (${requests} requests)`);
  return answers;
}

// The native proxy preserves Host for passkeys. Connect only to TestServer, never to the synthetic site.
function loopback(path, { method, headers, body }) {
  return new Promise((resolve, reject) => {
    headers['x-forwarded-for'] = headers['cf-connecting-ip'];
    const req = request({ hostname: '127.0.0.1', port, path, method, headers: { ...headers, host: new URL(site).host } },
      res => resolve(new Response(res, { status: res.statusCode, headers: res.headers })));
    req.on('error', reject).end(body);
  });
}
const native = await matrix('native', loopback, setup);
const key = randomBytes(32).toString('base64url');
const mf = worker(key);
try {
  const actual = await matrix('Worker', (path, init) => mf.dispatchFetch(site + path, init), key);
  assert.equal(actual.size, native.size);
  for (const [label, expected] of native) {
    const got = actual.get(label);
    if (label.startsWith('auth.demo ') && expected.status === 403) {
      assert.ok(expected.answer.message === words.browser);
      assert.equal(got.status, 404);
      assert.equal(got.answer.code, 'no_operation');
    } else if (!isDeepStrictEqual(got, expected)) {
      const fields = Object.keys(expected.answer).filter(field => !isDeepStrictEqual(expected.answer[field], got?.answer[field]));
      mismatches.push(`${label}: HTTP ${expected.status}/${got?.status}, fields: ${fields.join(', ')}`);
    }
  }
  assert.equal(mismatches.length, 0, `Access differs:\n${mismatches.join('\n')}`);
  console.log('PASS: shared HTTP and MCP access matrix; Worker hides auth.demo before token admission');
} finally {
  await mf.dispose();
}
