// The owner-authorized runner supplies the exact new origin, a temporary key and the second deployment.
import assert from 'node:assert/strict';
import { chromium } from 'playwright';

export async function check({ origin, key, restart }) {
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage();
    async function open() {
      const response = await page.goto(origin);
      assert.ok(response.ok() && response.headers()['x-run'] === 'first' && page.url() === `${origin}/`);
    }
    await open();
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('WebAuthn.enable');
    await cdp.send('WebAuthn.addVirtualAuthenticator', { options: {
      protocol: 'ctap2', transport: 'internal', hasResidentKey: true, hasUserVerification: true,
      isUserVerified: true, automaticPresenceSimulation: true,
    } });
    const call = (op, input = {}, reason) => page.evaluate(async ({ origin, body }) => {
      if (location.origin !== origin) throw Error('Unexpected origin');
      const response = await fetch(origin, { method: 'POST', redirect: 'error', headers: { 'content-type': 'application/json' },
        body: JSON.stringify(body) });
      if (!response.headers.get('content-type')?.includes('application/json')) {
        const code = (await response.text()).match(/(?:error|code)\s*:?\s*(\d{3,5})/i)?.[1];
        throw Error(`${body.op}: HTTP ${response.status}, unexpected response, service code ${code ?? 'unknown'}`);
      }
      const result = await response.json();
      return { status: response.status, ...result };
    }, { origin, body: { key, op, input } }).then(answer => {
      assert.equal(answer.status, reason ? 400 : 200, `${op}: ${answer.status}`);
      assert.equal(answer.reason, reason);
      return answer;
    });
    const cookie = async () => (await page.context().cookies(origin)).find(c => c.name === '__Host-moot_session');
    const post = { channel: 'general', text: 'Synthetic test message', nonce: 'one' };
    const direct = (cookie, from, access = key) => fetch(origin, { method: 'POST', redirect: 'error',
      headers: { 'content-type': 'application/json', origin: from, cookie },
      body: JSON.stringify({ key: access, op: 'event.list', input: {} }) });
    assert.equal((await direct('', origin, 'not-a-key')).status, 404);
    assert.equal((await direct('', origin, 'x'.repeat(64))).status, 404);
    const setup = { workspace_name: 'Proof', workspace_address: 'proof', name: 'Test owner', handle: 'owner' };
    const { attempt, options } = (await call('setup.start', setup)).data;
    const credential = await page.evaluate(async input => {
      const publicKey = PublicKeyCredential.parseCreationOptionsFromJSON(input.publicKey);
      if (publicKey.authenticatorSelection.residentKey !== 'required') throw Error('Expected resident key');
      return (await navigator.credentials.create({ publicKey })).toJSON();
    }, options);
    const done = await call('setup.finish', { attempt, credential });
    assert.equal(done.data.account.server_admin, true);
    const saved = await cookie();
    assert.ok(saved?.secure && saved.httpOnly && saved.sameSite === 'Lax');
    const header = `${saved.name}=${saved.value}`;
    assert.equal((await direct(header, origin)).status, 200);
    assert.equal((await direct(header, 'https://other.invalid')).status, 403);
    await call('auth.logout');
    assert.ok(!await cookie());
    const rejected = async () => {
      const response = await direct(header, origin);
      assert.equal(response.status, 400);
      assert.equal((await response.json()).reason, 'Unauthorized:');
    };
    await rejected();
    console.log('PASS HTTPS: browser registration, wrong request origin, logout and revoked cookie');

    const sign = async (wrongPort = false) => {
      const { attempt, options } = (await call('auth.start')).data;
      if (wrongPort) await page.goto(`${origin}:8443/`);
      const credential = await page.evaluate(async input => {
        const publicKey = PublicKeyCredential.parseRequestOptionsFromJSON(input.publicKey);
        return (await navigator.credentials.get({ publicKey })).toJSON();
      }, options);
      if (wrongPort) await open();
      return { attempt, credential };
    };
    // Only the negative assertion uses a synthetic alternate port. It never sends traffic to that port.
    await page.route(`${origin}:8443/**`, route => route.fulfill({ contentType: 'text/html', body: '<title>other</title>' }));
    await call('auth.finish', await sign(true), 'another_address');
    const login = await sign();
    assert.equal((await call('auth.finish', login)).data.handle, 'owner');
    await call('auth.finish', login, 'took too long');
    console.log('PASS HTTPS: wrong WebAuthn origin, sign-in and consumed challenge');
    await call('message.send', { ...post, channel: 'outside' }, 'Forbidden:');
    await call('message.send', { ...post, file_ids: [42] }, 'NotFound:');
    await call('message.send', { channel: 'general', text: 'Before' });
    const since = (await call('event.list')).data.seq;
    assert.equal(since, 1);
    const { data: message } = await call('message.send', post);
    assert.equal(message.text, post.text);
    assert.deepEqual((await call('message.send', post)).data, message);
    const show = { message_id: message.id };
    const before = await call('message.show', show);
    assert.deepEqual(before.data, message);
    assert.ok(before.server && before.workspace);
    const pending = await sign();
    console.log('PASS HTTPS: Rust send, retry and read through separate objects');
    await restart();
    const after = await call('message.show', show);
    assert.ok(after.server && after.server !== before.server && after.workspace && after.workspace !== before.workspace);
    assert.deepEqual(after.data, message);
    await rejected();
    await call('auth.finish', pending, 'took too long');
    const replay = (await call('event.list', { since })).data;
    assert.equal(replay.reset, false);
    assert.equal(replay.seq, since + 1);
    assert.equal(replay.items.length, 1);
    assert.equal(replay.items[0].seq, replay.seq);
    assert.equal(replay.items[0].type, 'message.created');
    assert.deepEqual(replay.items[0].data.message, message);
    const next = (await call('event.list', { since: replay.seq })).data;
    assert.equal(next.reset, false);
    assert.equal(next.seq, replay.seq);
    assert.deepEqual(next.items, []);
    await call('auth.logout');
    await call('auth.finish', await sign());
    await call('auth.logout');
    console.log('PASS HTTPS: both instances replaced; stored message, session, passkey and exactly one replay survived');
  } finally {
    await browser.close();
  }
}
