// A compressed day of one workload from docs/design/testing.md, "Cloudflare checks", with made-up people.
// By default on a workerd of its own. A hosted address needs both limits. Writes a dated report.
import { execFileSync } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import { once } from 'node:events';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { connect, setDefaultCACertificates } from 'node:tls';
import { parseArgs } from 'node:util';
import { authenticator } from './check-authenticator.mjs';
import { isolated } from './check-outbound.mjs';

const root = resolve(import.meta.dirname, '..'), out = join(root, 'target/cloudflare-bench');
const dist = join(root, 'crates/moot-web/ui/dist'), wasm = join(root, 'target/check-worker/default/moot_cloudflare_bg.wasm');

// The table in testing.md.
const workloads = {
  personal: { members: 3, messages: 100, channels: 5, uploads: 5, hours: 8, workspaces: 1 },
  small: { members: 20, messages: 1000, channels: 20, uploads: 50, hours: 8, workspaces: 2 },
  busy: { members: 50, messages: 5000, channels: 50, uploads: 250, hours: 10, workspaces: 5 },
};
// What that table does not say. Every one of these is in the report.
const habits = { days: 30, history: 100, pages: 3, reconnects: 10, visits: 20, searches: 3, adminMinutes: 60, downloads: 3, readers: 4 };
const assumptions = ({ members, hours, workspaces }) => [
  `${habits.days} active days a month. Everybody is in all ${workspaces} workspace(s) and works in one of them.`,
  `Every member has one visible tab, in use for all ${hours} hours: one account.show and one presence.set a minute. That is an upper bound.`,
  `${Math.floor(members / 2)} of them also have a background tab, in the next workspace. Sockets open at different moments, spread over one heartbeat.`,
  `Of 20 messages 4 are in a thread and 3 are direct. Two typing signs before each message outside a thread, up to ${habits.readers} people mark it read at once, 3 of 10 get a reaction.`,
  `A member a day: ${habits.pages} page loads without a browser cache, ${habits.reconnects} reconnects, ${habits.visits} channels opened, ${habits.searches} searches.`,
  `Uploads: 3 of 4 are 200 KB, the others 1 MB. Each goes out with a message and is downloaded ${habits.downloads} times.`,
  `One administrator keeps the health page open for ${habits.adminMinutes} minutes a day: server.check and server.list_problems each minute.`,
  'The messages go out in one burst and share alarms that a real day would not, so this estimate is low. With 20 personal messages 4 seconds apart the message step took 10% more object requests and 24% more rows written.',
  `Starting history: ${habits.history} messages. A longer history can read more rows. No webhooks, bots, MCP, push notices or login provider.`,
];
const size = i => (i % 4 === 3 ? 1_000_000 : 200_000);
// Included amounts and prices: docs/references/worker-billing.md, 30 December 2026. `unit` is what one price buys; the last says that a part of it counts as a whole.
const meters = [
  ['Worker requests', 'worker', 10e6, 1e6, 0.30], ['Object requests, with alarms', 'objects', 1e6, 1e6, 0.15, true],
  ['Rows read', 'reads', 25e9, 1e6, 0.001], ['Rows written', 'writes', 50e6, 1e6, 1],
  ['R2 Class A', 'classA', 1e6, 1e6, 4.5, true], ['R2 Class B', 'classB', 10e6, 1e6, 0.36, true],
];

const usage = `Usage: cloudflare-bench.mjs personal | small | busy [--plan]
  --hosted URL            a fresh, disposable deployment instead of a local workerd. Also needs:
  --setup-key-file PATH   its setup key
  --max-requests N        stop before one more request than this
  --max-minutes N         stop after this long
  --plan                  say how many requests a run sends, and send none`;
