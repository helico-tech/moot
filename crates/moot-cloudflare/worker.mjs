// Only this module receives public requests. The two object classes have no fetch method.
import { DurableObject } from 'cloudflare:workers';
import { MemoryLease } from './memory.mjs';
import { empty as isEmpty, open } from './storage.mjs';
import { address_setting, initSync, ServerSettings } from './moot_cloudflare.js';
import wasm from './moot_cloudflare_bg.wasm';
initSync({ module: wasm });

const minute = 60_000;
const limit = 256 * 1024;
const address = address_setting();
function sessionCookie(headers, session) {
  if (session == null) return;
  headers.append('set-cookie', `__Host-moot_session=${session}; Path=/; HttpOnly; SameSite=Lax; Max-Age=${session ? 7776000 : 0}; Secure`);
  if (!session) headers.set('clear-site-data', '"cache"');
}
function answer(status, body, session, deployment, tie) {
  const headers = new Headers({ 'cache-control': 'no-store' });
  if (deployment) headers.set('moot-deployment', deployment);
  sessionCookie(headers, session);
  if (tie) headers.append('set-cookie', `__Host-moot_oidc=${tie}; Path=/; HttpOnly; SameSite=Lax; Max-Age=300; Secure`);
  if (status === 429 && body.error?.retry_after) headers.set('retry-after', String(body.error.retry_after));
  return Response.json(body, { status, headers });
}
const failure = (status, code, message) => answer(status, { error: { code, message } });

async function text(request) {
  const bytes = [];
  let length = 0;
  if (request.body) {
    for await (const chunk of request.body) {
      length += chunk.byteLength;
      if (length > limit) return null;
      bytes.push(chunk);
    }
  }
  const buffer = await new Blob(bytes).arrayBuffer();
  try { return new TextDecoder('utf-8', { fatal: true }).decode(buffer); }
  catch {
    // A lone NUL is never valid JSON. Report the input error only after checking admission.
    return '\0';
  }
}

// Only the protocol builds these requests. Neither browser headers nor a public RPC can supply a destination.
function https(url) {
  const parsed = new URL(url);
  return parsed.protocol === 'https:' && !parsed.username && !parsed.password && !parsed.hash;
}

// A private Fetch adapter for the Server constructor. No binding is installed by default.
function providerHttp(send) {
  return async (method, url, headers, body) => {
    if (!https(url) || !(method === 'POST' || (method === 'GET' && !body.length))) throw Error('Invalid destination');
    const controller = new AbortController();
    const read = async () => {
      const request = new Request(url, { method, headers, body: method === 'POST' ? body : undefined,
        redirect: 'manual', signal: controller.signal });
      const response = await send(request);
      if (response.redirected || (response.status >= 300 && response.status < 400)) throw Error('Redirect');
      const max = 1024 * 1024;
      if (Number(response.headers.get('content-length')) > max) throw Error('Too large');
      let size = 0;
      // Bound the buffer even if the answer arrives one byte at a time.
      let bytes = new Uint8Array(4096);
      if (response.body) {
        for await (const chunk of response.body) {
          const end = size + chunk.byteLength;
          if (end > max) throw Error('Too large');
          if (end > bytes.length) {
            const grown = new Uint8Array(Math.min(max, Math.max(end, bytes.length * 2)));
            grown.set(bytes);
            bytes = grown;
          }
          bytes.set(chunk, size);
          size = end;
        }
      }
      return [response.status, response.headers.get('content-type'), bytes.subarray(0, size)];
    };
    let timer;
    try {
      const deadline = new Promise((_, reject) => { timer = setTimeout(() => reject(Error('Timeout')), 10_000); });
      return await Promise.race([read(), deadline]);
    } catch {
      controller.abort();
      throw Error('Provider unavailable');
    } finally { clearTimeout(timer); }
  };
}

function redirect(to, session) {
  const headers = new Headers({ 'cache-control': 'no-store', 'referrer-policy': 'no-referrer', location: to });
  sessionCookie(headers, session);
  return new Response(null, { status: 303, headers });
}

