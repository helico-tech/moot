// Run separately from target/check-worker. E7-02 with two real tabs and a wall-clock minute.
import { isolated } from './check-outbound.mjs';
import assert from 'node:assert/strict';
import { on } from 'node:events';
import { readFileSync, readdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { setTimeout as wait } from 'node:timers/promises';
import { Miniflare } from 'miniflare';
import { certificatePin } from './check-reconnect.mjs';

const ui = '../../crates/moot-web/ui';
const { chromium, expect } = createRequire(new URL(`${ui}/package.json`, import.meta.url))('@playwright/test');
const assets = {};
for (const file of ['index.html', 'theme.js', ...readdirSync(`${ui}/dist/assets`).map(name => `assets/${name}`)]) {
  const type = { html: 'text/html', js: 'text/javascript', css: 'text/css', woff2: 'font/woff2' }[file.split('.').at(-1)];
  if (type) assets['/' + file] = [type, readFileSync(`${ui}/dist/${file}`, 'base64')];
}

// Seed through Fetch: a retained Miniflare object stub can prevent sleep. Only the test
// serves dist. Count at the receiving objects, without probing them during the minute.
const fixture = `
  import worker from './worker.mjs';
  import { CheckServer, CheckWorkspace } from './check-routing-objects.mjs';
  const assets = ${JSON.stringify(assets)};
  export default { async fetch(request, env, ctx) {
    const path = new URL(request.url).pathname;
    if (path === '/seed' || path === '/team') {
      await env.SERVER.getByName('server').socketFixture(path.slice(1));
      return Response.json(true);
    }
    if (path.includes('/api/')) return worker.fetch(request, env, ctx);
    const file = assets[request.headers.get('sec-fetch-dest') === 'document' ? '/index.html' : path];
    return file ? new Response(Uint8Array.fromBase64(file[1]), { headers: { 'content-type': file[0] } }) : new Response(null, { status: 404 });
  } };
  const hit = name => console.log('probe ' + name);
  export class Server extends CheckServer {
    constructor(...args) {
      super(...args);
      hit('Server.start');
      const ping = this.db.ping.bind(this.db);
      this.db.ping = seq => { hit('ping'); return ping(seq); };
    }
    request(message, ...rest) { hit('Server.' + JSON.parse(message).op); return super.request(message, ...rest); }
    fetch(request) { hit('Server.upgrade'); return super.fetch(request); }
    async alarm() { hit('Server.alarm'); await super.alarm(); hit('Server.end'); }
  }
  export class Workspace extends CheckWorkspace {
    constructor(...args) { super(...args); hit('Workspace.start'); }
    alarm() { hit('Workspace.alarm'); return super.alarm(); }
    receive(message, ...rest) {
      const [key, command] = JSON.parse(message);
      hit('W' + key.id + '.' + (typeof command === 'string' ? command : Object.keys(command)[0]));
      return super.receive(message, ...rest);
    }
  }`;
const modules = {
  'probe.mjs': { type: 'esm', contents: fixture },
  'moot_cloudflare_bg.wasm': { type: 'wasm', contents: readFileSync('moot_cloudflare_bg.wasm') },
};
for (const file of ['worker.mjs', 'memory.mjs', 'presence.mjs', 'push.mjs', 'r2.mjs', 'streams.mjs', 'storage.mjs',
  'moot_cloudflare.js', 'check-provider.mjs', 'check-routing-objects.mjs']) {
  modules[file] = { type: 'esm', contents: readFileSync(file, 'utf8') };
}
const trace = [];
const bind = exportName => ({ type: 'durable-object', worker: 'polling', exportName });
const storage = { type: 'durable-object', storage: 'sqlite' };
const options = port => ({ host: '127.0.0.1', https: true, port, cf: false, enableDevRegistry: false,
  handleStructuredLogs: ({ message }) => { if (message.startsWith('probe ')) trace.push(message.slice(6)); },
  workers: [isolated({ config: { name: 'polling', compatibilityDate: '2026-12-17', manifest: { mainModule: 'probe.mjs', modules },
    exports: { Server: storage, Workspace: storage }, env: { MOOT_URL: { type: 'text', value: `https://localhost:${port}` },
      SERVER: bind('Server'), WORKSPACES: bind('Workspace'), FILES: { type: 'r2' } } } })] });

// Playwright normally gives every page focus. Use Chromium's own tab selection, not
// an override of document.hidden or a frozen page that cannot run the interval.
async function tab(cd, browserContextId, url) {
  const { targetId } = await cd.send('Target.createTarget', { browserContextId, url });
  const { sessionId } = await cd.send('Target.attachToTarget', { targetId });
  let next = 0;
  async function send(method, params) {
    const id = ++next, message = JSON.stringify({ id, method, params });
    const replies = on(cd, 'Target.receivedMessageFromTarget', { signal: AbortSignal.timeout(10_000) });
    await cd.send('Target.sendMessageToTarget', { sessionId, message });
    for await (const [event] of replies) {
      if (event.sessionId !== sessionId) continue;
      const reply = JSON.parse(event.message);
      if (reply.id !== id) continue;
      assert.ifError(reply.error);
      return reply.result;
    }
  }
  async function read(expression) {
    const { result, exceptionDetails } = await send('Runtime.evaluate', { expression, returnByValue: true });
    assert.ifError(exceptionDetails);
    return result.value;
  }
  const count = () => read(`performance.getEntriesByName(location.origin + '/api/v1/account.show').length`);
  const show = () => cd.send('Target.activateTarget', { targetId });
  const visibility = () => read('document.visibilityState');
  const title = name => expect.poll(() => read('document.title')).toBe(`#general · ${name}`);
  const news = yes => expect.poll(() => read(`document.querySelector('nav button')?.getAttribute('aria-label')`))
    .toBe(yes ? 'Harbour, something new in another workspace' : null);
  await title('Harbour');
  return { read, send, count, show, visibility, title, news };
}

const mf = new Miniflare(options(0));
let browser;
try {
  const { port } = await mf.ready, site = `https://localhost:${port}`;
  await mf.setOptions(options(Number(port)));
  const session = '__Host-moot_session', value = who => `not-a-real-session-${who}`;
  const post = async (path, body = {}, who = 'ana') => {
    const response = await mf.dispatchFetch(site + path, { method: 'POST', body: JSON.stringify(body),
      headers: { origin: site, cookie: `${session}=${value(who)}`, 'content-type': 'application/json' } });
    assert.equal(response.status, 200, path);
    return response.json();
  };
  await post('/seed');
  for (const name of ['Other', 'Harbour']) await post('/api/v1/workspace.create', { name, address: name.toLowerCase() });
  await post('/team');
  await post('/api/v1/invite.join', { url: site + '/other/invite#not-a-real-invite' }, 'ben');
  const ask = text => post('/other/api/v1/message.send', { channel: 1, text }, 'ben');
  const fresh = async (count, mentions) => {
    const { workspaces } = await post('/api/v1/account.show');
    const { channels } = await post('/other/api/v1/client.boot');
    const { unread, mention_count } = workspaces.find(w => w.address === 'other');
    const { me } = channels.find(c => c.id === 1);
    assert.deepEqual([unread, mention_count, me.unread_count, me.mention_count], [count > 0, mentions, count, mentions]);
  };
  browser = await chromium.launch({ channel: 'chromium', args: [`--ignore-certificate-errors-spki-list=${await certificatePin(port)}`,
    '--host-resolver-rules=MAP localhost 127.0.0.1, MAP * ~NOTFOUND'] });
  const cd = await browser.newBrowserCDPSession();
  const { browserContextId } = await cd.send('Target.createBrowserContext');
  await cd.send('Storage.setCookies', { browserContextId, cookies: [{ name: session, value: value('ana'), url: site, secure: true, httpOnly: true }] });
  const open = () => tab(cd, browserContextId, site + '/harbour/c/1');
  const back = await open(), front = await open();
  const entries = name => trace.filter(entry => entry === name).length;
  await expect.poll(() => entries('Server.upgrade')).toBe(2);
  await fresh(0, 0);
  await ask('Anyone here?');
  await wait(1000); // settle initial connections and their presence changes
  for (const page of [back, front]) {
    assert.equal(await page.count(), 1);
    await page.news(false);
    await page.read(`window.changes = 0; document.addEventListener('visibilitychange', () => changes++)`);
  }
  const visibility = async () => assert.deepEqual([await back.visibility(), await front.visibility()], ['hidden', 'visible']);
  await visibility();
  trace.length = 0;
  await wait(61_000);
  console.log('61 s after startup:', trace.join(' '));
  await visibility();
  for (const page of [back, front]) assert.equal(await page.read('changes'), 0);
  assert.deepEqual([await back.count(), await front.count()], [1, 2]);
  for (const entry of ['Server.account.show', 'W1.Mine', 'W2.Mine']) assert.equal(entries(entry), 1);
  assert.equal(entries('Server.upgrade'), 0);
  assert.ok(entries('Server.alarm') && entries('W2.Listen') && entries('ping'));
  await back.news(false);
  await front.news(true);
  await front.title('Harbour');
  await fresh(1, 0);

  const refreshed = async (page, action) => {
    const n = await page.count();
    await action();
    await expect.poll(page.count).toBe(n + 1);
  };
  const click = async selector => {
    const pos = await front.read(`(() => {
      const { x, y, width, height } = document.querySelector('${selector}').getBoundingClientRect();
      return { x: x + width / 2, y: y + height / 2 };
    })()`);
    for (const type of ['mousePressed', 'mouseReleased']) await front.send('Input.dispatchMouseEvent', { type, ...pos, button: 'left', clickCount: 1 });
  };
  const item = '[role=menuitem][href="/other"]';
  const menu = async (label, pills) => {
    await refreshed(front, () => click('nav button'));
    await expect.poll(() => front.read(`document.querySelector('${item} .sr-only')?.textContent`)).toBe(label);
    assert.equal(await front.read(`document.querySelectorAll('${item} [data-slot=count-pill]').length`), pills);
  };
  await menu('Other, unread', 0);
  for (const type of ['keyDown', 'keyUp']) await front.send('Input.dispatchKeyEvent', { type, key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
  await expect.poll(() => front.read(`document.querySelector('[role=menu]') === null`)).toBe(true);
  await ask('@ana, are you?');
  await menu('Other, 1 new for you', 1);
  await fresh(2, 1);
  await click(item);
  await front.title('Other');
  await expect.poll(() => front.read(`performance.getEntriesByName(location.origin + '/other/api/v1/channel.mark_read').length`)).toBe(1);
  await fresh(0, 0);
  await refreshed(front, () => click('nav button'));
  await click('[role=menuitem][href="/harbour"]');
  await front.title('Harbour');
  await front.news(false);
  await ask('Good.');
  await refreshed(back, back.show);
  await back.news(true);
  await fresh(1, 0);
  await post('/other/api/v1/channel.mark_read', { channel: 1 });
  await refreshed(front, front.show);
  await refreshed(back, back.show);
  await back.news(false);
  await fresh(0, 0);
  console.log('PASS: 1 visible poll, 0 hidden; menu, read and return matched fresh account.show and client.boot');
} finally {
  try { await browser?.close(); } finally { await mf.dispose(); }
}
