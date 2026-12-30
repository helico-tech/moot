// The unmodified CLI speaks HTTP to Miniflare's own ephemeral loopback listener.
// Only this fixture maps the tested paths to the configured HTTPS origin inside workerd.
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { once } from 'node:events';
import { createInterface } from 'node:readline';
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const entry = `
  import worker from './worker.mjs';
  import { CheckServer as Seeded } from './check-routing-objects.mjs';
  export { CheckWorkspace } from './check-routing-objects.mjs';
  export { Fixture } from './check-storage.mjs';
  export class CheckServer extends Seeded {
    observedCalls = [];
    observe(op, status) {
      this.observedCalls.push([op, status]);
      if (op === 'message.send' && status === 200) this.replay?.resolve();
    }
    async beforeWatch() { await this.replay?.promise; }
    takeCalls() { return JSON.stringify(this.observedCalls.splice(0)); }
    interruptWatch() {
      // The next send must commit while disconnected, even if the CLI reconnects first.
      this.replay = Promise.withResolvers();
      const readers = this.streams.readers();
      for (const { socket } of readers) socket.close(1001, 'restarting');
      return readers.length;
    }
  }
  export default {
    async fetch(request, env, ctx) {
      const url = new URL(request.url);
      const at = '/harbour/api/v1/';
      const post = request.method === 'POST';
      const get = request.method === 'GET';
      const op = ['account.show', 'workspace.list', 'workspace.create'].find(id => url.pathname === '/api/v1/' + id) ??
        ['client.boot', 'message.send', 'file.upload', 'file.download', 'token.revoke'].find(id => url.pathname === at + id);
      const stream = get && url.pathname === at + 'events' && request.headers.get('upgrade') === 'websocket';
      const upload = post && url.pathname === at + 'files';
      const download = get && url.pathname.startsWith('/harbour/files/');
      const keyed = (upload || download) && url.searchParams.has('key') &&
        !request.headers.has('authorization') && !request.headers.has('cookie');
      const allowed = url.protocol === 'http:' && url.hostname === '127.0.0.1' && url.port &&
        (keyed || stream || (post && !url.search && op));
      if (allowed && stream) await env.SERVER.getByName('server').beforeWatch();
      const reply = allowed ? await worker.fetch(new Request(env.MOOT_URL + url.pathname + url.search, request), env, ctx)
        : new Response(null, { status: 404 });
      const name = stream ? 'events:' + url.searchParams.get('since') : keyed ? (upload ? 'upload' : 'download') : op;
      await env.SERVER.getByName('server').observe(name, reply.status);
      return reply;
    }
  };
`;

const binary = resolve('../debug/moot');
const token = 'moot_server_not-a-real-token';
const wrong = 'moot_server_not-a-real-unknown';
const workspace = 'moot_not-a-real-token';

const writer = 'moot_not-a-real-writer';
// No inherited proxy, log, config or credential settings. No shell or token in argv.
const local = home => ({ HOME: home, XDG_CONFIG_HOME: join(home, '.config'), TMPDIR: home });
const clean = text => assert.ok(![token, wrong, workspace, writer].some(secret => text.includes(secret)),
  'a token appeared in the CLI output');

function command(home, args, input) {
  const env = local(home);
  return new Promise((resolve, reject) => {
    let broken = false;
    const child = execFile(binary, args, { cwd: home, env, timeout: 10_000, killSignal: 'SIGKILL', maxBuffer: 64 * 1024 },
      (error, stdout, stderr) => {
        if (broken || (error && !Number.isInteger(error.code))) return reject(Error('moot did not exit normally'));
        resolve({ code: error?.code ?? 0, stdout, stderr });
      });
    child.stdin.on('error', () => { broken = true; });
    child.stdin.end(input ? input + '\n' : '');
  });
}