function options() {
  const refuse = text => { console.error(`${text}\n${usage}`); process.exit(2); };
  let parsed;
  const string = { type: 'string' };
  try {
    parsed = parseArgs({ allowPositionals: true, options: { hosted: string, 'setup-key-file': string,
      'max-requests': string, 'max-minutes': string, plan: { type: 'boolean' } } });
  } catch (error) { refuse(error.message); }
  const { values, positionals: [name, ...rest] } = parsed;
  if (!Object.hasOwn(workloads, name ?? '') || rest.length) refuse('Name one workload.');
  const limit = flag => {
    if (values[flag] === undefined) return values.hosted === undefined || values.plan ? Infinity : refuse(`A hosted run needs --${flag}.`);
    return /^[1-9]\d{0,6}$/.test(values[flag]) ? Number(values[flag]) : refuse(`--${flag} is a whole number above zero.`);
  };
  const made = { name, plan: values.plan, maxRequests: limit('max-requests'), maxMinutes: limit('max-minutes') };
  if (made.maxMinutes !== Infinity && made.maxMinutes > 1440) refuse('--max-minutes is at most 1440.');
  if (values.hosted !== undefined && !values.plan) {
    const url = URL.parse(values.hosted);
    if (url?.protocol !== 'https:' || url.href !== `${url.origin}/`) refuse('--hosted is an https address without a path.');
    made.hosted = url.origin;
    try { made.key = readFileSync(values['setup-key-file'] ?? '', 'utf8').trim(); } catch { refuse('A hosted run needs --setup-key-file.'); }
  }
  return made;
}

const { name, plan, maxRequests, maxMinutes, hosted, key } = options();
const w = workloads[name], n = w.members;
const home = i => i % w.workspaces;
const mates = i => Array.from({ length: n }, (_, m) => m).filter(m => home(m) === home(i));
const perHome = w.channels / w.workspaces;
const second = Math.floor(n / 2);
const shape = i => {
  const thread = i % 5 === 0, dm = [3, 9, 17].includes(i % 20);
  return { thread, dm, typing: thread ? 0 : 2, marks: dm ? 1 : Math.min(habits.readers, mates(i % n).length - 1), react: i % 10 > 6 };
};
const pageFiles = html => [...html.matchAll(/(?:src|href)="(\/[^"]+)"/g)].map(match => match[1]);
const sum = (count, of) => Array.from({ length: count }, (_, i) => of(i)).reduce((a, b) => a + b, 0);
const part = (day, most) => Math.min(day, most);

// What a day has of each thing, how many of them this run does, how many requests each takes, and how.
const steps = {
  message: { day: w.messages, take: part(w.messages, 200), requests: i => 1 + shape(i).typing + shape(i).marks + shape(i).react, run: message },
  'page load': { day: n * habits.pages, take: part(n * habits.pages, 10), requests: () => 1 + files.length + 4, run: load },
  reconnect: { day: n * habits.reconnects, take: part(n * habits.reconnects, 20), requests: () => 2, run: reconnect },
  'channel opened': { day: n * habits.visits, take: part(n * habits.visits, 40), requests: () => 2, run: visit },
  search: { day: n * habits.searches, take: part(n * habits.searches, 20), requests: () => 1, run: search },
  upload: { day: w.uploads, take: part(w.uploads, 12), requests: () => 2 + habits.downloads, run: upload },
  'minute of a member': { day: n * w.hours * 60, take: 2 * n, requests: () => 2, run: minute },
  'minute of the administrator': { day: habits.adminMinutes, take: 5, requests: () => 2, run: health },
};
let files = existsSync(`${dist}/index.html`) ? pageFiles(readFileSync(`${dist}/index.html`, 'utf8')) : [];
const planned = 2 + (w.workspaces - 1) + w.workspaces // the owner, the workspaces and their invites
  + (n - 1) * (2 + w.workspaces - 1) + w.workspaces * (perHome - 1) + (n - 1) * (perHome - 1) // people and channels
  + n + n + habits.history + 3 * n + 2 * second // ids, direct channels, history and sockets
  + Object.values(steps).reduce((all, { take, requests }) => all + sum(take, requests), 0);
console.log(`${name}: about ${planned} requests to the Worker.`);
if (plan) process.exit();
if (!files.length) console.log('Without a built web app this leaves out the files of each page load.');
if (planned > maxRequests) {
  console.error(`That is more than --max-requests ${maxRequests}. Nothing was sent.`);
  process.exit(2);
}

const stop = new AbortController();
const { signal } = stop;
const client = { worker: 0, created: 0, frames: 0 };
const wait = ms => sleep(ms, null, { signal });
/** Every request and every socket goes through here first. */
function spend() {
  if (client.worker >= maxRequests) stop.abort(Error(`the limit of ${maxRequests} requests`));
  signal.throwIfAborted();
  client.worker++;
}

