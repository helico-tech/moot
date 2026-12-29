import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Miniflare } from 'miniflare';
import { chromium } from 'playwright';

const origin = 'https://moot.test';
const other = `${origin}:8443`;
const modules = {};
for (const file of ['local.mjs', 'worker.mjs', 'moot_proof.js', 'moot_proof_bg.wasm']) {
  const wasm = file.endsWith('.wasm');
  modules[file] = { type: wasm ? 'wasm' : 'esm', contents: readFileSync(file, wasm ? null : 'utf8') };
}
function schema(kind) {
  const dir = `../../crates/moot-server/migrations/${kind}`;
  const files = readdirSync(dir).filter(name => name.endsWith('.sql')).sort();
  const value = files.map(name => readFileSync(`${dir}/${name}`, 'utf8')).join('\n') + '\nSELECT 1;';
  return { type: 'text', value };
}
const config = {
  name: 'proof', compatibilityDate: '2026-12-17',
  manifest: { mainModule: 'local.mjs', modules },
  exports: {
    Server: { type: 'durable-object', storage: 'sqlite' },
    Workspace: { type: 'durable-object', storage: 'sqlite' },
  },
  env: {
    SERVER: { type: 'durable-object', worker: 'proof', exportName: 'Server' },
    WORKSPACES: { type: 'durable-object', worker: 'proof', exportName: 'Workspace' },
    ORIGIN: { type: 'text', value: origin },
    SERVER_SCHEMA: schema('server'), WORKSPACE_SCHEMA: schema('workspace'),
  },
};

