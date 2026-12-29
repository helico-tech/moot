// Chromium supplies real WebAuthn assertions. Only local workerd sees the synthetic credentials.
import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { join } from 'node:path';
import { Miniflare } from 'miniflare';
import { chromium } from 'playwright';

const secret = () => randomBytes(32).toString('base64url');
const original = 'https://moot.example', moved = 'https://chat.example';
const name = '__Host-moot_session';
const text = value => ({ type: 'text', value });

export async function login(config, resourcePersistencePath) {
  const browser = await chromium.launch();
  const page = await browser.newPage();
  const setup = { token: secret(), workspace_name: 'First', workspace_address: 'first', name: 'Owner', handle: 'owner' };
  const owner = (key, at = Date.now()) => `owner:${at}:${key}`;
  let mf, site, server, pages = false, storage = resourcePersistencePath;
  const deploy = async (rescue = '', version = 'one', address = original, key = setup.token) => {
    await mf?.dispose();
    site = address;
    const env = { ...config.env, MOOT_URL: text(site), MOOT_SETUP_KEY: text(key), MOOT_RESCUE_KEY: text(rescue),
      VERSION: { type: 'json', value: { id: version } } };
    mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
      resourcePersistencePath: storage, workers: [{ config: { ...config, env } }] });
    server = (await mf.getDurableObjectNamespace('SERVER')).getByName('server');
    const receipt = await post('server.info', {}, { 'moot-deployment': 'not-the-deployment' });
    assert.equal(receipt.status, 200);
    assert.equal(receipt.headers.get('moot-deployment'), version);
    assert.equal(receipt.headers.get('cache-control'), 'no-store');
    await receipt.json();
  };
  const post = (op, input = {}, headers = { origin: site }) => mf.dispatchFetch(`${site}/api/v1/${op}`, {
    method: 'POST', headers: { 'content-type': 'application/json', ...headers }, body: JSON.stringify(input),
  });
  const check = async (status, op, input, headers) => {
    const response = await post(op, input, headers);
    assert.equal(response.status, status, `${op}: HTTP ${response.status}`);
    return response.json();
  };
  const session = async () => (await page.context().cookies(site)).find(c => c.name === name);
  const call = (op, input = {}, status = 200) => page.evaluate(async ({ op, input, status }) => {
    const response = await fetch('/api/v1/' + op, {
      method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(input),
    });
    if (response.status !== status) throw Error(`${op}: HTTP ${response.status}, expected ${status}`);
    return response.json();
  }, { op, input, status });
  const create = async ({ attempt, options }) => ({ attempt, credential: await page.evaluate(async options => {
    const publicKey = PublicKeyCredential.parseCreationOptionsFromJSON(options.publicKey);
    return (await navigator.credentials.create({ publicKey })).toJSON();
  }, options) });
  const sign = async () => {
    const { attempt, options } = await call('auth.start');
    const credential = await page.evaluate(async options => {
      const publicKey = PublicKeyCredential.parseRequestOptionsFromJSON(options.publicKey);
      return (await navigator.credentials.get({ publicKey })).toJSON();
    }, options);
    return { attempt, credential };
  };
  try {
    const transport = async route => {
      const request = route.request();
      if (request.method() !== 'POST') {
        // Playwright serves only the built sign-in pages and static files. All POSTs go through workerd.
        const path = new URL(request.url()).pathname;
        const dist = '../../crates/moot-web/ui/dist';
        if (pages && ['/login', '/setup', '/link'].includes(path)) return route.fulfill({ path: join(dist, 'index.html') });
        if (pages && /^\/(?:assets\/[\w.-]+|theme\.js|favicon\.svg|manifest\.webmanifest)$/.test(path)) {
          return route.fulfill({ path: join(dist, path) });
        }
        return route.fulfill({ contentType: 'text/html', body: '<title>moot</title>' });
      }
      const response = await mf.dispatchFetch(request.url(), { method: 'POST', headers: await request.allHeaders(), body: request.postData() });
      await route.fulfill({ status: response.status, headers: Object.fromEntries(response.headers), body: await response.text() });
    };
    await page.route('**/*', transport);
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('WebAuthn.enable');
    const { authenticatorId } = await cdp.send('WebAuthn.addVirtualAuthenticator', { options: {
      protocol: 'ctap2', transport: 'internal', hasResidentKey: true, hasUserVerification: true,
      isUserVerified: true, automaticPresenceSimulation: true,
    } });
    await deploy('', 'zero', original, '');
    await page.goto(site);
    assert.equal((await call('server.info')).needs_setup, true);
    await call('setup.start', setup, 404);
    await deploy();
    await call('setup.start', { ...setup, token: secret() }, 404);
    await check(403, 'setup.start', setup, {});
    const stale = await call('setup.start', setup);
    await deploy();
    await call('setup.finish', { attempt: stale.attempt, credential: {} }, 400);
    const first = await create(await call('setup.start', setup));
    const second = await create(await call('setup.start', setup));
    await check(403, 'setup.finish', first, { origin: moved });
    const race = await Promise.all([post('setup.finish', first), post('setup.finish', second)]);
    assert.deepEqual(race.map(r => r.status).sort(), [200, 409]);
    const winner = race.findIndex(r => r.status === 200);
    const cookie = race[winner].headers.get('set-cookie');
    assert.ok(cookie?.startsWith(name + '='));
    const done = await race[winner].json();
    assert.equal(done.account.server_admin, true);
    assert.equal(done.workspace.address, 'first');
    assert.deepEqual({ ...await server.access() }, { accounts: 1, sessions: 1, passkeys: 1, setup: 1, rescued: 0, used: 1 });
    const other = [second, first][winner];
    await cdp.send('WebAuthn.removeCredential', { authenticatorId, credentialId: Buffer.from(other.credential.id, 'base64url').toString('base64') });
    await check(200, 'auth.logout', {}, { cookie: cookie.split(';')[0], origin: site });
    await deploy();
    await call('setup.start', setup, 409);
    assert.equal((await call('server.info')).needs_setup, false);
    console.log('PASS: real Worker setup, no key, wrong key and origin, eviction, concurrent finishes, one account, reservation and audit');

    const login = await sign();
    await check(403, 'auth.finish', login, { origin: site, 'sec-fetch-site': 'cross-site' });
    assert.equal((await call('auth.finish', login)).handle, 'owner');
    const before = await session();
    assert.ok(before?.secure && before.httpOnly && before.sameSite === 'Lax' && before.path === '/');
    assert.ok(Math.abs(before.expires - Date.now() / 1000 - 90 * 86400) < 60);
    await call('auth.finish', login, 400);
    await call('auth.finish', await sign());
    assert.ok((await session()).value !== before.value);
    await check(401, 'account.show', {}, { origin: site, cookie: `${name}=${before.value}` });
    const devices = await call('auth.list_sessions');
    assert.equal(devices.count, 1);
    assert.ok(devices.items[0].current && devices.items[0].user_agent.includes('Chrome'));
    const saved = `${name}=${(await session()).value}`;
    const made = await call('account.sign_in_link');
    const there = await post('auth.use_link', { token: new URL(made.url).hash.slice(1) });
    assert.equal(there.status, 200);
    const elsewhere = there.headers.get('set-cookie').split(';')[0];
    await there.json();
    const both = await call('auth.list_sessions');
    assert.equal(both.count, 2);
    const session_id = both.items.find(one => !one.current).id;
    await call('auth.revoke_session', { session_id });
    await check(401, 'account.show', {}, { origin: site, cookie: elsewhere });
    await call('auth.revoke_session', { session_id }, 404);
    await call('auth.logout');
    assert.ok(!await session());
    await deploy();
    await check(401, 'account.show', {}, { origin: site, cookie: saved });
    const link = { token: secret() };
    await server.link(link.token, Date.now() + 60_000);
    await check(403, 'auth.use_link', link, { origin: moved });
    await call('auth.use_link', link);
    await call('auth.use_link', link, 404);
    await call('auth.logout');
    console.log('PASS: real assertions, secure cookie rotation and revocation, devices and single-use links after restart');

    await server.earlier();
    const malformed = { token: secret() };
    await deploy(owner(`other:${Date.now()}:${malformed.token}`));
    await call('auth.use_link', malformed, 404);
    const rescue = { token: secret() };
    await deploy(owner(rescue.token, Date.now() - 600_000));
    await call('auth.use_link', rescue, 404);
    await deploy(owner(rescue.token), 'two');
    await call('auth.use_link', rescue, 404);
    const active = secret(), at = Date.now();
    await deploy(owner(active, at));
    assert.equal(await server.expired(active, at + 600_000), 404);
    await call('auth.use_link', { token: active }, 404); // Even a backward clock step cannot revive it.
    const retired = { token: secret() };
    const old = owner(retired.token);
    await deploy(old, 'before');
    await deploy('', 'removed');
    await deploy(old, 'before');
    await call('auth.use_link', retired, 404);
    const carried = { token: secret() };
    const same = owner(carried.token);
    await deploy(same, 'before');
    await deploy(same, 'after');
    await call('auth.use_link', carried, 404);
    const renamed = { token: secret() };
    await deploy(owner(renamed.token));
    await server.renameOwner('another');
    await server.renameOwner('owner');
    await call('auth.use_link', renamed, 404);
    const demoted = { token: secret() };
    await deploy(owner(demoted.token));
    await server.admin(false);
    await call('auth.use_link', demoted, 404);
    await server.admin(true);
    await call('auth.use_link', demoted, 404);
    const fresh = { token: secret() };
    await deploy('', 'three', moved, '');
    await page.goto(site);
    const envelope = owner(fresh.token);
    await deploy(envelope, 'four', moved, '');
    for (const headers of [{}, { origin: original }, { origin: moved, 'sec-fetch-site': 'cross-site' },
      { origin: original, authorization: 'Bearer not-a-real-token' }]) await check(403, 'auth.use_link', fresh, headers);
    await deploy(envelope, 'four', moved, '');
    const attempts = await Promise.all([post('auth.use_link', fresh), post('auth.use_link', fresh)]);
    assert.deepEqual(attempts.map(r => r.status).sort(), [200, 404]);
    const recovered = attempts.find(r => r.status === 200).headers.get('set-cookie').split(';')[0];
    await page.context().addCookies([{ name, value: recovered.slice(name.length + 1), url: site, secure: true, httpOnly: true }]);
    const oldKeys = (await call('passkey.list')).items;
    assert.equal(oldKeys.length, 1);
    assert.equal(oldKeys[0].works_here, false);
    const addition = await create(await call('passkey.start'));
    const added = await call('passkey.finish', addition);
    assert.equal(added.host, new URL(moved).hostname);
    assert.ok(added.works_here && added.current);
    await check(401, 'account.show', {}, { origin: site, cookie: recovered });
    const renamedKey = await call('passkey.update', { passkey_id: added.id, name: 'New address' });
    assert.equal(renamedKey.name, 'New address');
    await call('passkey.delete', { passkey_id: added.id }, 409);
    await call('passkey.delete', { passkey_id: oldKeys[0].id });
    await call('auth.logout');
    await call('auth.finish', await sign());
    assert.equal((await call('account.show')).sign_in_links.length, 1);
    const audit = await server.access();
    assert.equal(audit.rescued, 1);
    assert.equal(audit.used, 2);
    await deploy(envelope, 'four', moved, '');
    await call('auth.use_link', fresh, 404);
    await deploy(owner(fresh.token), 'five', moved, '');
    await call('auth.use_link', fresh, 404);
    console.log('PASS: rescue expiry from activation, retirement, admin recheck, hostname change, concurrent redemption and permanent replay refusal');
    let limited;
    for (let i = 0; i < 130; ++i) {
      const response = await post('auth.use_link', { token: 'wrong' });
      if (response.status === 429) { limited = response; break; }
      assert.equal(response.status, 404);
    }
    assert.ok(Number(limited?.headers.get('retry-after')) > 0);
    console.log('PASS: rejected link guesses charge the address bucket and return Retry-After');

    pages = true;
    for (const width of [1280, 390]) {
      storage = join(resourcePersistencePath, `ui-${width}`);
      await page.context().clearCookies();
      await page.setViewportSize({ width, height: 844 });
      await cdp.send('WebAuthn.clearCredentials', { authenticatorId });
      const setupKey = secret(), rescueKey = secret();
      const press = label => page.getByRole('button', { name: label, exact: true }).click();
      const paste = (label, key) => page.getByLabel(label).evaluate((input, key) => {
        if (input.type !== 'password') throw Error('A key needs a masked field');
        input.value = key;
        input.dispatchEvent(new Event('input', { bubbles: true }));
      }, key);
      const privatePage = async key => {
        const history = await cdp.send('Page.getNavigationHistory');
        assert.ok(!JSON.stringify(history).includes(key));
        assert.ok(await page.evaluate(key => !JSON.stringify([window.history.state, sessionStorage, localStorage]).includes(key), key));
      };
      await deploy('', 'setup', original, setupKey);
      await page.goto(site + '/login');
      await page.getByRole('link', { name: 'Set up moot' }).click();
      await press('Use a setup key');
      await paste('Setup key', setupKey);
      await press('Continue');
      await page.getByLabel('Workspace name').fill('First');
      await page.getByLabel('Your name').fill('Owner');
      await privatePage(setupKey);
      // goTo replaces history before reloading. The URL alone does not mean the new page has loaded.
      await Promise.all([page.waitForEvent('load'), press('Make a passkey')]);
      await page.waitForURL(site + '/first/c/general');
      await privatePage(setupKey);
      assert.equal((await server.access()).setup, 1);
      await deploy(owner(rescueKey), 'rescue', moved, '');
      await page.goto(site + '/link');
      await page.getByText('Deployment: rescue', { exact: true }).waitFor();
      await paste('Rescue key', rescueKey);
      await press('Sign in on this device');
      await page.getByRole('heading', { name: 'You’re signed in, Owner' }).waitFor();
      await privatePage(rescueKey);
      const added = page.waitForResponse(r => r.url().endsWith('/passkey.finish'));
      await press('Make a passkey');
      assert.equal((await added).status(), 200);
      assert.equal((await server.access()).passkeys, 2);
      // Stop background account reads and drain handlers before replacing the local runtime.
      await page.goto('about:blank');
      await page.unrouteAll({ behavior: 'wait' });
      await page.route('**/*', transport);
    }
    console.log('PASS: desktop and phone React setup, deployment receipt, rescue and replacement passkey without keys in history or browser storage');
  } finally {
    await browser.close();
    await mf?.dispose();
  }
}
