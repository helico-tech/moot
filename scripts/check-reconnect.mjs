// Run from target/check-worker. Use the same built app, Playwright and chat controls as the native tests.
import { isolated } from './check-outbound.mjs';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { connect } from 'node:tls';
import { fileURLToPath } from 'node:url';
import { Miniflare } from 'miniflare';
import { box, message, send, texts } from '../../crates/moot-web/ui/e2e/chat.ts';

const ui = new URL('../../crates/moot-web/ui/', import.meta.url);
const { chromium, expect } = createRequire(new URL('package.json', ui))('@playwright/test');
const chat = '/harbour/c/1', api = '/harbour/api/v1/', session = '__Host-moot_session';
const value = who => `not-a-real-session-${who}`;

// Trust Miniflare's local certificate up front instead of failing and retrying every TLS handshake.
export async function certificatePin(port) {
  const local = connect({ host: '127.0.0.1', port: Number(port), rejectUnauthorized: false });
  try {
    await once(local, 'secureConnect', { signal: AbortSignal.timeout(5_000) });
    const key = local.getPeerX509Certificate().publicKey.export({ type: 'spki', format: 'der' });
    return createHash('sha256').update(key).digest('base64');
  } finally { local.destroy(); }
}

export async function reconnect(config, resourcePersistencePath) {
  // Pin the port allocated by workerd before setting the trusted origin. No other listener or proxy.
  const options = (port, env) => ({ host: '127.0.0.1', https: true, port, cf: false, enableDevRegistry: false,
    resourcePersistencePath, workers: [isolated({ config: { ...config, env } })] });
  const mf = new Miniflare(options(0, config.env));
  // This runs directly under Node, outside Playwright's test timeout.
  const deadline = AbortSignal.timeout(60_000);
  let launch;
  async function check() {
    const { port } = await mf.ready, site = `https://localhost:${port}`;
    // Chromium needs the document itself from loopback to permit a local WebSocket.
    const shell = readFileSync(new URL('dist/index.html', ui), 'utf8');
    await mf.setOptions(options(Number(port), { ...config.env, MOOT_URL: { type: 'text', value: site },
      TEST_SHELL: { type: 'text', value: shell } }));
    const server = (await mf.getDurableObjectNamespace('SERVER')).getByName('server');
    const post = async (who, path, input) => {
      const response = await mf.dispatchFetch(site + path, { method: 'POST', body: JSON.stringify(input),
        headers: { origin: site, cookie: `${session}=${value(who)}`, 'content-type': 'application/json' } });
      assert.equal(response.status, 200, path);
      return response.json();
    };
    await server.seed();
    await post('ana', '/api/v1/workspace.create', { address: 'harbour', name: 'Harbour' });
    await server.socketFixture('team');
    await post('ben', '/api/v1/invite.join', { url: `${site}/harbour/invite#not-a-real-invite` });

    const pin = await certificatePin(port);
    deadline.throwIfAborted();
    launch = chromium.launch({ args: [`--ignore-certificate-errors-spki-list=${pin}`,
      '--host-resolver-rules=MAP localhost 127.0.0.1, MAP * ~NOTFOUND'] });
    const browser = await launch;
    // route.fetch uses Playwright's own HTTPS client, not Chromium's certificate list.
    const context = await browser.newContext({ baseURL: site, ignoreHTTPSErrors: true, serviceWorkers: 'block', reducedMotion: 'reduce' });
    context.setDefaultTimeout(10_000);
    await context.addCookies([{ name: session, value: value('ana'), url: site, secure: true, httpOnly: true, sameSite: 'Lax' }]);
    const failures = [], calls = [];
    context.on('weberror', error => failures.push(error.error().name));
    context.on('request', request => {
      if (request.method() === 'POST') calls.push(new URL(request.url()).pathname);
    });
    context.on('response', response => {
      if (response.request().method() !== 'POST') return;
      const path = new URL(response.url()).pathname;
      // What the page says went wrong has only words of ours, and tells who reads this where to look.
      const said = path === '/api/v1/client.report' ? ` ${response.request().postData()}` : '';
      if (response.status() !== 200 || said) failures.push(`${path}: ${response.status()}${said}`);
    });
    // Only static assets come from Playwright. No operation succeeds without the public Worker.
    await context.route('**/*', route => {
      const request = route.request(), { origin, pathname } = new URL(request.url());
      if (origin === site) {
        if (request.method() === 'POST' && /^\/(?:harbour\/)?api\/v1\/[\w.]+$/.test(pathname)) return route.continue();
        if (request.method() === 'GET' && pathname === chat) return route.continue();
        if (request.method() === 'GET' && /^\/(assets\/[\w.-]+|theme\.js|favicon\.svg|manifest\.webmanifest)$/.test(pathname)) {
          return route.fulfill({ path: fileURLToPath(new URL(`dist${pathname}`, ui)) });
        }
      }
      failures.push('Unexpected request');
      return route.abort();
    });
    const writer = await tab(context, site), reader = await tab(context, site);
    await reader.load();
    await writer.load();
    await interrupted(writer, reader, post, calls);
    assert.deepEqual(failures, [`${api}message.send: 503`]);
  }
  try {
    const expired = once(deadline, 'abort').then(() => { throw new Error('Worker browser check timed out'); });
    await Promise.race([check(), expired]);
    console.log('PASS: Worker Chromium, two tabs, non-JSON failure, drafts, lost reply, nonce retry, reconnect and fresh boot');
  } finally {
    // Even a launch still in flight at the deadline must close its browser.
    try { await launch?.then(browser => browser.close(), () => {}); } finally { await mf.dispose(); }
  }
}