// Stay under the limits of moot itself, or the run measures refusals.
const buckets = new Map();
async function pace(id, room, every) {
  const now = Date.now(), full = Math.max(buckets.get(id) ?? 0, now - room * every) + every;
  buckets.set(id, full);
  if (full > now) await wait(full - now);
}

let site, refused = 0;
async function ask(who, path, init, again = 3) {
  spend();
  const response = await fetch(site + path, { redirect: 'manual', signal, ...init,
    headers: { origin: site, ...(who?.cookie && { cookie: who.cookie }), ...init?.headers } });
  const cookie = response.headers.get('set-cookie');
  if (who && cookie) who.cookie = cookie.split(';')[0];
  const body = Buffer.from(await response.arrayBuffer());
  if (response.status === 429 && again) {
    refused++;
    await wait(1000 * (Number(response.headers.get('retry-after')) || 1));
    return ask(who, path, init, again - 1);
  }
  // Only our own words: an error of a host can have an address in it.
  if (response.status !== 200) throw Error(`${path.replace(/\/files\/.*|\?.*/, '')} answered ${response.status}`);
  return body;
}
const call = async (who, op, input = {}) => JSON.parse(await ask(who, '/' + op.replace(/([^/]+)$/, 'api/v1/$1'),
  { method: 'POST', body: JSON.stringify(input), headers: { 'content-type': 'application/json' } }));
async function each(count, work, width = 4) {
  let next = 0;
  await Promise.all(Array.from({ length: width }, async () => { while (next < count) await work(next++); }));
}

// People and their sockets.
const people = [], sockets = new Set(), ended = new WeakSet(), team = [], waiting = new Map(), times = [];
let missed = 0, lost = 0, version;
const hangUp = ws => { ended.add(ws); ws.close(); };
async function open(who, workspace) {
  spend();
  const ws = new WebSocket(`${site.replace('https', 'wss')}/${team[workspace].address}/api/v1/events?since=${who.seq[workspace]}`,
    { headers: { origin: site, cookie: who.cookie } });
  sockets.add(ws);
  const { promise, resolve: ready, reject } = Promise.withResolvers();
  ws.onmessage = ({ data }) => {
    const now = performance.now(), event = JSON.parse(data);
    client.frames++;
    if (event.seq) who.seq[workspace] = event.seq;
    if (event.type === 'ping') ready();
    if (event.type !== 'message.created') return;
    client.created++;
    waiting.get(event.data.message.text)?.(ws, now);
  };
  ws.onclose = () => {
    sockets.delete(ws);
    if (!ended.has(ws)) lost++;
    reject(Error('A socket closed'));
  };
  await Promise.race([promise, sleep(20_000, null, { signal }).then(() => { throw Error('A socket did not open'); })]);
  return ws;
}
async function front(who) {
  const ws = await open(who, who.home);
  if (who.front) hangUp(who.front); // after the wait: two reconnects of one person at once must not leave a socket behind
  who.front = ws;
  await call(who, `${team[who.home].address}/presence.set`, { state: 'active' });
}

let words = 0;
/** Sends, and waits until each of `readers` has it on their visible tab. */
async function send(who, readers, input) {
  await pace(`messages ${who.at}`, 25, 1000);
  const text = `Message ${++words} of the trial: shall we take the boats out of the harbour before the weekend?`;
  const open = new Set(readers.map(m => people[m].front)), done = Promise.withResolvers(), began = performance.now();
  waiting.set(text, (ws, now) => {
    if (!open.delete(ws)) return;
    times.push(now - began);
    if (!open.size) done.resolve();
  });
  const sent = await call(who, `${team[who.home].address}/message.send`, { text, ...input });
  if (open.size) await Promise.race([done.promise, wait(10_000)]);
  missed += open.size;
  waiting.delete(text);
  return sent;
}