async function providerRedirect(env, url, browser) {
  const fields = url.pathname === '/oidc/start' ? ['attempt'] : ['state', 'code', 'error', 'iss'];
  const said = Object.fromEntries(fields.filter(key => url.searchParams.has(key)).map(key => [key, url.searchParams.get(key)]));
  const message = JSON.stringify({ ...browser, op: url.pathname, body: JSON.stringify(said) });
  const result = await env.SERVER.getByName('server').redirect(message);
  if (result !== null) return redirect(...JSON.parse(result));
  // The provider may have been removed while the browser was away. Never render a page at the code URL.
  if (url.pathname === '/oidc/callback' && url.search) return redirect('/login?provider=late');
  return new Response(null, { status: 404 });
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.protocol !== 'https:' || url.origin !== env[address]) return new Response(null, { status: 404 });
    const match = /^\/(?:([^/]+)\/)?api\/v1\/([^/]+)$/.exec(url.pathname);
    let creating;
    try {
      const get = name => request.headers.get(name);
      const browser = { site: env[address], cookie: get('cookie'), address: get('cf-connecting-ip'),
        user_agent: get('user-agent')?.slice(0, 600) };
      if (request.method === 'GET' && (url.pathname === '/oidc/start' || url.pathname === '/oidc/callback')) {
        return await providerRedirect(env, url, browser);
      }
      if (!match || request.method !== 'POST') return new Response(null, { status: 404 });
      const body = await text(request);
      if (body === null) return failure(413, 'too_large', 'The request is too large.');
      const message = JSON.stringify({ ...browser, workspace: match[1], op: match[2], body,
        authorization: get('authorization'), origin: get('origin'),
        fetch_site: get('sec-fetch-site'), content_type: get('content-type') });
      if (match[1]) creating = match[2];
      const result = await env.SERVER.getByName('server').request(message);
      return answer(...JSON.parse(result));
    } catch {
      if (request.method === 'GET' && url.pathname === '/oidc/callback') return redirect('/login?provider=failed');
      // Collection can still recover an answer held by Server. A new request could repeat the write.
      if (creating === 'invite.create') return failure(503, 'unavailable', 'The invite link may have been created. If you have a question, send it again. Check your invites and revoke any unwanted link before asking for another.');
      if (creating === 'user.set_role') return failure(503, 'unavailable', 'The role may have changed. If you have a question, send it again. Check the person’s role before asking again.');
      if (creating === 'token.create') return failure(503, 'unavailable', 'The token may have been created. If you have a question, send it again. Check your tokens and revoke any unwanted token before asking for another.');
      return failure(503, 'unavailable', 'That didn’t work. Try again.');
    }
  },
};

// A rejected turn must not reset the object and cancel unrelated requests. No workspace calls
// back into Server. The lock spans the remote handoff, never a SQLite transaction.
async function turn(ctx, work) {
  const result = await ctx.blockConcurrencyWhile(async () => {
    try { return { value: await work() }; } catch { return {}; }
  });
  if (!('value' in result)) throw new Error('Object unavailable');
  return result.value;
}

export class Server extends DurableObject {
  memory = new MemoryLease();
  #cold = true;

  constructor(ctx, env, sendProvider) {
    super(ctx, env);
    this.deployment = env.VERSION?.id ?? '';
    const settings = new ServerSettings(env, sendProvider && providerHttp(sendProvider));
    this.db = open(ctx.storage, 'server');
    this.db.configure(settings, this.deployment);
  }

  send = (id, message) => this.env.WORKSPACES.getByName(id).receive(message);

