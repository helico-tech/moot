// Two real passkey sessions on the default Worker. Only Miniflare can receive a post.
import assert from 'node:assert/strict';
import { createECDH, createPublicKey, randomBytes, verify } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { setTimeout as wait } from 'node:timers/promises';
import { Miniflare } from 'miniflare';
import { authenticator } from './check-authenticator.mjs';

const site = 'https://moot.example', setup = randomBytes(32).toString('base64url');
const text = value => ({ type: 'text', value });
const object = exportName => ({ type: 'durable-object', worker: 'push', exportName });
const modules = Object.fromEntries(['worker', 'push', 'memory', 'storage', 'r2', 'streams', 'presence'].map(name =>
  [`${name}.mjs`, { type: 'esm', contents: readFileSync(`../../crates/moot-cloudflare/${name}.mjs`, 'utf8') }]));
modules['moot_cloudflare.js'] = { type: 'esm', contents: readFileSync('default-push/moot_cloudflare.js', 'utf8') };
const wasm = readFileSync('default-push/moot_cloudflare_bg.wasm');
assert.ok(!WebAssembly.Module.exports(new WebAssembly.Module(wasm)).some(({ name }) => /^(check_|database_(seed|push_protocol))/.test(name)));
modules['moot_cloudflare_bg.wasm'] = { type: 'wasm', contents: wasm };
const config = {
  name: 'push', compatibilityDate: '2026-12-17', compatibilityFlags: ['global_fetch_strictly_public'],
  manifest: { mainModule: 'worker.mjs', modules },
  exports: Object.fromEntries(['Server', 'Workspace'].map(name => [name, { type: 'durable-object', storage: 'sqlite' }])),
  env: { MOOT_URL: text(site), MOOT_SETUP_KEY: text(setup), MOOT_LOG: text('debug'),
    VERSION: { type: 'json', value: { id: '00000000-0000-4000-8000-000000000001' } },
    SERVER: object('Server'), WORKSPACES: object('Workspace'), FILES: { type: 'r2' } },
};

const service = 'push.services.mozilla.com', host = `not-a-real-browser.${service}`;
const endpoint = `https://${host}/not-a-real-subscription`;
const phone = { endpoint, p256dh: createECDH('prime256v1').generateKeys().toString('base64url'), auth: randomBytes(16).toString('base64url') };
const logs = [], privateValues = [setup, host, 'not-a-real-', phone.p256dh, phone.auth, 'private-message'];
const release = new AbortController(), late = new AbortController();
let key, next, ignored, calls = 0, unexpected = 0;
const outboundService = { type: 'fetcher', async handler(request) {
  const status = next;
  next = undefined;
  const reject = () => { unexpected++; return new Response(null, { status: 403 }); };
  if (!status || request.url !== endpoint || request.method !== 'POST') return reject();
  try {
    const h = request.headers;
    for (const name of ['cookie', 'origin', 'x-not-a-real-header']) assert.ok(!h.has(name));
    assert.deepEqual(['content-encoding', 'ttl', 'urgency'].map(name => h.get(name)), ['aes128gcm', '43200', 'high']);
    const [, jwt, publicKey] = h.get('authorization').match(/^vapid t=([\w.-]+), k=([\w-]+)$/);
    privateValues.push(jwt);
    assert.equal(publicKey, key);
    const raw = Buffer.from(key, 'base64url');
    const verifier = createPublicKey({ format: 'jwk', key: { kty: 'EC', crv: 'P-256',
      x: raw.subarray(1, 33).toString('base64url'), y: raw.subarray(33).toString('base64url') } });
    const [header, payload, signature] = jwt.split('.');
    assert.ok(verify('sha256', Buffer.from(`${header}.${payload}`), { key: verifier, dsaEncoding: 'ieee-p1363' }, Buffer.from(signature, 'base64url')));
    const { aud, sub, exp } = JSON.parse(Buffer.from(payload, 'base64url'));
    assert.deepEqual([aud, sub], [`https://${host}`, site]);
    assert.ok(Math.abs(exp - Date.now() / 1000 - 43_200) < 5);
    const body = Buffer.from(await request.arrayBuffer());
    assert.ok(body.length > 100 && !body.includes('private-message') && !body.includes('@owner'));
  } catch { return reject(); }
  calls++;
  if (status === 307) return Response.redirect('https://redirect.invalid/never', 307);
  if (status === 'late') {
    await wait(5000, null, { signal: late.signal }).catch(() => {});
    return new Response(null, { status: 410 });
  }
  if (status === 'stall') {
    await wait(15_000, null, { signal: release.signal }).catch(() => {});
    return new Response(null, { status: 504 });
  }
  if (status === 201) {
    await wait(3500);
    return new Response(new ReadableStream({
      start(controller) { ignored = controller; controller.enqueue(new Uint8Array([1])); },
      cancel() { ignored = undefined; },
    }), { status });
  }
  return new Response(null, { status });
} };
const mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
  handleStructuredLogs: line => logs.push(line.message), workers: [{ config, dev: { outboundService } }] });