async function message(i) {
  const who = people[i % n], { address, channels, roots } = team[who.home], { thread, dm, typing, marks, react } = shape(i);
  const all = mates(who.at), others = [...all, ...all].slice(all.indexOf(who.at) + 1).slice(0, all.length - 1);
  const channel = dm ? who.dm : channels[i % channels.length], root = roots[i % roots.length];
  const input = thread ? { channel: root.channel_id, thread_id: root.id } : { channel };
  for (let t = 0; t < typing; t++) await call(who, `${address}/typing.start`, { channel });
  const sent = await send(who, dm ? others.slice(0, 1) : others, input);
  await Promise.all(others.slice(0, marks).map(m => call(people[m], `${address}/channel.mark_read`, { channel: input.channel, message_id: sent.id })));
  if (react) await call(people[others[0]], `${address}/message.react`, { message_id: sent.id, emoji: '👍' });
}
async function load(i) {
  const who = people[i % n], { address, channels } = team[who.home];
  const html = await ask(who, `/${address}/c/${channels[0]}`, { headers: { accept: 'text/html', 'sec-fetch-mode': 'navigate', 'sec-fetch-dest': 'document' } });
  files = pageFiles(html.toString());
  await Promise.all(files.map(file => ask(who, file)));
  const [boot] = await Promise.all([call(who, `${address}/client.boot`), call(who, 'account.show')]);
  who.seq[who.home] = boot.seq;
  await front(who);
}
async function reconnect(i) { await front(people[i % n]); }
async function visit(i) {
  const who = people[i % n], { address, channels } = team[who.home], channel = channels[i % channels.length];
  const { items } = await call(who, `${address}/message.list`, { channel, limit: 50 });
  await call(who, `${address}/channel.mark_read`, { channel, message_id: items.at(-1)?.id });
}
async function search(i) {
  const who = people[i % n];
  await pace(`searches ${who.at}`, 15, 500);
  if (!(await call(who, `${team[who.home].address}/message.search`, { query: 'harbour' })).items.length) throw Error('The search found nothing');
}
async function upload(i) {
  const who = people[i % n], { address, channels } = team[who.home], others = mates(who.at).filter(m => m !== who.at);
  const file = JSON.parse(await ask(who, `/${address}/api/v1/files?name=plan-${i}.bin`, { method: 'POST', body: randomBytes(size(i)),
    headers: { 'content-type': 'application/octet-stream' } }));
  await send(who, others, { channel: channels[i % channels.length], file_ids: [file.id] });
  const { pathname, search } = new URL(file.url, site);
  for (let d = 0; d < habits.downloads; d++) {
    if ((await ask(people[others[d % others.length]], pathname + search)).length !== size(i)) throw Error('A download was not whole');
  }
}
async function minute(i) {
  const who = people[i % n];
  await call(who, 'account.show');
  await call(who, `${team[who.home].address}/presence.set`, { state: 'active' });
}
async function health() {
  await call(people[0], 'server.check');
  await call(people[0], 'server.list_problems', { limit: 5 });
}

async function setup(token) {
  const links = () => pace('links', 100, 1000);
  const member = at => people[at] = { at, home: home(at), seq: {} };
  const owner = member(0);
  const prove = authenticator(site);
  await call(owner, 'setup.finish', prove(await call(owner, 'setup.start',
    { token, workspace_name: 'Trial 1', workspace_address: 'trial-1', name: 'Member 1', handle: 'member-1' })));
  for (let t = 0; t < w.workspaces; t++) {
    const address = `trial-${t + 1}`;
    if (t) await call(owner, 'workspace.create', { name: `Trial ${t + 1}`, address });
    const { url } = await call(owner, `${address}/invite.create`, { max_uses: 100 });
    team.push({ address, url, channels: [], roots: [] });
  }
  await each(n - 1, async i => {
    const who = member(i + 1), name = `Member ${i + 2}`, prove = authenticator(site);
    await links();
    const asked = await call(who, 'trial-1/invite.start', { token: team[0].url.split('#')[1], name, handle: `member-${i + 2}` });
    await links();
    await call(who, 'trial-1/invite.finish', prove(asked));
    for (const { url } of team.slice(1)) { await links(); await call(who, 'invite.join', { url }); }
  });
  for (const { address, channels } of team) {
    for (let c = 1; c < perHome; c++) channels.push((await call(owner, `${address}/channel.create`, { name: `plans-${c}` })).id);
  }
  await each(n, async i => {
    const who = people[i], { address, channels } = team[who.home], own = [...channels];
    const boot = await call(who, `${address}/client.boot`);
    who.user = boot.me.user.id;
    version = boot.version;
    if (i < w.workspaces) channels.unshift(boot.channels.find(c => c.kind === 'public' && !own.includes(c.id)).id);
    if (i) for (const channel of own.filter(id => id !== channels[0])) await call(who, `${address}/channel.join`, { channel });
  }, 1);
  await each(n, async i => {
    const all = mates(i), other = people[all[(all.indexOf(i) + 1) % all.length]];
    people[i].dm = (await call(people[i], `${team[home(i)].address}/dm.open`, { users: [other.user] })).id;
  });
  await each(habits.history, async i => {
    const { channels, roots } = team[home(i % n)];
    const sent = await send(people[i % n], [], { channel: channels[i % channels.length] });
    if (roots.length < 5) roots.push(sent);
  });
  // A heartbeat is 15 seconds from the opening of its own socket, so the moments matter for the cost.
  const gap = 15_000 / (n + second);
  await each(n + second, async i => {
    await wait(gap * i);
    const who = people[i % n], workspace = i < n ? who.home : (who.home + 1) % w.workspaces;
    who.seq[workspace] = (await call(who, `${team[workspace].address}/client.boot`)).seq;
    if (i < n) await front(who); else await open(who, workspace);
  }, n + second);
}

