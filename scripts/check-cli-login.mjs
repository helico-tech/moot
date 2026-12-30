// The unmodified CLI speaks HTTP to Miniflare's own ephemeral loopback listener.
// Only this fixture maps two POSTs to the configured HTTPS origin inside workerd.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync } from 'node:fs';
import { join, resolve } from 'node:path';

const entry = `
  import worker from './worker.mjs';
  import { CheckServer as Seeded } from './check-routing-objects.mjs';
  export { CheckWorkspace } from './check-routing-objects.mjs';
  export { Fixture } from './check-storage.mjs';
  export class CheckServer extends Seeded {
    calls = [];
    observe(op, status) { this.calls.push([op, status]); }
    takeCalls() { return JSON.stringify(this.calls.splice(0)); }
  }
  export default {
    async fetch(request, env) {
      const url = new URL(request.url);
      const op = ['account.show', 'workspace.list'].find(id => url.pathname === '/api/v1/' + id);
      const allowed = url.protocol === 'http:' && url.hostname === '127.0.0.1' && url.port &&
        request.method === 'POST' && !url.search && op;
      const reply = allowed ? await worker.fetch(new Request(env.MOOT_URL + url.pathname, request), env)
        : new Response(null, { status: 404 });
      await env.SERVER.getByName('server').observe(op, reply.status);
      return reply;
    }
  };
`;

const binary = resolve('../debug/moot');
const token = 'moot_server_not-a-real-token';
const wrong = 'moot_server_not-a-real-unknown';
const workspace = 'moot_not-a-real-token';

function command(home, args, input) {
  // No inherited proxy, log, config or credential settings. No shell or token in argv.
  const env = { HOME: home, XDG_CONFIG_HOME: join(home, '.config'), TMPDIR: home };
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
    assert.ok(![token, wrong, workspace].some(secret => (result.stdout + result.stderr).includes(secret)),
      'a token appeared in the CLI output');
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
  console.log('PASS: native CLI server login over loopback, saved account, wrong scope, HTTP 401 and 403 in workerd');
}