async function tab(context, site) {
  const page = await context.newPage(), streams = [], retries = [];
  let down = false;
  await page.routeWebSocket('**/*', socket => {
    const url = new URL(socket.url());
    assert.equal(url.origin + url.pathname, site.replace('https:', 'wss:') + api + 'events');
    if (down) {
      retries.push(performance.now());
      return socket.close({ code: 1001 });
    }
    const server = socket.connectToServer(), frames = [];
    streams.push({ since: url.searchParams.get('since'), frames, socket, server });
    server.onMessage(data => {
      frames.push(JSON.parse(data));
      socket.send(data);
    });
  });
  const latest = () => streams.at(-1);
  async function load() {
    const before = streams.length;
    const request = path => page.waitForResponse(site + path).then(response => response.json());
    const [boot, mine, list] = await Promise.all([request(api + 'client.boot'), request('/api/v1/account.show'),
      request(api + 'message.list'), page.goto(chat)]);
    assert.equal(mine.account.handle, 'ana');
    assert.equal(boot.me.user.handle, mine.account.handle);
    assert.equal(boot.workspace.address, 'harbour');
    await expect.poll(() => streams[before]?.frames.find(frame => frame.type === 'ping')?.seq).toBe(boot.seq);
    assert.equal(latest().since, String(boot.seq));
    await expect(box(page)).toBeVisible();
    return { boot, list };
  }
  async function disconnect() {
    down = true;
    const { socket, server } = latest();
    retries.push(performance.now());
    await Promise.all([socket.close({ code: 1001 }), server.close()]);
    await expect(page.getByText('Reconnecting…')).toBeVisible({ timeout: 10_000 });
    await expect.poll(() => retries.length).toBeGreaterThanOrEqual(3);
  }
  async function restore() {
    down = false;
    // Even the shortest random waits grow. The shared clock tests check the exact millisecond.
    for (let i = 1; i < retries.length; i++) {
      const elapsed = retries[i] - retries[i - 1];
      assert.ok(elapsed >= Math.min(500 * 2 ** (i - 1), 15_000) - 25, `Retry ${i} after only ${elapsed} ms`);
    }
    await page.evaluate(() => dispatchEvent(new Event('online')));
    await expect(page.locator('[data-slot=page-bar]')).toHaveCount(0);
  }
  // As in e2e/unread.spec.ts: Playwright otherwise gives every tab focus at once.
  const focus = here => page.evaluate(here => {
    document.hasFocus = () => here;
    window.dispatchEvent(new Event(here ? 'focus' : 'blur'));
  }, here);
  const row = name => page.getByRole('navigation').getByRole('link', { name, exact: true });
  return { page, latest, load, disconnect, restore, focus, row };
}