// The local Worker: the default build behind a wrapper that only counts.
const probe = `
  import worker, { Server as S, Workspace as W } from './worker.mjs';
  const seen = { worker: 0, server: 0, workspace: 0, alarms: 0, reads: 0, writes: 0, classA: 0, classB: 0 };
  const sizes = new Map(), patched = new Set();
  // Key-value calls and setting an alarm are billed as rows too.
  function patch(object, prices) {
    const proto = Object.getPrototypeOf(object);
    if (patched.has(proto)) return;
    patched.add(proto);
    for (const [name, meter] of Object.entries(prices)) {
      const own = proto[name];
      proto[name] = function (first, ...rest) { seen[meter] += Array.isArray(first) ? first.length : 1; return own.call(this, first, ...rest); };
    }
  }
  const keys = { get: 'reads', put: 'writes', delete: 'writes' }, slow = { ...keys, getAlarm: 'reads', setAlarm: 'writes', deleteAlarm: 'writes' };
  function measured(ctx) {
    const { storage } = ctx, { sql } = storage, proto = Object.getPrototypeOf(sql);
    patch(storage, slow);
    patch(storage.kv, keys);
    if (!patched.has(proto)) {
      patched.add(proto);
      const exec = proto.exec;
      proto.exec = function (...args) {
        const cursor = exec.apply(this, args);
        return { raw: () => {
          const rows = [...cursor.raw()];
          seen.reads += cursor.rowsRead; seen.writes += cursor.rowsWritten;
          return rows;
        } };
      };
      const transaction = Object.getPrototypeOf(storage).transaction;
      Object.getPrototypeOf(storage).transaction = function (work) {
        return transaction.call(this, tx => { patch(tx, slow); return work(tx); });
      };
    }
    return ctx;
  }
  const size = object => sizes.set(object.ctx.id.toString(), object.ctx.storage.sql.databaseSize);
  // Count calls where they leave, once each: a method that an object calls on itself costs nothing.
  const stub = (object, meter) => new Proxy(object, { get(target, name) {
    const value = target[name];
    return typeof value !== 'function' ? value : (...args) => { seen[meter]++; return target[name](...args); };
  } });
  const space = (bindings, meter) => new Proxy(bindings, { get(target, name) {
    return name === 'getByName' ? id => stub(target.getByName(id), meter) : target[name].bind(target);
  } });
  const classes = { put: 'classA', list: 'classA', createMultipartUpload: 'classA', uploadPart: 'classA', complete: 'classA', get: 'classB', head: 'classB' };
  const bucket = object => new Proxy(object, { get(target, name) {
    const value = target[name];
    if (typeof value !== 'function') return value;
    return (...args) => {
      if (classes[name]) seen[classes[name]]++;
      const answer = target[name](...args);
      return name === 'createMultipartUpload' ? answer.then(bucket) : name === 'resumeMultipartUpload' ? bucket(answer) : answer;
    };
  } });
  const counted = env => ({ ...env, SERVER: space(env.SERVER, 'server'), WORKSPACES: space(env.WORKSPACES, 'workspace'), FILES: bucket(env.FILES) });
  export default { fetch(request, env, ctx) {
    if (new URL(request.url).pathname === '/_seen') return Response.json({ ...seen, bytes: [...sizes.values()].reduce((a, b) => a + b, 0) });
    seen.worker++;
    return worker.fetch(request, counted(env), ctx);
  } };
  const object = Base => class extends Base {
    constructor(ctx, env) { super(measured(ctx), counted(env)); size(this); }
    async alarm(...args) { seen.alarms++; try { return await super.alarm(...args); } finally { size(this); } }
  };
  export class Server extends object(S) {}
  export class Workspace extends object(W) {
    async receive(...args) { try { return await super.receive(...args); } finally { size(this); } }
  }`;