const owner = { origin: site }, member = { origin: site };
async function call(path, input = {}, who = owner, status = 200) {
  const url = site + '/' + path.replace(/([^/]+)$/, 'api/v1/$1');
  const response = await mf.dispatchFetch(url, { method: 'POST', headers: { 'content-type': 'application/json',
    'x-not-a-real-header': 'not-a-real-marker', ...who }, body: JSON.stringify(input) });
  assert.equal(response.status, status, `${path}: HTTP ${response.status}`);
  if (response.headers.has('set-cookie')) {
    who.cookie = response.headers.get('set-cookie').split(';')[0];
    if (who.cookie.split('=')[1]) privateValues.push(who.cookie.split('=')[1]);
  }
  return response.json();
}
const send = nonce => call('team/message.send', { channel: 'general', text: '@owner private-message', nonce }, member);
async function until(test, ms = 5000) {
  const end = performance.now() + ms;
  while (performance.now() < end) {
    assert.equal(unexpected, 0, 'Unexpected or malformed outbound request');
    if (await test()) return;
    await wait(100);
  }
  assert.fail('Timed out waiting for the default Worker');
}
try {
  const start = await call('setup.start', { token: setup, workspace_name: 'Local', workspace_address: 'team', name: 'Owner', handle: 'owner' });
  await call('setup.finish', authenticator(site)(start));
  const token = new URL((await call('team/invite.create')).url).hash.slice(1);
  const joining = await call('team/invite.start', { token, name: 'Sender', handle: 'sender' }, member);
  await call('team/invite.finish', authenticator(site)(joining), member);
  const manager = await call('team/token.create', { name: 'Local', may: 'manage' });
  const program = { authorization: `Bearer ${manager.secret}` };
  key = (await call('team/push.key')).key;
  const ask = (await call('team/push.subscribe', {}, program, 403)).error;
  assert.equal(ask.code, 'needs_person');
  const page = { secret: new URL(ask.open_url).hash.slice(1) };
  privateValues.push(manager.secret, token, key, page.secret, ask.question);
  const preview = await call('allow.show', page);
  assert.deepEqual([preview.operation, preview.prove, preview.asked_how], ['push.subscribe', null, 'http']);
  assert.equal((await call('allow.answer', { ...page, allow: true })).outcome, 'go');
  await call('team/push.keep', phone, program, 403);
  for (const invalid of [`http://${host}/`, `https://${host}.example/`, `https://${host}:8443/`, `https://name@${host}/`, 'https://127.0.0.1/']) {
    const refusal = await call('team/push.keep', { ...phone, endpoint: invalid }, owner, 400);
    assert.equal(refusal.error.field, 'endpoint');
  }
  await call('team/push.keep', { ...phone, ...page });
  assert.deepEqual(await call('team/push.subscribe', { question: ask.question }, program), {});
  await call('team/push.keep', { ...phone, ...page }, owner, 410);
  await call('team/push.keep', phone);
  const totals = async () => (await call('server.check')).pushes[0];
  assert.deepEqual(await totals(), { service, sent: 0, failed: 0, skipped: [], browsers: 1, last_sent_at: null });
  console.log('PASS: default Wasm, approved subscription, browser-only refresh, destination policy and one active browser');

  await call('team/presence.set', { state: 'active' });
  await send('active');
  await call('team/presence.set', { state: 'away' });
  next = 201;
  const first = await send('away');
  assert.equal((await send('away')).id, first.id);
  await until(() => calls === 1);
  const slow = performance.now();
  await until(async () => (await totals()).sent === 1, 6500);
  assert.ok(performance.now() - slow > 3000);
  next = 307;
  await send('redirect');
  await until(async () => (await totals()).failed === 1);
  next = 'stall';
  await send('timeout');
  await until(() => calls === 3);
  const began = performance.now();
  await until(async () => (await totals()).failed === 2, 13_000);
  const elapsed = Math.round(performance.now() - began);
  assert.ok(elapsed >= 9650 && elapsed < 13_000, `Timeout after ${elapsed} ms`);
  release.abort();
  const problems = (await call('server.list_problems')).items.filter(item => item.event === 'push.failed');
  assert.deepEqual(problems.map(p => [p.count, p.requests]), [[1, []], [1, []]]);
  assert.ok(problems.some(p => p.line.includes('307')) && problems.some(p => p.line.includes('timeout')));
  console.log(`PASS: signed encrypted post, presence and nonce, slow response, no redirect, timeout in ${elapsed} ms, one failure each`);

  next = 'late';
  await send('replaced');
  await until(() => calls === 4);
  await call('team/push.keep', phone);
  late.abort();
  // The replacement must still get the next post. Only its own 410 counts as a removal.
  for (const status of [410, 404]) {
    next = status;
    await send(`gone-${status}`);
    await until(async () => (await totals()).browsers === 0);
    await call('team/push.keep', phone);
  }
  const counted = await totals();
  assert.deepEqual([counted.sent, counted.failed, counted.skipped], [1, 2, [{ reason: 'gone', count: 2 }, { reason: 'looking', count: 1 }]]);
  await call('team/push.unsubscribe');
  await call('team/push.keep', phone, owner, 410);
  await send('off');
  await call('team/push.keep', { ...phone, auth: randomBytes(16).toString('base64url') });
  await call('auth.logout');
  await send('ended');
  await wait(500);
  assert.equal(calls, 6);
} finally { late.abort(); release.abort(); ignored?.close(); await mf.dispose(); }
assert.equal(unexpected, 0);
assert.ok(logs.filter(line => line.includes('push.failed')).length === 2);
assert.ok(logs.every(line => privateValues.every(value => !line.includes(value))), 'A private value reached the log');
console.log('PASS: 404/410 removal, opt-out, signed-out browser, no unplanned requests or private log values');