  async #remember(result) {
    try { return await result; }
    finally { this.memory.holdUntil(this.db.memory_until()); }
  }

  async arm() {
    const storage = this.ctx.storage;
    const pending = await storage.getAlarm() ?? Infinity;
    const armed = Math.min(pending, Date.now() + minute);
    if (armed < pending) await storage.setAlarm(armed);
    return { pending, armed };
  }

  async #schedule({ pending, armed }, next) {
    const at = Math.min(pending, next ?? Infinity);
    if (at === armed) return;
    if (at === Infinity) await this.ctx.storage.deleteAlarm();
    else await this.ctx.storage.setAlarm(at);
  }

  // A refusal may still commit an address charge. If the final lookup or alarm write
  // fails, leave the durable retry in place rather than losing a committed reply.
  async #plan(wake, directory) {
    try {
      await this.#schedule(wake, this.db.next_wake(directory || this.#cold));
      this.#cold = false;
    } catch { /* prearmed */ }
  }

  #check(message) {
    const request = JSON.parse(message);
    if (request.site !== this.env[address] || this.ctx.id.toString() !== this.env.SERVER.idFromName('server').toString()) {
      throw Error('Wrong server');
    }
    return request;
  }

  async redirect(message) {
    const { op } = this.#check(message);
    if (op !== '/oidc/start' && op !== '/oidc/callback') throw Error('Wrong route');
    // Take the state once, then let other calls run during discovery and code exchange.
    const redirect = await this.#remember(this.db.provider_redirect(message, this.send));
    if (redirect === null && !this.#cold) return null;
    return turn(this.ctx, async () => {
      if (redirect === null) {
        // A disabled provider can still be the first visit after a schema upgrade.
        if (this.#cold) await this.#plan(await this.arm(), true);
        return null;
      }
      const joining = redirect.joining();
      let wake;
      if (this.#cold || op === '/oidc/callback') {
        try { wake = await this.arm(); } catch { return JSON.stringify([redirect.failed(), null]); }
      }
      const unreachable = op === '/oidc/start' ? redirect.unreachable() : null;
      const reply = await this.#remember(redirect.finish());
      if (wake) await this.#plan(wake, joining);
      const [to] = JSON.parse(reply);
      if (op === '/oidc/start' && !https(new URL(to, this.env[address]))) {
        return JSON.stringify([unreachable, null]);
      }
      return reply;
    });
  }

  request(message) {
    return turn(this.ctx, async () => {
      const request = this.#check(message);
      const directory = this.db.needs_repair_alarm(request.op);
      let wake = this.#cold || directory || this.db.needs_access_alarm(request.op) ? await this.arm() : null;
      // A token's first use can precede its creation on a reversed clock. Later touches only extend it.
      const reply = await this.#remember(this.db.request(message, this.send, async () => {
        wake ??= await this.arm();
      }));
      if (wake) await this.#plan(wake, directory);
      // A receipt for configuration committed by this object, not the version serving ingress.
      if (request.op !== 'server.info') return reply;
      const fields = JSON.parse(reply);
      if (fields[0] === 200) fields[3] = this.deployment;
      return JSON.stringify(fields);
    });
  }

  alarm() {
    return turn(this.ctx, async () => {
      const wake = await this.arm();
      let access;
      try { access = this.db.expire_access(this.send) ?? Infinity; }
      catch { access = wake.armed; }
      finally { this.memory.holdUntil(this.db.memory_until()); }
      // A stalled workspace must not strand an earlier local batch. Conversely,
      // a failed local transaction must not prevent directory repair.
      if (access < wake.armed) {
        await this.ctx.storage.setAlarm(access);
        wake.armed = access;
      }
      const directory = await this.db.repair(this.send) ?? Infinity;
      await this.#schedule(wake, Math.min(access, directory));
      this.#cold = false;
    });
  }
}

async function pushKey() {
  const pair = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
  const { d } = await crypto.subtle.exportKey('jwk', pair.privateKey);
  return Uint8Array.from(atob(d.replaceAll('-', '+').replaceAll('_', '/')), c => c.charCodeAt(0));
}

export class Workspace extends DurableObject {
  receive(message) {
    return turn(this.ctx, async () => {
      const [key, command] = JSON.parse(message);
      if (!Number.isSafeInteger(key.id) || key.id < 0 || this.ctx.id.toString() !==
          this.env.WORKSPACES.idFromName(String(key.id)).toString()) throw new Error('Wrong object');
      const storage = this.ctx.storage;
      const creating = Object.hasOwn(command, 'Initialize');
      const forgetting = command === 'Forget';
      // A lookup, restore or purge must not create a missing database.
      const empty = !this.db && isEmpty(storage);
      if (empty && !creating && key.id !== 0) {
        // Forget is issued only after the directory recorded successful removal of all files.
        if (forgetting) return JSON.stringify({ Ok: null });
        if (command === 'Probe') return JSON.stringify({ Ok: false });
        throw new Error('Missing workspace');
      }
      this.db ??= open(storage, 'workspace');
      const reply = this.db.receive(message, creating ? await pushKey() : undefined);
      if (!Object.hasOwn(JSON.parse(reply), 'Ok')) return reply;
      if (command === 'VerifyPurge') {
        // Retry from the start after a lost reply. Each turn deletes at most one R2 page.
        const prefix = `workspaces/${key.id}/${key.stamp}/`;
        const page = await this.env.FILES.list({ prefix, limit: 500 });
        if (page.objects.length) await this.env.FILES.delete(page.objects.map(item => item.key));
        if (page.truncated) throw new Error('More files to remove');
      }
      if (forgetting) {
        await storage.deleteAlarm();
        await storage.deleteAll();
        this.db?.free();
        this.db = undefined;
      }
      return reply;
    });
  }
}