async function local(dir, token) {
  delete process.env.MINIFLARE_WORKERD_PATH;
  const { Miniflare } = createRequire(join(root, 'target/check-worker/bench.js'))('miniflare');
  const free = createServer().listen(0, '127.0.0.1');
  await once(free, 'listening');
  const { port } = free.address();
  free.close();
  await once(free, 'close');
  site = `https://localhost:${port}`;
  const text = value => ({ type: 'text', value }), esm = contents => ({ type: 'esm', contents });
  const build = join(root, 'target/check-worker/default'), object = exportName => ({ type: 'durable-object', worker: 'bench', exportName });
  const modules = Object.fromEntries(['worker', 'push', 'memory', 'storage', 'r2', 'streams', 'presence'].map(file =>
    [`${file}.mjs`, esm(readFileSync(join(root, `crates/moot-cloudflare/${file}.mjs`), 'utf8'))]));
  modules['moot_cloudflare.js'] = esm(readFileSync(`${build}/moot_cloudflare.js`, 'utf8'));
  modules['moot_cloudflare_bg.wasm'] = { type: 'wasm', contents: readFileSync(wasm) };
  modules['probe.mjs'] = esm(probe);
  const storage = { type: 'durable-object', storage: 'sqlite' };
  const mf = new Miniflare({ host: '127.0.0.1', https: true, port, cf: false, enableDevRegistry: false, resourcePersistencePath: dir,
    handleStructuredLogs: () => {}, workers: [isolated({ config: { name: 'bench', compatibilityDate: '2026-12-17',
      compatibilityFlags: ['global_fetch_strictly_public'], manifest: { mainModule: 'probe.mjs', modules },
      assets: { directory: dist, hasUserWorker: true, runWorkerFirst: true, htmlHandling: 'none' },
      exports: { Server: storage, Workspace: storage },
      env: { MOOT_URL: text(site), MOOT_SETUP_KEY: text(token), SERVER: object('Server'), WORKSPACES: object('Workspace'),
        FILES: { type: 'r2' }, ASSETS: { type: 'assets' }, VERSION: { type: 'json', value: { id: '00000000-0000-4000-8000-000000000001' } } } } })] });
  await mf.ready;
  // Trust this one certificate, and no other that signs itself.
  const socket = connect({ host: '127.0.0.1', port, rejectUnauthorized: false });
  await once(socket, 'secureConnect');
  setDefaultCACertificates([socket.getPeerX509Certificate().toString()]);
  socket.destroy();
  return mf;
}