async function check(mf, home) {
  const { origin } = await mf.ready;
  assert.match(origin, /^http:\/\/127\.0\.0\.1:[1-9]\d*$/);
  const server = (await mf.getDurableObjectNamespace('SERVER')).getByName('server');
  await server.seed();
  const file = join(home, '.config/moot/logins.json');
  async function run(args, code, calls, input) {
    const result = await command(home, args, input);
    clean(result.stdout + result.stderr);
    assert.equal(result.code, code, args.join(' '));
    assert.deepEqual(JSON.parse(await server.takeCalls()), calls);
    return result;
  }
  const login = ['login', origin];
  const invalid = async () => {
    const { stderr } = await run(login, 3, [['account.show', 401]], wrong);
    assert.ok(stderr.includes(`This token does not work at ${origin}.`));
  };
  await run(['account', 'show', '--server', origin], 3, []);
  await invalid();
  assert.equal(existsSync(file), false);
  assert.equal(await server.usedToken('check'), null);
  const signed = await run(login, 0, [['account.show', 200]], token);
  assert.equal(signed.stdout, '');
  assert.ok(signed.stderr.includes(`Signed in to the server ${origin} as @ana.`));
  assert.ok(await server.usedToken('check'));
  const saved = readFileSync(file, 'utf8');
  const { last, logins } = JSON.parse(saved);
  assert.equal(last, origin);
  assert.deepEqual(Object.keys(logins), [origin]);
  assert.ok(logins[origin] === token);
  assert.equal(statSync(file).mode & 0o777, 0o600);
  assert.match((await run(login, 2, [], workspace)).stderr, /This is a token of a workspace/);
  assert.match((await run(['login', origin + '/harbour'], 2, [], token)).stderr, /This is a token of the server/);
  await invalid();
  assert.ok(readFileSync(file, 'utf8') === saved, 'failed login replaced the saved login');
  const shown = await run(['account', 'show', '--json'], 0, [['account.show', 200]]);
  const { account } = JSON.parse(shown.stdout);
  assert.deepEqual([account.id, account.handle], [11, 'ana']);
  const denied = await run(['workspace', 'list', '--json'], 3, [['workspace.list', 403]]);
  const { error } = JSON.parse(denied.stderr);
  assert.deepEqual([error.code, error.status], ['forbidden', 403]);

  const site = 'https://moot.example';
  const created = await mf.dispatchFetch(origin + '/api/v1/workspace.create', { method: 'POST',
    headers: { cookie: '__Host-moot_session=not-a-real-session-ana', origin: site, 'content-type': 'application/json' },
    body: JSON.stringify({ name: 'Harbour', address: 'harbour' }) });
  assert.equal(created.status, 200);
  await created.json();
  const team = (await mf.getDurableObjectNamespace('WORKSPACES')).getByName('1');
  await team.seed();
  await team.seedWriter();
  const address = origin + '/harbour';
  await run(['login', address], 0, [['workspace.create', 200], ['client.boot', 200]], writer);
  assert.equal(JSON.parse(readFileSync(file, 'utf8')).last, address);
  await run(['account', 'show', '--json'], 0, [['account.show', 200]]);
  const bytes = Buffer.alloc(270001, 77); // Larger than the inline limit.
  writeFileSync(join(home, 'plan.txt'), bytes);
  const sent = await run(['file', 'upload', 'plan.txt', '--json'], 0, [['file.upload', 200], ['upload', 200]]);
  const { id, size } = JSON.parse(sent.stdout).file;
  assert.equal(size, bytes.length);
  await run(['file', 'download', String(id), 'saved.txt', '--json'], 0, [['file.download', 200], ['download', 200]]);
  assert.ok(readFileSync(join(home, 'saved.txt')).equals(bytes));

  // The fixture removes events before seq 9. Leave at least one, as production expiry does.
  for (const text of ['one', 'two', 'three', 'four']) {
    await run(['send', 'general', text, '--json'], 0, [['message.send', 200]]);
  }
  const boot = await run(['client', 'boot', '--json'], 0, [['client.boot', 200]]);
  const { seq } = JSON.parse(boot.stdout);
  assert.ok(seq >= 9);
  await team.trimEvents();
  await watch(home, server, seq);
}

async function watch(home, server, seq) {
  const child = spawn(binary, ['watch', '--since', '1', '--json'], { cwd: home, env: local(home),
    stdio: ['ignore', 'pipe', 'pipe'], timeout: 20_000, killSignal: 'SIGKILL' });
  const closed = once(child, 'close');
  const output = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  let errors = '';
  child.stderr.setEncoding('utf8').on('data', data => { errors += data; });
  const next = async () => {
    const { done, value } = await output.next();
    assert.ok(!done, 'watch ended before its next event');
    clean(value);
    return JSON.parse(value);
  };
  const send = async text => {
    const result = await command(home, ['send', 'general', text, '--json']);
    clean(result.stderr + result.stdout);
    assert.equal(result.code, 0);
    const event = await next();
    assert.deepEqual([event.type, event.data.message.text, event.seq], ['message.created', text, ++seq]);
  };
  try {
    assert.equal((await next()).type, 'reset');
    await send('five');
    assert.equal(await server.interruptWatch(), 1);
    await send('six');
    const revoked = await command(home, ['token', 'revoke', '--sure', '--json']);
    clean(revoked.stderr + revoked.stdout);
    assert.equal(revoked.code, 0);
    const [code] = await closed;
    clean(errors);
    assert.equal(code, 3);
    assert.equal((await output.next()).done, true);
    const calls = JSON.parse(await server.takeCalls());
    assert.ok(calls.findLastIndex(([op]) => op === 'message.send') < calls.findLastIndex(([op]) => op.startsWith('events:')));
    assert.deepEqual(calls.filter(([op]) => op.startsWith('events:')),
      [['events:1', 101], ['events:' + (seq - 2), 101], ['events:' + (seq - 1), 101]]);
    assert.deepEqual(calls.filter(([op]) => !op.startsWith('events:')),
      [['client.boot', 200], ['client.boot', 200], ['message.send', 200], ['message.send', 200], ['token.revoke', 200]]);
  } finally {
    child.kill('SIGKILL');
    await closed;
  }
}

export async function cliLogin(run, config, dir) {
  const modules = { ...config.manifest.modules, 'check.mjs': { type: 'esm', contents: entry } };
  let outbound = 0;
  const outboundService = { type: 'fetcher', handler() { outbound++; return new Response(null, { status: 403 }); } };
  const home = mkdtempSync(resolve(dir, 'cli-home-'));
  try {
    await run((_, mf) => check(mf, home), join(dir, 'cli-login'), {
      config: { ...config, manifest: { ...config.manifest, modules } }, dev: { outboundService },
    });
    assert.equal(outbound, 0);
  } finally { rmSync(home, { recursive: true, force: true }); }
  console.log('PASS: real CLI server and workspace logins, wrong scope, HTTP 401 and 403, keyed R2 traffic, watch reset, replay and revocation');
}