async function interrupted(writer, reader, post, calls) {
  const { page } = writer, attempts = [], text = 'Still there?', draft = 'A thought for later';
  const unsent = () => page.evaluate(() => JSON.parse(localStorage.getItem('moot.1.unsent') ?? '[]'));
  const failed = () => expect(message(page, text)).toContainText('Not sent.');
  const retry = () => message(page, text).getByRole('button', { name: 'Try again' }).click();
  let committed;
  const sendURL = new URL(api + 'message.send', page.url()).href;
  await page.route(sendURL, async route => {
    attempts.push(route.request().postDataJSON());
    if (attempts.length === 1) return route.fulfill({ status: 503, contentType: 'text/html', body: '<h1>Gateway unavailable</h1>' });
    if (attempts.length === 2) {
      const response = await route.fetch({ maxRedirects: 0 });
      assert.equal(response.status(), 200);
      committed = await response.json();
      return route.abort(); // after commit, before the tab has heard anything
    }
    return route.continue();
  });
  await send(page, text);
  await failed();
  const { nonce } = attempts[0];
  assert.ok(nonce);
  await box(page).fill(draft);
  const { boot, list } = await writer.load();
  assert.deepEqual(list.items, []);
  await expect(box(page)).toHaveValue(draft);
  await failed();
  await writer.disconnect();
  assert.equal(attempts.length, 1);
  await Promise.all([page.waitForEvent('requestfailed', request => request.url() === sendURL), retry()]);
  await failed();
  await expect(texts(reader.page)).toHaveText([text]);
  assert.equal(committed.nonce, nonce);
  assert.deepEqual((await unsent()).map(one => one.nonce), [nonce]);
  const reply = page.waitForResponse(sendURL);
  await retry();
  assert.deepEqual(await (await reply).json(), committed);
  await expect(page.getByText('Not sent.')).toHaveCount(0);
  await expect.poll(unsent).toEqual([]);

  await Promise.all([writer.focus(false), reader.focus(false)]);
  await post('ben', api + 'typing.start', { channel: 1 });
  await expect(reader.page.getByText(' is typing…')).toBeVisible();
  const next = await post('ben', api + 'message.send', { channel: 1, text: 'Yes.' });
  const both = [text, next.text];
  await expect(texts(reader.page)).toHaveText(both);
  await expect(texts(page)).toHaveText([text]);
  await writer.restore();
  await expect(texts(page)).toHaveText(both);
  await expect(box(page)).toHaveValue(draft);
  assert.equal(writer.latest().since, String(boot.seq));
  for (const tab of [reader, writer]) await expect(tab.row('general, unread')).toBeVisible();
  // Only the writer gets the mark_read response. The other tab must apply read.updated.
  await writer.focus(true);
  const read = tab => tab.latest().frames.findLast(frame => frame.type === 'read.updated')?.data.membership;
  for (const tab of [reader, writer]) {
    await expect.poll(() => read(tab)?.last_read_id).toBe(next.id);
    assert.equal(read(tab).unread_count, 0);
    await expect(tab.row('general')).toBeVisible();
  }
  assert.deepEqual(attempts, Array(3).fill(attempts[0]));
  for (const tab of [reader, writer]) {
    const created = tab.latest().frames.filter(frame => frame.type === 'message.created');
    assert.deepEqual(created.map(frame => frame.data.message.id), [committed.id, next.id]);
  }
  // Two starts and one explicit reload. Reconnecting neither reboots nor polls for the list.
  const count = path => calls.filter(call => call === path).length;
  assert.equal(count(api + 'client.boot'), 3);
  assert.equal(count(api + 'message.list'), 3);
  console.log(`Worker tabs before fresh boot: ${count('/api/v1/account.show')} account.show, ` +
    `${count(api + 'presence.set')} presence.set, ${count(api + 'channel.mark_read')} channel.mark_read`);
  const fresh = await reader.load();
  assert.deepEqual(fresh.list.items.map(item => item.id), [committed.id, next.id]);
  const membership = fresh.boot.channels.find(channel => channel.id === 1).me;
  assert.equal(membership.unread_count, 0);
  assert.deepEqual(membership, read(writer));
  await expect(reader.row('general')).toBeVisible();
  assert.equal(fresh.boot.seq, writer.latest().frames.findLast(frame => frame.seq != null).seq);
  await expect(texts(reader.page)).toHaveText(both);
  await expect(box(reader.page)).toHaveValue(draft);
  await expect(reader.page.getByText('Not sent.')).toHaveCount(0);
}