const started = new Date(), done = {};
let mf, dir, failure;
const snapshot = async () => ({ ...client, at: performance.now(), ...(mf && await (await mf.dispatchFetch(`${site}/_seen`)).json()) });
/** Counts what happens in `work`, with what it leaves for a moment later. */
async function measure(label, work) {
  const before = await snapshot();
  await work();
  await wait(1500);
  const after = await snapshot();
  done[label] = Object.fromEntries(Object.keys(after).map(meter => [meter, after[meter] - before[meter]]));
  done[label].seconds = done[label].at / 1000;
  if (mf) done[label].objects = done[label].server + done[label].workspace + done[label].alarms;
  console.log(`${label}: ${done[label].worker} requests in ${done[label].seconds.toFixed(0)} s`);
  if (lost) throw Error(`${lost} socket(s) closed that this run did not close`);
}
const cleanup = () => { if (dir) rmSync(dir, { recursive: true, force: true }); };
process.once('exit', cleanup);
const timer = maxMinutes === Infinity ? undefined : setTimeout(() => stop.abort(Error(`the limit of ${maxMinutes} minute(s)`)), maxMinutes * 60_000);
for (const event of ['SIGINT', 'SIGTERM']) process.once(event, () => stop.abort(Error(event)));
try {
  const token = key ?? randomBytes(32).toString('base64url');
  if (hosted) site = hosted;
  else mf = await local(dir = mkdtempSync(join(tmpdir(), 'moot-bench-')), token);
  await measure('setup', () => setup(token));
  await measure('quiet', () => wait(60_000));
  times.length = missed = 0;
  for (const [label, { take, run }] of Object.entries(steps)) await measure(label, () => each(take, run));
  for (const ws of sockets) hangUp(ws);
  if (mf) {
    await wait(30_000); // the ten seconds of grace for who left, and the last heartbeat
    await measure('nobody', () => wait(60_000));
  }
} catch (error) { failure = signal.aborted ? signal.reason : error; stop.abort(failure); } finally {
  clearTimeout(timer);
  for (const ws of sockets) hangUp(ws);
  await mf?.dispose();
  cleanup();
}

// The report.
const number = value => value === undefined ? '-' : value.toLocaleString('en', { maximumFractionDigits: value < 10 ? 2 : 0 });
const row = cells => `| ${cells.join(' | ')} |`;
const table = (heads, rows) => [row(heads), row(heads.map((_, i) => (i ? '---:' : '---'))), ...rows.map(row)].join('\n');
const whole = !failure, active = w.hours * 3600;
/** What a step cost without the heartbeats that went on beside it. */
const net = (label, meter) => Math.max(0, done[label][meter] - (done.quiet[meter] ?? 0) / done.quiet.seconds * done[label].seconds);
const rate = (label, meter, seconds) => done[label][meter] / done[label].seconds * seconds;
const parts = meter => ({ ...Object.fromEntries(Object.entries(steps).map(([label, { day, take }]) => [label, net(label, meter) * day / take])),
  'heartbeats of open sockets': rate('quiet', meter, active), ...(done.nobody && { 'nobody there': rate('nobody', meter, 86_400 - active) }) });
const day = meter => Object.values(parts(meter)).reduce((a, b) => a + b);
times.sort((a, b) => a - b);
const quantile = q => times[Math.max(0, Math.ceil(q * times.length) - 1)];
const columns = [['Worker', 'worker'], ['Server object', 'server'], ['Workspace objects', 'workspace'], ['Alarms', 'alarms'], ['Rows read', 'reads'],
  ['Rows written', 'writes'], ['R2 A', 'classA'], ['R2 B', 'classB'], ['Messages delivered', 'created'], ['All frames', 'frames']];