const browser = await chromium.launch();
const state = mkdtempSync(join(tmpdir(), 'moot-proof-'));
try {
  const page = await browser.newPage();
  let server;
  // Playwright is the local transport. Only the test can reach the objects. No DNS, TLS endpoint or public routes.
  const name = '__Host-moot_session';
  await page.route('**/*', async route => {
    const request = route.request();
    if (request.method() !== 'POST') return route.fulfill({ contentType: 'text/html', body: '<title>moot proof</title>' });
    const { op, input } = request.postDataJSON();
    const headers = await request.allHeaders();
    try {
      const answer = JSON.parse(await server.call(headers.origin, op, input, headers.cookie));
      await route.fulfill({ json: answer.data, headers: answer.headers });
    } catch (e) {
      await route.fulfill({ status: 400, body: e.message });
    }
  });
  async function run(test) {
    const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
      resourcePersistencePath: state, workers: [{ config }] });
    try {
      const servers = await mf.getDurableObjectNamespace('SERVER');
      server = servers.getByName('server');
      const spaces = await mf.getDurableObjectNamespace('WORKSPACES');
      await test(spaces.getByName('1'));
    } finally {
      await mf.dispose();
    }
  }
  const call = (op, input = {}) => page.evaluate(async body => {
    const result = await fetch('/proof', {
      method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
    });
    if (!result.ok) throw Error(await result.text());
    return result.json();
  }, { op, input });
  const session = async () => (await page.context().cookies(origin)).find(c => c.name === name);
  async function noEvents(since) {
    const result = await call('event.list', { since });
    assert.equal(result.reset, false);
    assert.equal(result.seq, since);
    assert.deepEqual(result.items, []);
  }
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('WebAuthn.enable');
  await cdp.send('WebAuthn.addVirtualAuthenticator', { options: {
    protocol: 'ctap2', transport: 'internal', hasResidentKey: true, hasUserVerification: true,
    isUserVerified: true, automaticPresenceSimulation: true,
  } });
  await page.goto(origin);
  const sign = async () => {
    const { attempt, options } = await call('auth.start');
    const credential = await page.evaluate(async input => {
      const publicKey = PublicKeyCredential.parseRequestOptionsFromJSON(input.publicKey);
      return (await navigator.credentials.get({ publicKey })).toJSON();
    }, options);
    return { attempt, credential };
  };
  const post = { channel: 'general', text: "It's ?2, not ?1. 你好", nonce: 'one' };
  let interrupted, revoked, message, since;
  await run(async () => {
    const setup = { token: await server.seed(), workspace_name: 'Proof', workspace_address: 'proof',
      name: 'Test owner', handle: 'owner' };
    await assert.rejects(call('setup.start', { ...setup, token: 'not-the-link' }), /NotFound/);
    const { attempt, options } = await call('setup.start', setup);
    const credential = await page.evaluate(async input => {
      const publicKey = PublicKeyCredential.parseCreationOptionsFromJSON(input.publicKey);
      if (publicKey.authenticatorSelection.residentKey !== 'required') throw Error('Expected a discoverable passkey');
      return (await navigator.credentials.create({ publicKey })).toJSON();
    }, options);
    const done = await call('setup.finish', { attempt, credential });
    assert.equal(done.account.server_admin, true);
    assert.equal(done.workspace.address, 'proof');
    await assert.rejects(call('setup.start', setup), /Conflict/);
    const cookie = await session();
    assert.ok(cookie?.secure && cookie.httpOnly && cookie.sameSite === 'Lax' && cookie.path === '/');
    assert.ok(Math.abs(cookie.expires - Date.now() / 1000 - 90 * 86400) < 60);
    revoked = `${name}=${cookie.value}`;
    await noEvents(0);
    assert.equal(JSON.parse(await server.call(origin, 'event.list', {}, revoked)).data.seq, 0);
    await assert.rejects(async () => server.call(other, 'event.list', {}, revoked), /Wrong request origin/);
    console.log('PASS: browser setup, passkey and session; separate Server and Workspace SQLite objects');
    await call('auth.logout');
    assert.ok(!await session());
    await assert.rejects(call('message.send', post), /Unauthorized/);
    await assert.rejects(async () => server.call(origin, 'message.send', post, revoked), /Unauthorized/);
    console.log('PASS: sign-out cleared the browser cookie and rejected a saved copy');
    interrupted = await sign();
  });
  await run(async workspace => {
    await assert.rejects(call('auth.finish', interrupted), /took too long/);
    const mismatch = await sign();
    mismatch.attempt = (await call('auth.start')).attempt;
    await assert.rejects(call('auth.finish', mismatch), /another_challenge/);
    const challenge = await call('auth.start');
    await page.goto(other);
    await assert.rejects(call('auth.start'), /Wrong request origin/);
    const wrong = await page.evaluate(async input => {
      const publicKey = PublicKeyCredential.parseRequestOptionsFromJSON(input.publicKey);
      return (await navigator.credentials.get({ publicKey })).toJSON();
    }, challenge.options);
    await page.goto(origin);
    await assert.rejects(call('auth.finish', { attempt: challenge.attempt, credential: wrong }), /another_address/);
    assert.ok(!await session());
    const login = await sign();
    assert.equal((await call('auth.finish', login)).handle, 'owner');
    await assert.rejects(call('auth.finish', login), /took too long/);
    console.log('PASS: sign-in after restart; interrupted, mismatched and consumed challenges and wrong origins rejected');
    await assert.rejects(call('message.send', { ...post, channel: 'outside' }), /Forbidden/);
    await assert.rejects(call('message.send', { ...post, file_ids: [42] }), /That file is gone/);
    assert.deepEqual({ ...await workspace.counts() }, { messages: 0, events: 0 });
    await workspace.failNextSend();
    await assert.rejects(call('message.send', post), /Failure after event insertion/);
    assert.deepEqual({ ...await workspace.counts() }, { messages: 0, events: 0 });
    await noEvents(0);
    console.log('PASS: membership checks; Rust error after message insert and injected failure after event insert roll back');
    const hidden = await call('message.send', { channel: 'private', text: 'Private' });
    since = (await call('event.list')).seq;
    assert.equal(since, 1);
    assert.deepEqual((await call('event.list', { since: 0 })).items[0].data.message, hidden);
    await workspace.leavePrivate();
    await assert.rejects(call('message.send', { ...post, channel: 'private' }), /NotFound/);
    await assert.rejects(call('message.show', { message_id: hidden.id }), /NotFound/);
    const filtered = await call('event.list', { since: 0 });
    assert.equal(filtered.reset, false);
    assert.equal(filtered.seq, since);
    assert.deepEqual(filtered.items, []);
    console.log('PASS: after leaving a private channel, its message and stored event are no longer visible');
    message = await call('message.send', post);
    assert.equal(message.text, post.text);
    assert.deepEqual(await call('message.send', post), message);
    await assert.rejects(call('message.send', { ...post, text: 'different' }), /Conflict/);
    assert.deepEqual(await call('message.show', { message_id: message.id }), message);
    assert.deepEqual({ ...await workspace.counts() }, { messages: 2, events: 2 });
    console.log('PASS: Rust message.send and message.show; nonce retry does not duplicate the message or event');
  });
  await run(async workspace => {
    const show = { message_id: message.id };
    await assert.rejects(async () => server.call(origin, 'message.show', show, revoked), /Unauthorized/);
    assert.deepEqual(await call('message.show', show), message);
    const page = await call('event.list', { since });
    assert.equal(page.reset, false);
    assert.equal(page.seq, since + 1);
    assert.equal(page.items.length, 1);
    assert.equal(page.items[0].seq, page.seq);
    assert.equal(page.items[0].type, 'message.created');
    assert.deepEqual(page.items[0].data.message, message);
    await noEvents(page.seq);
    assert.deepEqual({ ...await workspace.counts() }, { messages: 2, events: 2 });
    console.log('PASS: session and message survived restart; event.list replays once from the preceding cursor');
    await workspace.deactivate();
    await assert.rejects(call('message.show', show), /NotFound/);
    await assert.rejects(call('event.list', { since }), /NotFound/);
    console.log('PASS: a valid server session cannot read as a deactivated workspace user');
  });
} finally {
  await browser.close();
  rmSync(state, { recursive: true, force: true });
}