const git = (...args) => execFileSync('git', ['-C', root, ...args], { encoding: 'utf8' }).trim();
const build = () => `moot ${version ?? 'of an unknown version'}${hosted ? ', as the deployment says' : `, Wasm SHA-256 ${createHash('sha256').update(readFileSync(wasm)).digest('hex').slice(0, 16)}`}`;
const awake = seconds => {
  const used = (1 + w.workspaces) * 0.128 * seconds * habits.days;
  return `${number(used)} GB-s a month, $${(Math.ceil(Math.max(0, used - 400_000) / 1e6) * 12.5).toFixed(2)} beyond it`;
};
const report = [
  `# Cloudflare workload: ${name}, ${started.toISOString().slice(0, 10)}`,
  `${hosted ? 'A hosted deployment' : 'Local workerd'}. ${started.toISOString()} to ${new Date().toISOString()}. Script at commit ${git('rev-parse', '--short', 'HEAD')}${git('status', '--porcelain') ? ', with changes' : ''}. Tested build: ${build()}. ${n} members, ${w.messages} messages, ${w.channels} channels and ${w.uploads} uploads a day, ${w.hours} active hours, ${w.workspaces} workspace(s).`,
  failure && `**Stopped early: ${failure.message}.** Nothing below is a whole day.`,
  '## Measured',
  `${client.worker} requests sent, ${planned} expected. ${refused} answered 429 and were sent again. ${people.length} members, at most ${n + second} sockets, 4 actions at a time.`,
  times.length > 0 && `Delivery, from the start of message.send until another member’s visible tab has it: median ${number(quantile(0.5))} ms, p95 ${number(quantile(0.95))} ms, slowest ${number(times.at(-1))} ms, over ${times.length} deliveries${hosted ? ', with the network of this machine' : ' on this machine, without a network'}. ${missed} not there within 10 seconds.`,
  `${lost} socket(s) closed that this run did not close.`,
  'Each row is what the run did, heartbeats beside it included. Quiet: everybody connected, nobody does anything.' + (done.nobody ? ' Nobody: all sockets closed.' : ''),
  table(['Step', 'Done', 'Seconds', ...columns.map(c => c[0])], Object.entries(done).map(([label, seen]) =>
    [label, steps[label]?.take ?? '', number(seen.seconds), ...columns.map(([, meter]) => number(seen[meter]))])),
  whole && '## Calculated',
  whole && 'A day is each step without its heartbeats, times how often a day has it, plus the quiet rate for the active hours' + (done.nobody
    ? ' and the rate with nobody there for the rest. That last rate is from just after everybody left, when some work is still ending, so it is a high estimate.' : '. The other hours were not measured.'),
  whole && table(['Step', 'Done', 'In a day', 'Times', ...meters.slice(0, mf ? 4 : 1).map(m => m[0])], Object.keys(parts('worker')).map(label => {
    const { take, day: often } = steps[label] ?? {};
    return [label, take ?? '', number(often ?? ''), take ? number(often / take) : '', ...meters.slice(0, mf ? 4 : 1).map(m => number(parts(m[1])[label]))];
  })),
  whole && table(['Meter', 'A day', `${habits.days} days`, 'Included', 'Share', 'Beyond it'], meters.filter(m => done.quiet[m[1]] !== undefined).map(([label, meter, included, unit, price, up]) => {
    const month = day(meter) * habits.days, over = Math.max(0, month - included) / unit;
    return [label, number(day(meter)), number(month), number(included), `${number(100 * month / included)}%`, `$${((up ? Math.ceil(over) : over) * price).toFixed(2)}`];
  })),
  whole && `Messages delivered: ${number(day('created'))} a day. Files: ${(sum(4, size) / 4 * w.uploads * habits.days / 1e9).toFixed(2)} GB more each month, of 10 GB-month included.${mf ? ` Databases: ${(day('bytes') * habits.days / 1e9).toFixed(3)} GB more each month, of 5 GB-month included.` : ''}`,
  whole && `Object duration is not measured. 400,000 GB-s a month are included. If all ${1 + w.workspaces} objects never slept in the active hours: ${awake(active)}. If they never slept at all, 24 hours a day: ${awake(86_400)}. CPU is not measured either: ${number(30e6 / (day('worker') * habits.days))} ms for each Worker request would use the 30 million ms included.`,
  'The subscription itself and other use of the account are not in these amounts. Prices: docs/references/worker-billing.md.',
  '## Assumptions', w && assumptions(w).map(line => `- ${line}`).join('\n'),
  '## Only a hosted run can tell',
  `Read these in the account’s dashboard for the times above: billed CPU, billed object duration and hibernation, startup, billed requests, rows and R2 operations${hosted ? ', none of which a client can see' : ''}. Local workerd runs the same code, but its counts come from a wrapper around the bindings and storage, not from a bill. A hosted run alone has the real network, placement and R2 in its delivery times.`,
].filter(Boolean).join('\n\n') + '\n';
mkdirSync(out, { recursive: true });
const path = join(out, `${started.toISOString().slice(0, 19).replaceAll(':', '')}-${name}${hosted ? '-hosted' : ''}.md`);
writeFileSync(path, report);
console.log(`\n${report}\nReport: ${path}`);
if (failure) console.error(`Stopped: ${failure.message}`);
process.exit(failure ? 1 : 0); // now: a connection that is slow to close must not outlive the limit
