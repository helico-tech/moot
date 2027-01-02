// Only this module receives public requests. Server accepts WebSocket upgrades through its private binding.
import { DurableObject } from 'cloudflare:workers';
import { Pushes } from './push.mjs';
import { MemoryLease } from './memory.mjs';
import {
  StageRefused, checkReads, discardFresh, downloadInline, downloadStream, present, purgePage, removeUploads, shareable,
  BufferFull, inputCredit, posts, reads, reserve, stageInline, upload, uploads, uploadSizes, withBuffers,
} from './r2.mjs';
import { empty as isEmpty, open } from './storage.mjs';
import { Streams } from './streams.mjs';
import { body_peer, incoming_hash, looks, mcp_broken_body, mcp_origin, transport_unavailable, upload_name } from './moot_cloudflare.js';
import { RequestLog, ServerSettings, worker_settings, wrong_method, download_refusal, initSync, missing_download, nothing_here, openapi, page_policy, upload_refusal, web_asset } from './moot_cloudflare.js';
import wasm from './moot_cloudflare_bg.wasm';
initSync({ module: wasm });

const minute = 60_000;
const limit = 256 * 1024;
const removesFiles = op => op === 'file.delete' || op === 'message.delete';
function sessionCookie(headers, session) {
  if (session == null) return;
  headers.append('set-cookie', `__Host-moot_session=${session}; Path=/; HttpOnly; SameSite=Lax; Max-Age=${session ? 7776000 : 0}; Secure`);
  if (!session) headers.set('clear-site-data', '"cache"');
}
const didNotWork = 'That didn’t work. Try again.';
function answer(number, status, body, session, deployment, tie) {
  const headers = new Headers({ ...pageHeaders, 'cache-control': 'no-store' });
  if (deployment) headers.set('moot-deployment', deployment);
  sessionCookie(headers, session);
  if (tie) headers.append('set-cookie', `__Host-moot_oidc=${tie}; Path=/; HttpOnly; SameSite=Lax; Max-Age=300; Secure`);
  const error = status >= 400 ? body?.error : null;
  if (error?.retry_after != null) headers.set('retry-after', String(error.retry_after));
  if (number) {
    headers.set('x-request-id', number);
    if (error) error.request = number;
  }
  if (body === undefined) return new Response(null, { status, headers });
  if (error) return Response.json(body, { status, headers });
  headers.set('content-type', 'application/json');
  return new Response(body, { status, headers });
}

// Read only the tiny private receipt, never parse a successful file body to attach it.
function diagnostics(receipt) {
  try { const fields = JSON.parse(receipt); return Array.isArray(fields) ? fields : []; } catch { return []; }
}

// Rust owns successful JSON all the way to the wire. Only errors need a request number added.
function unpack(result) {
  const [wire, receipt] = Array.isArray(result) ? result : [result];
  const [status, body, session, deployment, tie, override, trusted] = JSON.parse(wire);
  const [extra, context] = receipt ? diagnostics(receipt) : [override, trusted];
  if (typeof body !== 'string') throw Error('Invalid operation response');
  return [status, status >= 400 ? JSON.parse(body) : body, session, deployment, tie, extra, context];
}

const failure = (status, code, message) => answer(null, status, { error: { code, message } });

function decode(buffer) {
  try { return new TextDecoder('utf-8', { fatal: true }).decode(buffer); }
  catch {
    // A lone NUL is never valid JSON. Report the input error only after checking admission.
    return '\0';
  }
}

// Grow on input, not Content-Length. Keep raw bytes charged through the RPC.
// Only the app shell has a fixed deadline (including acquisition).
async function timedBody(source, peer, work) {
  const page = typeof source === 'function';
  const slack = page ? 30_000 : 4000;
  let end = Date.now() + slack;
  const capacity = work ? limit + 1 : limit;
  const charges = [];
  let timer, reader, ended = false;
  const read = async () => {
    const body = page ? (await source())?.body : source.body;
    if (!body) return work ? new Uint8Array() : '';
    if (ended) { body.cancel().catch(() => {}); return; }
    reader = body.getReader();
    let used = 0, bytes = new Uint8Array();
    const grow = needed => {
      const size = Math.min(capacity, Math.max(1024, 2 * bytes.length, needed));
      charges.push(reserve(size - bytes.length, peer, page ? reads : posts));
      const larger = new Uint8Array(size);
      larger.set(bytes);
      bytes = larger;
    };
    if (work) grow(1);
    for (;;) {
      const { done, value } = await reader.read();
      const now = Date.now();
      if (now >= end) throw Error('Body interrupted');
      if (done) return work ? bytes.subarray(0, used) : decode(bytes.subarray(0, used));
      if (!page) end = Math.min(now + slack, end + inputCredit(value.byteLength));
      if (!work && value.byteLength > limit - used) return null;
      if (used + value.length > bytes.length) grow(used + value.length);
      const chunk = value.subarray(0, capacity - used);
      bytes.set(chunk, used);
      used += chunk.length;
      if (used > limit) return bytes;
      if (!value.byteLength) await new Promise(resolve => setTimeout(resolve, 0));
    }
  };
  try {
    const deadline = new Promise((_, reject) => {
      // One timer even for a stream of tiny chunks. Empty chunks earn no time.
      const expire = () => {
        const left = end - Date.now();
        if (left <= 0) reject();
        else timer = setTimeout(expire, left);
      };
      timer = setTimeout(expire, slack);
    });
    let body;
    try { body = await Promise.race([read(), deadline]); }
    catch (error) { if (error instanceof BufferFull) throw error; }
    finally {
      ended = true;
      clearTimeout(timer);
      reader?.cancel().catch(() => {});
      reader?.releaseLock();
    }
    return work ? await work(body) : body;
  } finally { for (const release of charges) release(); }
}

// Only a catalogue name at the trusted origin. Never forward a deep link, file key or credentials.
async function builtAsset(env, url, html) {
  const asset = await env.ASSETS.fetch(new Request(url, { redirect: 'manual' }));
  if (asset.status === 200 && !asset.redirected && (!asset.url || asset.url === url) &&
      !asset.headers.has('location') && !asset.headers.has('content-range') && !asset.headers.has('content-encoding') &&
      html === /^text\/html(?:\s*;|$)/i.test(asset.headers.get('content-type'))) return asset;
  asset.body?.cancel().catch(() => {});
}

const pageHeaders = { 'x-content-type-options': 'nosniff', 'referrer-policy': 'same-origin' };
async function appPage(env, site, policy, status, head, peer) {
  try {
    if (!env.ASSETS) return;
    const html = await timedBody(() => builtAsset(env, site + '/index.html', true), peer);
    if (!html?.trim() || html.includes('\0')) return;
    return new Response(head ? null : html, { status, headers: {
      'content-type': 'text/html; charset=utf-8', 'content-security-policy': policy,
      'cache-control': status === 200 ? 'no-cache' : 'no-store', ...pageHeaders,
    } });
  } catch { /* A missing or broken asset must not change the original denial. */ }
}

// Keep API and credential paths out of the page fallback, including encoded spellings.
function pagePath(path) {
  return !/^\/(?:api|files|oidc|healthz|hooks|[^/]+\/(?:api|hooks|mcp))(?:\/|$)/.test(path) &&
    !/\.(?:mjs|wasm|gz)$/.test(path) && !path.includes('%');
}

async function web(env, site, path, head, peer) {
  const hashed = path.startsWith('/assets/');
  const file = web_asset(path);
  if (!file && hashed) return new Response(null, { status: 404, headers: { 'cache-control': 'no-cache', ...pageHeaders } });
  if (!file || path === '/index.html') {
    const policy = web_asset('/index.html')?.[1];
    const page = policy && await appPage(env, site, policy, 200, head, peer);
    if (!page) throw Error('App unavailable');
    return page;
  }
  const [kind, policy] = file;
  const gzip = path.endsWith('.js') || path.endsWith('.css');
  const asset = await builtAsset(env, site + path + (gzip ? '.gz' : ''), false);
  if (!asset?.body) throw Error('Asset unavailable');
  if (head) asset.body.cancel().catch(() => {});
  return new Response(head ? null : asset.body, { encodeBody: 'manual', headers: {
    ...pageHeaders, 'content-type': kind, 'content-security-policy': policy,
    'cache-control': hashed ? 'public, max-age=31536000, immutable' : 'no-cache',
    ...(gzip ? { 'content-encoding': 'gzip' } : {}),
  } });
}

// A client disconnect must not strand reservations or end an admitted transfer early.
function finish(ctx, pending) {
  ctx.waitUntil(pending.catch(() => {}));
  return pending;
}

export function settings(env) {
  const [site, max_upload] = worker_settings(env);
  return { site, max_upload };
}

async function route(request, env, log, match, number, cli) {
  const site = log.site;
  if (!match || match[2] === 'openapi.json') return unpack(nothing_here());
  if (request.method !== 'POST') return unpack(wrong_method(match[2], !!match[1]));
  const began = Date.now();
  const peer = body_peer(request.headers.get('cf-connecting-ip'));
  const body = await timedBody(request, peer);
  log.apart(Date.now() - began);
  const get = name => request.headers.get(name);
  const message = JSON.stringify({ site, max_upload: log.max_upload, workspace: match[1], op: match[2],
    ...(body === null ? { oversized: true } : { body }),
    user_agent: get('user-agent')?.slice(0, 600), address: get('cf-connecting-ip'), authorization: get('authorization'), cookie: get('cookie'), origin: get('origin'),
    fetch_site: get('sec-fetch-site'), content_type: get('content-type') });
  // The trusted request number travels separately from anything supplied by the browser.
  // Reserve both UTF-16 strings until the one pending RPC settles, even after disconnect.
  const result = await withBuffers(2 * ((body?.length ?? 0) + message.length),
    () => env.SERVER.getByName('server').request(message, undefined, number, cli), peer, match[2] === 'file.upload' ? uploads : posts);
  return unpack(result);
}

// A partial body must never become an actionable JSON prefix.
function withBytes(request, log, work) {
  const began = Date.now();
  const peer = body_peer(request.headers.get('cf-connecting-ip'));
  return timedBody(request, peer, bytes => {
    log.apart(Date.now() - began);
    return work(bytes, peer);
  });
}

// Axum leaves malformed percent escapes literal, but rejects invalid UTF-8. Route by the
// original workspace spelling. Only the digest of the decoded token crosses the binding.
const capturePart = part => decodeURIComponent(part.replace(/%(?![0-9a-f]{2})/gi, '%25'));
function incomingRequest(request, env, log, [, workspace, token]) {
  let decoded;
  try { capturePart(workspace); decoded = capturePart(token); } catch { /* Not a credential. */ }
  const hash = decoded === undefined ? null : Array.from(incoming_hash(decoded));
  const head = JSON.stringify({ site: log.site, workspace, hash, number: log.number, address: request.headers.get('cf-connecting-ip') });
  return withBytes(request, log, (bytes, peer) => withBuffers(2 * head.length + (bytes?.buffer.byteLength ?? 0),
    () => env.SERVER.getByName('server').incoming(head, bytes), peer, posts)).then(unpack);
}

async function mcpRequest(request, env, log, workspace, number) {
  const get = name => request.headers.get(name);
  const address = get('cf-connecting-ip');
  const server = env.SERVER.getByName('server');
  const refusal = mcp_origin(log.site, get('origin'), number);
  if (refusal) return await server.mcpSite(log.site, address, number) ?? refusal;
  return withBytes(request, log, (bytes, peer) => {
    if (!bytes) return mcp_broken_body(number);
    const names = ['accept', 'content-type', 'mcp-method', 'mcp-name', 'mcp-protocol-version', 'mcp-session-id'];
    const headers = Object.fromEntries(names.map(name => [name, get(name)]));
    const head = JSON.stringify({ site: log.site, workspace, address, max_upload: log.max_upload,
      method: request.method, authorization: get('authorization'), headers });
    return withBuffers(2 * head.length + bytes.buffer.byteLength, () => server.mcp(head, bytes, number), peer, posts);
  });
}

function transportResponse(number, { status, kind, body }) {
  const headers = new Headers({ ...pageHeaders, 'cache-control': 'no-store', 'x-request-id': number });
  if (kind) headers.set('content-type', kind);
  if (status === 405) headers.set('allow', 'POST');
  if (status === 401) headers.set('www-authenticate', 'Bearer');
  if (status === 429) headers.set('retry-after', String(JSON.parse(body).error.retry_after));
  return new Response(new TextEncoder().encode(body), { status, headers });
}

// Only the protocol builds these requests. Neither browser headers nor a public RPC can supply a destination.
function https(url) {
  const parsed = new URL(url);
  return parsed.protocol === 'https:' && !parsed.username && !parsed.password && !parsed.hash;
}

// Only Server gets this adapter. Use global Fetch with global_fetch_strictly_public, never a host override.
function providerHttp(send) {
  const timeout = Symbol(), tooLarge = Symbol();
  return async (method, url, headers, body) => {
    if (!https(url) || !(method === 'POST' || (method === 'GET' && !body.length))) throw Error('Invalid destination');
    if (headers.some(([name]) => !['accept', 'content-type', 'authorization'].includes(name))) throw Error('Invalid header');
    const controller = new AbortController();
    const read = async () => {
      const request = new Request(url, { method, headers, body: method === 'POST' ? body : undefined,
        redirect: 'manual', signal: controller.signal });
      const response = await send(request);
      if (response.redirected || (response.status >= 300 && response.status < 400)) throw Error('Redirect');
      const max = 1024 * 1024;
      if (Number(response.headers.get('content-length')) > max) throw tooLarge;
      let size = 0;
      // Bound the buffer even if the answer arrives one byte at a time.
      let bytes = new Uint8Array(4096);
      if (response.body) {
        for await (const chunk of response.body) {
          const end = size + chunk.byteLength;
          if (end > max) throw tooLarge;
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
      const deadline = new Promise((_, reject) => { timer = setTimeout(() => reject(timeout), 10_000); });
      return await Promise.race([read(), deadline]);
    } catch (error) {
      controller.abort();
      // Only local limits carry a reason across the bridge, never a Fetch exception.
      if (error === timeout) return 'timeout';
      if (error === tooLarge) return 'too_large';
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
  fetch(request, env, ctx) {
    const url = new URL(request.url);
    const match = /^\/(?:([^/]+)\/)?api\/v1\/([^/]+)$/.exec(url.pathname);
    // Native literal /api and /files routes win over workspace names, even for files, MCP and hooks.
    if ((!match || match[1]) && /^\/(?:api|files)(?:\/|$)/.test(url.pathname)) {
      return respond(request, env, url, null, ctx);
    }
    if (request.method === 'GET' && (url.pathname === '/oidc/start' || url.pathname === '/oidc/callback')) {
      return transfer(request, env, ctx, url, match).catch(() => url.pathname === '/oidc/callback'
        ? redirect('/login?provider=failed') : failure(503, 'unavailable', didNotWork));
    }
    if ((match?.[1] && ((match[2] === 'events' && request.method === 'GET') ||
        (match[2] === 'files' && request.method === 'POST'))) ||
        (!match && (request.method === 'GET' || request.method === 'HEAD') && /^\/[^/]+\/files\//.test(url.pathname))) {
      return transfer(request, env, ctx, url, match).catch(error => error instanceof FileRequestTooLarge
        ? failure(400, 'invalid', 'The file request is too large.') : failure(503, 'unavailable', didNotWork));
    }
    // Like native Path extraction, decode POST parameters once, after matching literal routes.
    // Reject invalid UTF-8 in either parameter, but keep the workspace's original spelling for lookup.
    if (match && request.method === 'POST' && url.pathname.includes('%')) {
      try {
        if (match[1]) capturePart(match[1]);
        match[2] = capturePart(match[2]);
      } catch { match[2] = ''; }
    }
    const mcp = /^\/(?:([a-zA-Z][^/]*)\/)?mcp$/.exec(url.pathname);
    const hook = request.method === 'POST' && /^\/([^/]+)\/hooks\/([^/]+)$/.exec(url.pathname);
    const response = respond(request, env, url, match, ctx, mcp, hook);
    // Keep this one bounded read and its admission alive across a client disconnect. Never redispatch.
    if (mcp || hook || (match && request.method === 'POST')) ctx?.waitUntil(response);
    return response;
  },
};

function interrupted(creating) {
  // Collection can still recover an answer held by Server. A new request could repeat the write.
  if (creating === 'invite.create') return 'The invite link may have been created. If you have a question, send it again. Check your invites and revoke any unwanted link before asking for another.';
  if (creating === 'user.set_role') return 'The role may have changed. If you have a question, send it again. Check the person’s role before asking again.';
  if (creating === 'webhook.create') return 'The webhook may have been created. If you have a question, send it again. Check your webhooks and delete any unwanted one before asking for another.';
  if (creating === 'token.create') return 'The token may have been created. If you have a question, send it again. Check your tokens and revoke any unwanted token before asking for another.';
  return didNotWork;
}

async function respond(request, env, url, match, ctx, mcp, hook) {
  let log, number, response, error, temporary, context, refusal;
  try {
    const bearer = /^bearer(?: |$)/i.test(request.headers.get('authorization') ?? '');
    const cli = request.headers.get('user-agent')?.startsWith('moot/');
    log = new RequestLog(env, match?.[2], !!match?.[1], request.method === 'POST', bearer, cli);
    number = log.number;
    if (mcp) log.mcp(!!mcp[1]);
    if (hook) log.incoming();
    if (!log.site) throw Error('Invalid Worker settings');
    if (!number) {
      error = { code: 'internal', message: didNotWork };
      response = answer(null, 500, { error });
    } else if (url.protocol !== 'https:' || url.origin !== log.site) {
      response = answer(number, 404);
    } else if (['/healthz', '/healthz/full'].includes(url.pathname) && ['GET', 'HEAD'].includes(request.method)) {
      return health(env, log, number, url.pathname === '/healthz/full', request.method === 'HEAD');
    } else if (url.pathname === '/api/v1/openapi.json' && ['GET', 'HEAD'].includes(request.method)) {
      response = new Response(request.method === 'HEAD' ? null : openapi(), { headers: {
        'content-type': 'application/json', 'cache-control': 'no-store', 'x-request-id': number, ...pageHeaders,
      } });
    } else if (mcp) {
      const result = JSON.parse(await mcpRequest(request, env, log, mcp[1], number));
      if (result.op) log.tool(result.op);
      response = transportResponse(number, result);
      refusal = result.refusal;
      if (result.diagnostics) [temporary, context] = diagnostics(result.diagnostics);
    } else if (env.ASSETS && !match && ['GET', 'HEAD'].includes(request.method) && pagePath(url.pathname)) {
      const peer = body_peer(request.headers.get('cf-connecting-ip'));
      response = await finish(ctx, web(env, log.site, url.pathname, request.method === 'HEAD', peer));
      response.headers.set('x-request-id', number);
    } else if (!match && !hook && !/^\/(?:files|(?:[^/]+\/)?api)(?:\/|$)/.test(url.pathname)) {
      response = answer(number, 404);
    } else {
      const [status, body, session, deployment, tie, extra, trusted] = hook
        ? await incomingRequest(request, env, log, hook) : await route(request, env, log, match, number, cli);
      response = hook && status === 200
        ? new Response('ok', { headers: { 'content-type': 'text/plain', 'cache-control': 'no-store', 'x-request-id': number } })
        : answer(number, status, body, session, deployment, tie);
      temporary = extra;
      context = trusted;
      if (status >= 400) error = body?.error;
    }
  } catch {
    error = { code: 'unavailable', message: interrupted(match?.[1] && match[2]) };
    response = (mcp || hook) && number ? transportResponse(number, JSON.parse(transport_unavailable(number))) : answer(number, 503, { error });
  }
  if (hook) for (const [name, value] of Object.entries(pageHeaders)) response.headers.set(name, value);
  // A private Server reply may raise this request's levels. Never forward it to the browser.
  try { if (temporary) log?.temporary?.(...temporary); } catch { /* Keep the configured levels. */ }
  try {
    const args = refusal ?? [response.status, error?.code, error?.field];
    const [line, observation] = context && log?.check_finish
      ? log.check_finish(...args, context) : [log?.finish(...args)];
    if (observation && ctx) ctx.waitUntil(observe(env, observation, line));
    else publish(line);
  } catch {
    // A broken log must not turn a committed operation into a retry.
  }
  return response;
}

function publish(line) {
  if (!line) return;
  try {
    const record = JSON.parse(line);
    console[record.level](record);
  } catch { /* Never replay a sink failure. */ }
}

// Only the private Server supplies an observation context. It counts but never prints the
// individual line. An ambiguous reply might have counted us: do not retry or print twice.
async function observe(env, observation, line) {
  let server, timer;
  try { server = env.SERVER.getByName('server'); }
  catch { publish(line); return; }
  try {
    const deadline = new Promise(resolve => { timer = setTimeout(() => resolve(false), 2000); });
    const emit = await Promise.race([server.httpProblem(observation), deadline]);
    if (emit === true) publish(line);
  } catch { /* Unknown commit. The operation has already returned. */ }
  finally { clearTimeout(timer); }
}

class FileRequestTooLarge extends Error {}

// Match Request::cookie: the first exact session pair. Never truncate a
// credential or a range into a different, valid one.
function fileMessage(get, key, fields) {
  const bounded = (value, limit) => {
    if (value?.length > limit) throw new FileRequestTooLarge();
    return value;
  };
  if (key === undefined) {
    fields.authorization = bounded(get('authorization'), 512);
    const session = get('cookie')?.split(';').find(pair => pair.trim().startsWith('__Host-moot_session='));
    fields.cookie = bounded(session?.trim(), 128);
  }
  if (fields.bytes) {
    fields.bytes.range = bounded(get('range'), 512);
    fields.bytes.if_range = bounded(get('if-range'), 512);
    fields.bytes.if_none_match = bounded(get('if-none-match'), 2048);
  }
  fields.address = bounded(get('cf-connecting-ip'), 64);
  return bounded(JSON.stringify(fields), 4096);
}

async function transfer(request, env, ctx, url, match) {
  const { site, max_upload } = settings(env);
  if (url.protocol !== 'https:' || url.origin !== site) return new Response(null, { status: 404 });
  const get = name => request.headers.get(name);
  if (request.method === 'GET' && (url.pathname === '/oidc/start' || url.pathname === '/oidc/callback')) {
    return providerRedirect(env, url, { site, cookie: get('cookie'), address: get('cf-connecting-ip'),
      user_agent: get('user-agent')?.slice(0, 600) });
  }
  if (match?.[1] && match[2] === 'events' && request.method === 'GET') {
    if (request.headers.get('upgrade')?.toLowerCase() !== 'websocket') {
      return failure(400, 'invalid', 'Open this address as a WebSocket.');
    }
    // Do not forward identity, lookup or routing headers supplied by the caller.
    const headers = new Headers({ upgrade: 'websocket' });
    if (get('cf-connecting-ip')) headers.set('x-moot-address', get('cf-connecting-ip'));
    for (const key of ['authorization', 'cookie', 'origin', 'sec-fetch-site']) {
      if (get(key) !== null) headers.set(key, get(key));
    }
    const opened = await env.SERVER.getByName('server').fetch(url.href, { headers });
    if (opened.status !== 200) return opened;
    // Refused, with the close that says why: a browser cannot read a status. The object need not hold this socket.
    const [client, socket] = Object.values(new WebSocketPair());
    socket.accept();
    socket.close(...await opened.json());
    return new Response(null, { status: 101, webSocket: client });
  }
  if (request.method === 'GET' || request.method === 'HEAD') {
    const file = /^\/([^/]+)\/files\/([^/]+)\/[^/]+$/.exec(url.pathname);
    if (!file) return new Response(null, { status: 404 });
    const head = request.method === 'HEAD';
    const key = url.searchParams.getAll('key').at(-1);
    let id;
    try { id = decodeURIComponent(file[2]); } catch { id = ''; }
    const message = fileMessage(get, key, { site, max_upload, workspace: file[1], op: 'file.download', bytes: { id, key, head } });
    const peer = body_peer(get('cf-connecting-ip'));
    const policy = page_policy(get('sec-fetch-mode'), get('accept'));
    const result = await finish(ctx, withBuffers(2 * message.length,
      () => env.SERVER.getByName('server').request(message), peer, reads));
    const response = typeof result === 'string' ? answer(null, ...unpack(result)) : result;
    if (response.status === 401 || response.status === 404) {
      // The native web app returns an empty 404 for a missing asset, never the shell.
      if (policy && file[1] === 'assets') {
        return new Response(null, { status: 404, headers: { 'cache-control': 'no-cache', ...pageHeaders } });
      }
      const page = policy && await finish(ctx, appPage(env, site, policy, response.status, head, peer));
      if (page) return page;
    }
    return head ? new Response(null, response) : response;
  }
  if (!match || request.method !== 'POST') return new Response(null, { status: 404 });
  if (match[1] && match[2] === 'files') {
    const last = name => url.searchParams.getAll(name).at(-1);
    const key = last('key');
    const raw = { key, length: get('content-length') };
    if (key === undefined) {
      raw.name = upload_name(last('name'));
      raw.width = last('width');
      raw.height = last('height');
    }
    const message = fileMessage(get, key, { site, max_upload, workspace: match[1], op: 'file.upload', raw,
      origin: get('origin'), fetch_site: get('sec-fetch-site'), content_type: get('content-type') });
    const peer = body_peer(get('cf-connecting-ip'));
    const send = () => env.SERVER.getByName('server').request(message, request.body);
    return answer(null, ...unpack(await finish(ctx, withBuffers(2 * message.length, send, peer))));
  }
  return new Response(null, { status: 404 });
}

// A rejected turn must not reset the object and cancel unrelated requests. No workspace calls
// back into Server. The lock spans the remote handoff, never a SQLite transaction.
export async function turn(ctx, work) {
  const result = await ctx.blockConcurrencyWhile(async () => {
    try { return { value: await work() }; } catch { return {}; }
  });
  if (!('value' in result)) throw new Error('Object unavailable');
  return result.value;
}

// One absolute deadline per handoff sequence. Only the raw Workspace RPC can outlive
// the gate. Rust and the code applying the reply must finish before the next turn.
const handoffBudget = 2000;
const startupBudget = 5000;
function handoffTime(deadline) {
  const left = deadline - Date.now();
  if (!Number.isSafeInteger(deadline) || left <= 0) throw new Error('Workspace unavailable');
  return left;
}

// Order both the change and any later handoff that can settle its repair or departure.
// Ordinary requests and stream reads must not turn into durable counter writes.
function ordered(command) {
  return command === 'Probe' || command === 'VerifyPurge' || command === 'Forget' ||
    !!(command.Initialize || command.Advance || command.Reconcile || command.Join || command.Directory ||
      command.Refresh?.commit || command.Push?.Expire || command.Call?.op === 'push.unsubscribe' ||
      command.SameMember || command.TokenWorks || command.Commit?.op === 'token.revoke' ||
      command.Create || command.CheckRoleLoss || command.ConfirmToken || command.UndoToken ||
      command.HandleOfBot || command.MayJoin || command.Commit?.op === 'invite.revoke');
}

function lastOrder(kv) {
  const value = kv.get('handoffOrder');
  if (value === undefined) return 0;
  if (!Number.isSafeInteger(value) || value <= 0) throw new Error('Invalid handoff order');
  return value;
}

function nextOrder(kv) {
  const next = lastOrder(kv) + 1;
  if (!Number.isSafeInteger(next)) throw new Error('Handoff order exhausted');
  kv.put('handoffOrder', next);
  return next;
}

let lastHealthCallWarning;

async function health(env, log, number, full, head) {
  let ok = !full;
  if (full) {
    const deadline = Date.now() + handoffBudget;
    let result;
    try { result = await handoffReply(deadline, () => env.SERVER.getByName('server').health(deadline)); }
    catch {
      // There is no Server sample to coalesce these failures. Bound the entry warning too.
      const now = Date.now();
      if (lastHealthCallWarning === undefined || now < lastHealthCallWarning || now - lastHealthCallWarning >= minute) {
        lastHealthCallWarning = now;
        result = 'server_call';
      }
    }
    if (typeof result === 'string') {
      try { publish(log.health_failed(result)); } catch { /* Keep the health answer. */ }
    }
    ok = result === true;
  }
  log.free(); // A monitoring poll is not a page request or a diagnostic observation.
  return new Response(head ? null : ok ? 'ok' : 'not well', { status: ok ? 200 : 503, headers: {
    ...pageHeaders, 'content-type': 'text/plain; charset=utf-8', 'cache-control': 'no-store', 'x-request-id': number,
  } });
}

async function handoffReply(deadline, call, startup) {
  const left = handoffTime(deadline);
  if (left > handoffBudget) throw new Error('Workspace unavailable');
  let timer;
  try {
    const timeout = new Promise((_, reject) => {
      timer = setTimeout(reject, startup?.left ?? left);
      if (startup) startup.done = spent => {
        if (timer === undefined || spent < 0 || spent >= startup.left) throw Error('Workspace unavailable');
        clearTimeout(timer);
        startup.spent = spent;
        deadline += spent;
        timer = setTimeout(reject, handoffTime(deadline));
        return deadline;
      };
    });
    const reply = await Promise.race([call(), timeout]);
    handoffTime(deadline);
    return reply;
  } finally { clearTimeout(timer); timer = undefined; }
}

// Only Server's verified workspace and user select a slot. Keep it through publication
// and cleanup, including when a cancelled transfer or a failed binding rejects.
async function withUploadSlot(active, { key, membership: { user } }, work) {
  const owner = `${key.id}/${key.stamp}/${user}`;
  const count = active.get(owner) ?? 0;
  const refused = upload_refusal(count);
  if (refused !== undefined) return refused;
  active.set(owner, count + 1);
  try { return await work(); }
  finally {
    const left = active.get(owner) - 1;
    if (left) active.set(owner, left);
    else active.delete(owner);
  }
}

// A page may need more files than can travel at once. Hand each released place to
// the oldest waiter. A timed-out waiter owns nothing and cannot consume a release.
async function downloadSlot(active, { key, membership: { user } }) {
  const owner = `${key.id}/${key.stamp}/${user}`;
  const slots = active.get(owner) ?? { count: 0, waiting: new Set() };
  const refused = download_refusal(slots.count);
  if (refused === undefined) {
    active.set(owner, slots);
    slots.count++;
  } else {
    // Four more waves of twenty let a page ask for a hundred pictures.
    if (slots.waiting.size >= 80) return refused;
    const ready = Promise.withResolvers();
    slots.waiting.add(ready);
    const timer = setTimeout(() => {
      if (slots.waiting.delete(ready)) ready.resolve(false);
    }, 30_000);
    const available = await ready.promise;
    clearTimeout(timer);
    if (!available) return refused;
  }
  return () => {
    const next = slots.waiting.values().next().value;
    if (next) {
      slots.waiting.delete(next);
      next.resolve(true);
    } else if (--slots.count === 0) active.delete(owner);
  };
}

// FixedLengthStream preserves the length through RPC. Hold the slot while backpressure
// stops the next write, and release it even when the reader cancels or R2 breaks off.
async function stream(body, output, release) {
  const reader = body.getReader(), writer = output.getWriter();
  let timer;
  const idle = Promise.withResolvers();
  const reset = () => {
    clearTimeout(timer);
    timer = setTimeout(idle.reject, minute);
  };
  async function copy() {
    reset();
    for (;;) {
      const { done, value } = await reader.read();
      if (done) return writer.close();
      if (value.byteLength) {
        await writer.write(value);
        reset();
      } else await new Promise(resolve => setTimeout(resolve, 0));
    }
  }
  try { await Promise.race([copy(), writer.closed, idle.promise]); }
  catch {
    reader.cancel().catch(() => {});
    writer.abort().catch(() => {});
  } finally {
    clearTimeout(timer);
    release();
  }
}

export class Server extends DurableObject {
  memory = new MemoryLease();
  #downloads = new Map();
  #uploads = new Map();
  #purging = new Set();

  #cold = true;
  #health;
  #invalidHealthDeadlineAt;

  constructor(ctx, env, sendProvider = request => fetch(request), keySink = [() => env, publish]) {
    super(ctx, env);
    this.deployment = env.VERSION?.id ?? '';
    this.site = settings(env).site;
    const configured = new ServerSettings(env, sendProvider && providerHttp(sendProvider));
    this.db = open(ctx.storage, 'server');
    this.pushes = new Pushes(this, turn);
    this.db.configure(configured, this.deployment);
    if (keySink) this.db.observe_keys(...keySink);
    this.streams = new Streams(ctx, this.db, () => this.sequence());
    // Only one deactivation or token revocation can be in flight under Server's gate. On a cold start,
    // resolve it before any reader, push check or new declaration can restore a word.
    this.departure = ctx.storage.kv.get('departure');
    const expiry = this.pushes.expiry(this.pushNow());
    if (this.departure || expiry !== Infinity) ctx.blockConcurrencyWhile(async () => {
      // A failed constructor would end every read. #plan arms the same expiry again after each request.
      if (expiry !== Infinity) try { await this.pushes.arm(expiry); } catch { /* as above */ }
      if (this.departure) await this.recoverDeparture().catch(this.#onlyMarker);
    });
  }

  sendPush = async request => {
    const response = await fetch(request);
    response.body?.cancel().catch(() => {});
    return response.status;
  };
  pushNow = () => Date.now();
  trackPushes = attempts => {
    for (const attempt of attempts) this.ctx.waitUntil(attempt);
  };

  beforeSend = async address => {
    const { key, looking } = await this.pushes.before(address);
    return JSON.stringify([key, looking]);
  };

  async recoverDeparture(send = this.sequence()) {
    const source = this.departure;
    const phase = this.#settled === source ? 'keep' : await this.db.probe_departure(source, send);
    this.finishDeparture(source, phase);
  }

  // The departure is settled, but storage does not let go of its marker. Nobody who reads can restore the word.
  // The marker stays, so that whoever makes a change, or a new object, settles it first.
  #settled;
  #onlyMarker = error => { if (this.#settled !== this.departure) throw error; };

  finishDeparture(source, phase) {
    if (this.departure !== source) throw new Error('Unexpected departure');
    if (phase !== 'keep') {
      const [key, target] = JSON.parse(source);
      this.streams.withdraw(key, target, phase === 'ended');
    }
    this.#settled = source;
    this.ctx.storage.kv.delete('departure');
    this.departure = this.#settled = undefined;
  }

  // The push coordinator asks once for a room, then for one recipient just before sending.
  looking = (key, now, only) => {
    const { presence } = this.streams;
    if (!presence.started) presence.snapshot(this.streams.readers(), null, now, true);
    return presence.looking(key, now, only);
  };

  health(deadline) {
    return turn(this.ctx, async () => {
      const at = Date.now();
      const cached = this.#health;
      if (cached && at >= cached.last && at - cached.at < minute) {
        cached.last = at;
        return cached.ok;
      }
      this.#health = undefined;
      const left = deadline - at;
      if (!Number.isSafeInteger(left) || left <= 0 || left > handoffBudget) {
        // No sample to cache when the entry and Server clocks disagree.
        if (this.#invalidHealthDeadlineAt !== undefined && at - this.#invalidHealthDeadlineAt < minute) return false;
        this.#invalidHealthDeadlineAt = at;
        return 'deadline';
      }

      // One watchdog for this whole turn, even if the clock stops. Race only the raw
      // RPC: Rust must finish under the gate, including on a timeout or clock reversal.
      let last = at, reversed = false, expired = false, timer;
      const timeout = new Promise(resolve => {
        timer = setTimeout(() => { expired = true; resolve(null); }, left);
      });
      const inTime = () => {
        const now = Date.now();
        reversed ||= !Number.isSafeInteger(now) || now < last;
        last = now;
        return !expired && !reversed && now < deadline;
      };
      let result = 'server_probe';
      try {
        result = await this.db.probe_health(async (id, message) => {
          if (!inTime()) return;
          const result = await Promise.race([this.handoff(id, message, deadline), timeout]);
          if (inTime()) return result?.reply;
        });
      } catch { /* Cache a failed sample too, including a lost reply. */ }
      finally { clearTimeout(timer); }
      if (!inTime()) result = reversed ? 'clock' : 'deadline';
      if (!reversed) this.#health = { at, last, ok: result === true };
      return result;
    });
  }

  // A new database and a waking object can spend seconds opening storage. Charge
  // only preparation to startup, never the command, its reply or a later handoff.
  handoff = async (id, message, deadline, order, startup) => {
    const stub = this.env.WORKSPACES.getByName(id);
    if (startup) {
      const began = Date.now();
      handoffTime(deadline);
      const until = began + startup.left;
      await stub.start(startup.key, until, startup.creating ? order : undefined);
      deadline = startup.done(Date.now() - began);
    }
    return stub.receive(message, deadline, order);
  };

  // A fixed repair deadline never gets an extension. In a request all starts
  // share one allowance, even when it asks several workspaces.
  sequence = deadline => {
    const budget = deadline ?? { left: startupBudget };
    return (id, message) => this.send(id, message, budget);
  };

  #recent = new Map();

  #rememberStart(id, failed) {
    this.#recent.delete(id);
    if (this.#recent.size >= 256) this.#recent.delete(this.#recent.keys().next().value);
    this.#recent.set(id, { at: Date.now(), failed });
  }

  send = async (id, message, budget) => {
    const [key, command] = JSON.parse(message);
    const now = Date.now();
    const deadline = typeof budget === 'number' ? budget : budget.deadline ??= now + handoffBudget;
    const creating = !!command.Initialize;
    const recent = this.#recent.get(id);
    const idle = now - (recent?.at ?? -Infinity);
    const cooling = recent?.failed && idle >= 0 && idle < 30_000;
    const startup = budget.left && id !== '0' && !cooling && (creating || idle < 0 || idle >= 10_000)
      ? { key, creating, left: budget.left } : null;
    try {
      const result = await handoffReply(deadline, () => {
        const order = id !== '0' && ordered(command) ? nextOrder(this.ctx.storage.kv) : undefined;
        return this.handoff(id, message, deadline, order, startup);
      }, startup);
      if (startup) {
        budget.left -= startup.spent;
        budget.deadline += startup.spent;
      }
      if (!cooling) this.#rememberStart(id, false);
      if (result.recheck) this.streams.changed.add(id);
      if (result.count) this.streams.publish(result.key, result.count);
      if (result.signal) {
        const { Typing, Presence, Pushes } = JSON.parse(result.signal);
        if (Typing) this.streams.typing = { key: result.key, ...Typing };
        if (Presence) this.streams.said = Presence;
        if (Pushes) this.pushes.note(result.key, Pushes);
      }
      return result.reply;
    } catch (error) {
      if (startup && startup.spent === undefined) this.#rememberStart(id, true);
      // A transport failure may have happened after commit, except on the private warning read.
      if (!command.DeliveryWarning) this.streams.changed.add(id);
      throw error;
    }
  };

  fetch(request) {
    const url = new URL(request.url);
    const match = /^\/([^/]+)\/api\/v1\/events$/.exec(url.pathname);
    if (!match || url.origin !== this.site || request.headers.get('upgrade')?.toLowerCase() !== 'websocket') {
      return new Response(null, { status: 404 });
    }
    return turn(this.ctx, async () => {
      await this.armCleanup();
      const result = await this.streams.open(request, url.origin, match[1], url.searchParams.getAll('since'));
      if (result instanceof Response) return result;
      if (result.close) return Response.json(result.close);
      if (result.status === 403) return failure(403, result.error.code, result.error.message);
      return answer(null, result.status, { error: result.error });
    });
  }

  webSocketMessage(socket, message) {
    const bytes = typeof message === 'string' ? new TextEncoder().encode(message).byteLength : message.byteLength;
    if (bytes > 4096) socket.close(1009, 'too large');
  }

  webSocketClose(socket, code, reason, clean) {
    if (!clean && socket.readyState === WebSocket.OPEN) socket.close(1001, 'restarting');
    return turn(this.ctx, () => this.streams.leave(socket));
  }

  webSocketError(socket) {
    socket.close(1001, 'restarting');
    return turn(this.ctx, () => this.streams.leave(socket));
  }

  async #remember(result) {
    try { return await result; }
    finally { this.memory.holdUntil(this.db.memory_until()); }
  }

  deliveryRun() {
    try { return this.db.delivery_run(this.env); } catch { return undefined; }
  }

  webhookActive(key) {
    const active = this.db.webhook_active(key);
    return active === true ? { active, run: this.deliveryRun() } : active;
  }

  async arm(access = false) {
    const next = this.pushNow() + minute;
    return this.streams.wakeAt(next, access ? { armAccess: next } : { arm: next });
  }

  // Only replace the temporary access guard. Preserve a pre-existing heartbeat or repair.
  async #plan(wake) {
    this.pushes.cancelStale();
    try {
      await this.pushes.arm(this.pushes.expiry(this.pushNow()));
      if (!wake) return; // A restore can start a scan even without an access change.
      const access = Math.min(wake.previous ?? Infinity, this.db.next_wake(false) ?? Infinity);
      const arm = this.#cold ? this.db.next_wake(true) : undefined;
      await this.streams.wakeAt(wake.earlier, { arm, access: access === Infinity ? null : access });
      this.#cold = false;
    } catch { /* Leave the durable retry in place. */ }
  }

  #checkSite(site) {
    if (site !== this.site || this.ctx.id.toString() !== this.env.SERVER.idFromName('server').toString()) {
      throw Error('Wrong server');
    }
  }

  #check(message) {
    const request = JSON.parse(message);
    this.#checkSite(request.site);
    return request;
  }

  warningCounts = what => what === 'pushes' ? this.ctx.storage.kv.get('push-totals') : this.providerCounts(what);

  providerCounts = (_, value) => {
    if (value === undefined) return this.ctx.storage.kv.get('providerCounts');
    this.ctx.storage.kv.put('providerCounts', value);
  };

  // Take the run under the gate, not after a deployment may have changed it during Fetch.
  async #providerObservation() {
    try {
      return await turn(this.ctx, () => {
        const bindings = this.diagnosticBindings();
        if (bindings) return this.db.provider_snapshot(bindings.env, bindings.sink, this.providerCounts);
      });
    } catch { /* An observation is never needed for sign-in. */ }
  }

  async redirect(message) {
    const { op } = this.#check(message);
    if (op !== '/oidc/start' && op !== '/oidc/callback') throw Error('Wrong route');
    // Take the state once, then let other calls run during discovery and code exchange.
    let send;
    const observation = await this.#providerObservation();
    const redirect = await this.#remember(this.db.provider_redirect(message, (...args) => send(...args)));
    if (redirect === null && !this.#cold) return null;
    return turn(this.ctx, async () => {
      if (redirect === null) {
        // A disabled provider can still be the first visit after a schema upgrade.
        if (this.#cold) await this.#plan(await this.arm(true));
        return null;
      }
      let wake;
      if (this.#cold || op === '/oidc/callback') {
        try { wake = await this.arm(true); } catch {
          observation?.free();
          return JSON.stringify([redirect.failed(), null]);
        }
      }
      if (observation) {
        // Discovery may have outlasted the earlier wake. No diagnostic failure can cancel the redirect.
        try { await this.armCleanup(); redirect.observe(observation); }
        catch { observation.free(); }
      }
      send = this.sequence(); // The handoff budget starts after the provider wait.
      try { return await redirect.finish(() => this.arm(), https); }
      finally {
        this.memory.holdUntil(this.db.memory_until());
        await this.#plan(wake);
        await this.streams.flush();
      }
    });
  }

  armCleanup() {
    const next = Date.now() + minute;
    return this.streams.wakeAt(next, { cleanup: next });
  }

  httpProblem(observation) {
    return turn(this.ctx, async () => {
      try { await this.armCleanup(); } catch { return true; }
      return this.db.record_http(observation, this.env) ?? true;
    });
  }

  recordWebhook(report, debugOnly) {
    return turn(this.ctx, async () => {
      const bindings = this.diagnosticBindings();
      if (!bindings) return;
      if (!debugOnly) await this.armCleanup(); // Debug has no repeat or budget to drain.
      this.db.record_webhook(report, bindings.env, bindings.sink);
    });
  }

  recordLost(key, rows) {
    return turn(this.ctx, async () => {
      await this.armCleanup();
      this.db.record_lost(key, rows, this.env, publish);
    });
  }

  async request(message, body, number, cli) {
    try { return await this.dispatch(message, body, undefined, number, cli); }
    finally { if (body && !body.locked) body.cancel().catch(() => {}); }
  }

  // One guarded turn for numbered operations, transfers and private adapters.
  requestTurn = async (message, dispatch, prepare) => {
    // Even an input refusal or a bad credential can leave committed debt. Storage that takes no
    // more writes has none to clean up: it refuses every change by itself and can still be read.
    let unarmed;
    try { await this.armCleanup(); } catch (error) { unarmed = error; }
    const send = this.sequence();
    const active = room => {
      const snapshot = this.streams.presence.snapshot(this.streams.readers(), null, Date.now(), true);
      return JSON.stringify(snapshot.active(JSON.parse(room)));
    };
    if (this.departure) {
      try { await this.recoverDeparture(send); }
      catch (error) { this.#onlyMarker(error); unarmed ??= error; }
    }
    let reads = false;
    const withdraw = (source, phase) => {
      if (phase === 'inactive') {
        const [key, user] = JSON.parse(source);
        return this.streams.withdraw(key, { user }, true);
      }
      if (phase === 'begin') {
        this.ctx.storage.kv.put('departure', source);
        this.departure = source;
        this.#settled = undefined;
        return;
      }
      this.finishDeparture(source, phase);
    };
    let wake, failedRepair;
    const arm = async access => {
      if (access) wake ??= await this.arm(true);
      else {
        try { await this.arm(); }
        catch (error) { failedRepair = true; throw error; }
      }
    };
    try {
      if (prepare) {
        message = await prepare(send);
        if (!message) { reads = true; return ''; } // MCP itself answered.
      }
      const request = this.#check(message);
      reads = looks(request.op);
      if (unarmed && !reads) throw unarmed;
      if (this.#cold || this.db.needs_access_alarm(request.op)) {
        try { await arm(true); } catch (error) { if (!reads) throw error; }
      }
      const reply = await dispatch(send, active, withdraw, arm, message, request.op);
      if (request.mcp_number && failedRepair) throw Error('Alarm unavailable');
      if (request.op !== 'server.info') return reply;
      // Receipt from the object that committed the configuration, not the ingress version.
      const fields = JSON.parse(reply);
      if (fields[0] === 200) fields[3] = this.deployment;
      return JSON.stringify(fields);
    } finally {
      try {
        await this.#plan(wake);
        if (this.departure && !(reads && this.#settled === this.departure)) await this.recoverDeparture(send);
        await this.streams.flush();
      } finally { this.memory.holdUntil(this.db.memory_until()); }
    }
  };

  incoming(head, bytes) {
    const { workspace, hash, address, number } = this.#check(head);
    return turn(this.ctx, async () => {
      await this.armCleanup();
      const send = this.sequence();
      if (this.departure) await this.recoverDeparture(send);
      const message = JSON.stringify({ workspace, hash, address, number, now: this.pushNow(), run: this.deliveryRun() });
      try { return await this.db.incoming(message, bytes, send, this.pushes.enabled ? this.beforeSend : undefined); }
      finally { await this.streams.flush(); }
    });
  }

  mcpSite(site, address, number) {
    this.#checkSite(site);
    return turn(this.ctx, async () => {
      await this.armCleanup();
      return this.db.mcp_site(address, number, this.sequence());
    });
  }

  diagnosticBindings = () => ({ env: this.env, sink: publish });

  async mcp(head, bytes, number) {
    const { site, ...fields } = this.#check(head);
    let completed, pending;
    try {
      const answer = await this.dispatch(null, undefined, async send => {
        const reply = await this.db.mcp(site, JSON.stringify(fields), bytes, number, send, this.diagnosticBindings()?.env);
        if (typeof reply === 'string') { completed = reply; return; }
        const [message, tool] = reply;
        pending = tool;
        return message;
      }, number);
      if (completed) return completed;
      const tool = pending;
      pending = undefined; // finish consumes the invocation, even on a malformed receipt.
      return Array.isArray(answer) ? tool.finish(...answer) : tool.finish(answer);
    } finally { pending?.free(); }
  }

  // MCP resolves the operation inside this same turn, before numbered admission.
  dispatch = async (message, body, prepare, number, cli) => {
    const received = Date.now();
    let uploadCookie, read;
    const first = await turn(this.ctx, () => {
      const admitted = Date.now();
      return this.requestTurn(message, (send, active, withdraw, arm, resolved, op) => {
        message = resolved;
        const before = this.pushes.enabled ? this.beforeSend : undefined;
        const defer = cookie => { uploadCookie = cookie; };
        const bindings = number && this.diagnosticBindings();
        if (!bindings) return this.db.request(message, send, active, before, withdraw, arm, defer);
        let measure = op === 'account.show' ? this.warningCounts : undefined;
        if (op === 'server.check') {
          measure = what => {
            if (what === 'connected') return this.streams.readers().length;
            if (what === 'pushes' || what === 'provider') return this.warningCounts(what);
            return this.ctx.storage.sql.databaseSize;
          };
          // A read may outlive the gate. Only the raw RPC, never a stream or repair update, can outlive it.
          read = checkReads();
          send = (id, command) => read(async () => {
            const deadline = Date.now() + handoffBudget;
            return (await handoffReply(deadline, () => this.handoff(id, command, deadline))).reply;
          });
        }
        const metadata = JSON.stringify({ number, cli: !!cli, http: true, producers: true, admission: [received, admitted] });
        return this.db.numbered_request(message, send, metadata, bindings.env, bindings.sink, [measure, arm, active, withdraw, defer, before]);
      }, prepare);
    });
    if (!read || typeof first === 'string') return this.finishRequest(message, body, first, uploadCookie);
    // Only the admitted Wasm continuation can supply prefixes. Recheck under the gate, even on a failed list.
    let sizes = '';
    try {
      sizes = JSON.stringify(await uploadSizes(JSON.parse(first.prefixes()), options => read(() => this.env.FILES.list(options))));
    } catch { /* No partial totals or provider errors. */ }
    return turn(this.ctx, () => first.finish(sizes, this.env));
  };

  finishRequest = async (message, body, first, uploadCookie) => {
    // Raw streams own a different continuation. Only numbered plans have a FileLog.
    let receipt = Array.isArray(first) && first[0] !== 'stream' ? first[2] : undefined;
    let metadata;
    const observe = (failedRefresh = false) => {
      if (!receipt) return;
      try {
        const env = this.diagnosticBindings()?.env;
        const log = receipt;
        receipt = undefined; // finish consumes the Wasm handle.
        metadata = log.finish(this.db, env, failedRefresh);
      } catch { /* A diagnostic cannot change a committed receipt. */ }
    };
    try {
      const reply = typeof first === 'string' ? first : await this.#transfer(message, body, first, observe);
      // A shared upload can still wait for cleanup after publication. Only refresh
      // after success, in the same terminal turn that observes the current policy.
      const wire = uploadCookie && JSON.parse(reply);
      const refresh = wire?.[0] === 200;
      if (receipt || refresh) {
        const current = await turn(this.ctx, () => {
          const renewed = refresh && this.db.refresh_file(uploadCookie);
          observe(renewed === undefined);
          return renewed;
        }).catch(() => false);
        if (current) wire[2] = uploadCookie;
      }
      const result = wire?.[2] ? JSON.stringify(wire) : reply;
      return metadata ? [result, metadata] : result;
    } finally { receipt?.free(); }
  };

  async #transfer(message, body, first, observe) {
    if (first[0] === 'stream') {
      const [, plan, incoming] = first;
      const [owner, uid] = JSON.parse(plan);
      const account = uid.join(',');
      const transfer = withBuffers(2 * (message.length + 2 * plan.length), () =>
        withUploadSlot(this.#uploads, owner, () => this.#upload(owner.key, incoming, body, account)), account);
      // Dropping the claim consumes or releases its address before we read the deadline.
      return finish(this.ctx, this.#remember(transfer.finally(() => incoming.free())));
    }
    if (first[0] === 'issued') return first[1];
    const confirm = (plan, bytes) => first[2]
      ? first[2].confirm(this.db, message, this.sequence(), plan, bytes)
      : this.db.finish_file(message, this.sequence(), plan, bytes);
    if (first[0] === 'download') {
      const budget = 2 * (message.length + 3 * first[1].length);
      const plan = JSON.parse(first[1]);
      const account = plan[0].account.join(',');
      return finish(this.ctx, withBuffers(budget, () => this.#download(message, plan, confirm, observe, account), account, reads));
    }
    if (first[0] !== 'stage') throw new Error('Invalid upload plan');

    // Hold the original request, serialized plan and parsed strings as UTF-16. Only
    // admission supplies the plan. No storage wait inside either object's turn.
    const [plan, content] = JSON.parse(first[1]);
    const account = plan.account.join(',');
    const transfer = withBuffers(2 * (message.length + 2 * first[1].length), async () => {
      return withUploadSlot(this.#uploads, plan, async () => {
        let file;
        try { file = await stageInline(this.env.FILES, plan.key, plan.checked, content, plan.digest, this.#stage(plan.key), account); }
        catch (error) {
          if (error instanceof StageRefused) return turn(this.ctx, () => this.db.inline_stage_refused(message));
          throw error;
        }
        const staged = JSON.stringify({ plan, ...file });
        // Re-run the unchanged request, including auth, routing, membership and token rights.
        const result = await turn(this.ctx, () => confirm(staged));
        if (typeof result === 'string') return result;
        if (result[0] !== 'discard') throw new Error('Invalid publication reply');
        if (file.name !== plan.checked) await this.#discard(plan.key, file);
        return result[1];
      });
    }, account);
    return finish(this.ctx, transfer);
  }

  #stage(key) {
    return async (name, digest) => {
      const message = JSON.stringify([key, { Stage: { name, digest } }]);
      const { Ok: intent, Err: refusal } = JSON.parse(await this.send(String(key.id), message, Date.now() + handoffBudget));
      // Only the workspace gate returns not_found. A missing or lost reply is not a refusal.
      if (refusal?.code === 'not_found') throw new StageRefused();
      if (!Number.isSafeInteger(intent) || intent < 1) throw new Error('Upload unavailable');
      return intent;
    };
  }

  async #discard(key, { name, intent }) {
    if (!await discardFresh(this.env.FILES, key, name)) return;
    const message = JSON.stringify([key, { Discarded: { name, intent } }]);
    try { await this.send(String(key.id), message, Date.now() + handoffBudget); } catch { /* The alarm can repeat this removal. */ }
  }

  async #upload(key, incoming, body, account) {
    const headers = incoming.headers();
    if (typeof headers === 'string') return headers;
    const bucket = this.env.FILES;
    let file, refused;
    const check = async () => {
      refused = await turn(this.ctx, () => incoming.check(this.sequence()));
      if (refused) throw Error('Upload ended');
    };
    try { file = await upload(bucket, key, body, ...headers, this.#stage(key), account, { check }); }
    catch (error) {
      if (refused) return refused;
      if (error instanceof StageRefused) return turn(this.ctx, () => incoming.stage_refused());
      return incoming.failure(error.message);
    }
    let discard = true;
    try {
      const metadata = JSON.stringify({ ...file, head: [...file.head] });
      const result = await turn(this.ctx, () => incoming.inspect(metadata, this.sequence()));
      if (typeof result === 'string') return result;
      const [checked] = result;
      const shared = checked !== null && await shareable(bucket, key, checked, file, account);
      // Once publication starts we can lose its reply. The fresh name is safe to remove
      // only if we published a different object or got a definite refusal.
      discard = shared;
      const published = await turn(this.ctx, () => incoming.publish(shared, this.sequence()));
      if (typeof published === 'string') return published;
      if (published[0] !== 'discard') throw new Error('Invalid publication reply');
      discard = true;
      return published[1];
    } finally {
      if (discard) await this.#discard(key, file);
    }
  }

  async #download(message, [source, delivery, error], recheck, observe, account) {
    const checked = JSON.stringify(source);
    const confirm = bytes => turn(this.ctx, async () => {
      const reply = await this.#remember(recheck(checked, bytes));
      observe(); // Still inside the inline reservation. A missing object instead finishes in finishRequest.
      return reply;
    });
    const bucket = this.env.FILES;
    if (!delivery) {
      // Room for incoming bytes, the Wasm copy, and the encoded answer and its serialization.
      if (!source.inline) return await present(bucket, source) ? confirm() : missing_download();
      return withBuffers(12 * source.file.size, async () => {
        const bytes = await downloadInline(bucket, source);
        return bytes ? confirm(bytes) : missing_download();
      }, account, reads);
    }
    const { status, start, count } = delivery;
    const headers = [...delivery.headers, ['referrer-policy', pageHeaders['referrer-policy']]];
    if (status === 304) return new Response(null, { status, headers });
    if (status === 416) return Response.json(error, { status, headers: [...headers, ['cache-control', 'no-store']] });
    const release = await downloadSlot(this.#downloads, source);
    if (typeof release === 'string') return release;
    let body, streaming = false;
    try {
      if (JSON.parse(message).bytes.head) {
        if (!await present(bucket, source)) return missing_download();
      } else {
        body = await downloadStream(bucket, source, start, count);
        if (!body) return missing_download();
      }
      const result = await confirm();
      if (typeof result !== 'string') throw new Error('Invalid read reply');
      if (JSON.parse(result)[0] !== 200) return result;
      if (!body) return new Response(null, { status, headers });
      const { readable, writable } = new FixedLengthStream(count);
      const response = new Response(readable, { status, headers });
      this.ctx.waitUntil(stream(body, writable, release));
      streaming = true;
      return response;
    } finally {
      if (!streaming) {
        body?.cancel().catch(() => {});
        release();
      }
    }
  }

  async alarm() {
    const { purges, pushes } = await this.repair(false);
    // Do not keep another alarm (including the heartbeat) waiting for R2.
    for (const work of purges) this.ctx.waitUntil(work);
    return this.trackPushes(pushes.map(attempt => this.pushes.attempt(attempt)));
  }

  drain() {
    const expiry = this.db.server_expiry(true);
    let due;
    try { due = this.db.due_diagnostics(this.env, publish); }
    catch { due = Date.now() + minute; } // A failed observation cannot postpone an earlier expiry.
    return due == null ? expiry : Math.min(expiry ?? Infinity, due);
  }

  async repairDirectory(deadline) {
    const view = this.db.with_actions(this.env, publish);
    try { return await view.repair(this.sequence(deadline), deadline); }
    finally { view.free(); }
  }

  repair = async (force = true) => {
    const plan = await turn(this.ctx, async () => {
      const storage = this.ctx.storage;
      const now = this.pushNow();
      // Each task keeps its own retry. Discover an older database on the first delivery.
      const { earlier, repair, due, clean, cleanup, accessDue, access } = await this.streams.wakeAt(now + 5000, { alarm: now, force });
      let nextAccess = access;
      if (accessDue) {
        try { nextAccess = this.db.expire_access(this.sequence(), BigInt(now)) ?? null; }
        catch { nextAccess = now + minute; }
        finally { this.pushes.cancelStale(); this.memory.holdUntil(this.db.memory_until()); }
        if (nextAccess !== null && nextAccess < now + 5000) await this.streams.wakeAt(nextAccess, { armAccess: nextAccess });
      }
      let result = { failed: false, sealed: [] };
      let next = repair, local = cleanup;
      if (clean) {
        try { local = this.drain() ?? null; }
        catch { local = now + minute; }
        // A clock correction or diagnostic batch can precede every remote retry.
        if (local != null && local < cleanup) await this.streams.wakeAt(local, { cleanup: local });
      }
      const expire = !force && await this.pushes.guard(now);
      const deadline = Date.now() + handoffBudget;
      if (due) {
        try {
          result = JSON.parse(await this.repairDirectory(deadline));
          if (!result.failed && !result.sealed.length) next = result.next;
        } catch { result.failed = true; }
      }
      if (due) {
        // A repaired creation can have added the first action since the local batch.
        const after = this.db.server_expiry(false);
        if (after != null) local = Math.min(local ?? Infinity, after);
      }
      const live = await this.streams.flush(true);
      const pushes = force ? [] : await this.pushes.plan(expire);
      if (!force && this.pushes.reviewWake() <= now && await this.pushes.review(now)) {
        // A service warning can create the first diagnostic deadline since drain().
        local = Math.min(local ?? Infinity, now + minute);
      }
      const pending = await this.pushes.schedule(now, !force);
      await this.streams.wakeAt(Math.min(earlier, live), { finish: next, cleaned: local, access: nextAccess, push: pending });
      await storage.sync();
      for (const attempt of pushes) this.pushes.running.set(attempt, new AbortController());
      return { ...result, deadline, pushes };
    });
    return { failed: plan.failed, pushes: plan.pushes, purges: plan.sealed.map(key => this.#purge(key, plan.deadline)) };
  };

  async #purge(key, deadline) {
    if (this.#purging.has(key.id)) return false;
    this.#purging.add(key.id);
    try {
      if (!await purgePage(this.env.FILES, key)) return false;
      // Leave the retry in place: a new earlier alarm may also have arrived during I/O.
      await turn(this.ctx, () => {
        // If R2 used the remaining budget, record the drain but leave Forget to the retry.
        return this.db.files_removed(this.sequence(deadline), JSON.stringify(key)).finally(async () => {
          await this.pushes.arm(this.pushes.expiry(this.pushNow()));
        });
      });
      return true;
    } catch { return false; } // The next alarm resumes from the last durable step.
    finally { this.#purging.delete(key.id); }
  }
}

const hooks = 'webhooks';
const counts = 'webhook-counts';

// Only an alarm removes events. Re-read the oldest row after one committed batch, not after each delete.
function eventWake(workspace, consuming, now) {
  const db = workspace.db;
  const [key, at] = JSON.parse(db.event_expiry() ?? '[]');
  if (!key || !owns(workspace, key.id)) return undefined;
  if (!consuming || at === null || at > now) return at;
  const lost = JSON.parse(db.expire_events(JSON.stringify(key), BigInt(now)));
  if (lost.length) workspace.eventsLost?.(key, lost);
  return JSON.parse(db.event_expiry() ?? '[]')[1] ?? null;
}

function delivery(workspace, now, claim, rejected) {
  const storage = workspace.ctx.storage;
  const state = storage.kv.get(hooks) ?? {};
  const events = eventWake(workspace, claim, now);
  let next = null;
  // Both expiry and the delivery scan can move cursors. Check ownership before either write.
  if (events === undefined) {
    if (state.schedule) storage.kv.delete(hooks);
    return { events: null, delivery: null, claims: [] };
  }
  let claims = [];
  // While another prefix is due, do not claim a delivery from it or search through
  // the rest of the expired backlog for a public event.
  const catchingUp = events !== null && events <= now;
  if (workspace.sendWebhook && !catchingUp) {
    const active = JSON.stringify([...workspace.sending.keys()]);
    const plan = JSON.parse(workspace.db.webhook_plan(state.schedule ?? '', BigInt(now), claim, active, rejected));
    for (const id of plan.cancel) workspace.sending.get(id)?.abort();
    state.schedule = JSON.stringify(plan.schedule);
    if (plan.wake !== null) next = Math.min(next ?? Infinity, plan.wake);
    if (plan.more) next = Math.min(next ?? Infinity, storage.kv.get('deadlines')?.delivery ?? Infinity, now + 100);
    claims = plan.claims;
  }
  if (state.schedule) storage.kv.put(hooks, state);
  return { events, delivery: next, claims };
}

// The trusted binding receives only one post and a cancellation signal. Only the status comes back.
async function sendPost(workspace, post, controller) {
  if (typeof post === 'string') return post; // Local policy or signing failure.
  let timer;
  try {
    const expired = new Promise(resolve => {
      timer = setTimeout(() => { resolve(null); controller.abort(); }, 10_000);
    });
    const status = await Promise.race([workspace.sendWebhook(post, controller.signal), expired]);
    if (controller.signal.aborted) return 'timeout';
    return Number.isInteger(status) && status >= 100 && status <= 599 ? { status } : 'other';
  } catch { return 'other'; } finally {
    clearTimeout(timer);
  }
}

// A close commits in Server before Advance reaches Workspace. Ask outside the
// Workspace turn, never while Server might be waiting for that turn to finish.
// Only false is definitive. Publication in progress, timeout and RPC failure all defer.
async function directoryActive(workspace, key) {
  let timer;
  try {
    const expired = new Promise(resolve => { timer = setTimeout(resolve, 10_000); });
    const active = workspace.env.SERVER.getByName('server').webhookActive(key);
    return await Promise.race([active, expired]);
  } catch { return undefined; } finally { clearTimeout(timer); }
}

async function attempt(workspace, db, claim) {
  const storage = workspace.ctx.storage;
  const controller = workspace.sending.get(claim.id);
  const handoff = workspace.handoff;
  const lost = events => {
    const key = JSON.parse(claim.key);
    workspace.eventsLost?.(key, [[key.id, claim.id, events]]);
  };
  let outcome, active;
  try {
    const first = await directoryActive(workspace, claim.key);
    active = first?.active ?? first;
    if (active === true) {
      const saved = storage.kv.get(hooks)?.schedule;
      if (!saved || db !== workspace.db) return;
      const site = settings(workspace.env).site;
      // Re-read the lease, lifecycle and current head after the wait. No await
      // between the final local decision and starting the POST.
      const began = workspace.now();
      const prepared = db.prepare_webhook(saved, JSON.stringify(claim), site, BigInt(began), lost,
        workspace.webhookCounts, workspace.reportWebhook, first?.run);
      if (prepared && !controller.signal.aborted) {
        const [tag, post] = JSON.parse(prepared);
        const answer = await sendPost(workspace, post, controller);
        const received = workspace.now();
        const last = await directoryActive(workspace, claim.key);
        active = last?.active ?? last;
        const run = first?.run === last?.run ? first?.run : undefined;
        if (active === true) outcome = JSON.stringify({ claim, tag, answer, began, received, run });
      }
    }
  } finally {
    workspace.sending.delete(claim.id);
  }
  await turn(workspace.ctx, async () => {
    if (db !== workspace.db) return;
    const state = storage.kv.get(hooks);
    if (outcome && state?.schedule) {
      // Lease validity is decided now, not at receipt.
      const now = BigInt(workspace.now());
      state.schedule = db.finish_webhook(state.schedule, outcome, settings(workspace.env).site, now,
        workspace.webhookCounts, lost, workspace.reportWebhook);
      storage.kv.put(hooks, state);
    }
    const rejected = active === false && handoff === workspace.handoff ? JSON.stringify(claim) : undefined;
    await schedule(workspace, undefined, rejected);
  });
}

function owns(workspace, id) {
  return Number.isSafeInteger(id) && id >= 0 && workspace.ctx.id.toString() ===
    workspace.env.WORKSPACES.idFromName(String(id)).toString();
}

// One contributor to the Workspace alarm. A stale alarm after a touch simply reads the new deadline.
function membershipExpiry(workspace, now, cleanup) {
  const [key, at] = JSON.parse(workspace.db.membership_expiry() ?? '[]');
  if (!key || !owns(workspace, key.id)) return null;
  if (!cleanup || at > now) return at;
  return workspace.db.expire_membership(JSON.stringify(key), BigInt(now)) ?? null;
}

// Keep absolute deadlines together with the alarm they select. A change can advance
// the guard, never consume a due batch or discard a displaced, unrelated wake.
const tasks = ['membership', 'uploads', 'expiry', 'events', 'delivery', 'other', 'guard'];
function wake(storage, now, deadlines, { consuming, collected, admission, deadline } = {}) {
  return storage.transaction(async tx => {
    const current = await tx.getAlarm();
    const saved = await tx.get('deadlines');
    if (deadline !== undefined) handoffTime(deadline);
    const state = { ...saved };
    if (current !== null && !tasks.some(task => current === state[task])) {
      state.other = current;
    }
    if (consuming) {
      for (const task of tasks) {
        if (state[task] <= now) delete state[task];
      }
    }
    // A fallback after a failed turn is not a paced continuation. An earlier retry
    // must still discover the batch that rolled back.
    if (admission && !deadlines) state.expiry = Math.min(state.expiry ?? Infinity, now + minute);
    else if (!deadlines) state.guard = Math.min(state.guard ?? Infinity, now + minute);
    else {
      if (!admission) delete state.guard;
      for (const [task, at] of Object.entries(deadlines)) {
        if (at === null) delete state[task];
        else if (task === 'expiry' && !collected) {
          // Garbage collection can wait a minute, but later traffic cannot keep pushing it out.
          state.expiry = Math.min(state.expiry ?? Infinity, at);
        }
        else if (at > now) state[task] = at;
        else state[task] = Math.min(state[task] ?? Infinity, now + (task === 'membership' ? 1000 : 100));
      }
    }
    const next = Math.min(...tasks.map(task => state[task] ?? Infinity));
    if (next !== (current ?? Infinity)) {
      if (next === Infinity) await tx.deleteAlarm();
      else await tx.setAlarm(next);
    }
    if (next === Infinity) {
      if (saved) await tx.delete('deadlines');
    } else if (tasks.some(task => saved?.[task] !== state[task])) {
      await tx.put('deadlines', state);
    }
    if (deadline !== undefined) handoffTime(deadline); // Roll back a slow prearm.
    // A due guard means the write may have committed without a new plan. Check
    // all tasks then, and discover any missing deadline on an older database.
    if (consuming) {
      const retry = saved?.guard <= now;
      return {
        expiry: retry || saved?.expiry == null || saved.expiry <= now,
        membership: retry || saved?.membership == null || saved.membership <= now,
        uploads: retry || saved?.uploads == null || saved.uploads <= now,
      };
    }
  });
}

async function schedule(workspace, cleanup, rejected) {
  const now = workspace.now();
  const membership = membershipExpiry(workspace, now, cleanup?.membership);
  const plan = take => JSON.parse(workspace.db.upload_plan(BigInt(now), take));
  let batch = plan(false);
  if (batch && (!owns(workspace, batch.key.id) || batch.key.id === 0)) batch = null;
  if (cleanup?.uploads && batch?.wake != null && batch.wake <= now) batch = plan(true);
  const { events, delivery: at, claims } = delivery(workspace, now, !!cleanup, rejected);
  const expiry = workspace.db.workspace_expiry(BigInt(now), !!cleanup?.expiry) ?? null;
  await wake(workspace.ctx.storage, now, { membership, expiry, events, delivery: at, uploads: batch?.wake ?? null }, { collected: cleanup?.expiry });
  await workspace.ctx.storage.sync();
  workspace.planned = true;
  return { batch, claims };
}

export class Workspace extends DurableObject {
  eventsLost = (key, rows) => {
    // Never await Server under the Workspace gate or repeat a committed cursor change.
    const record = async () => this.env.SERVER.getByName('server').recordLost(JSON.stringify(key), JSON.stringify(rows));
    this.ctx.waitUntil(record().catch(() => {}));
  };
  reportWebhook = (report, debugOnly) => {
    // Server can still be waiting for this Workspace. Never await it under the gate.
    const record = async () => this.env.SERVER.getByName('server').recordWebhook(report, debugOnly);
    this.ctx.waitUntil(record().catch(() => {}));
  };
  webhookCounts = (value, totals = false) => {
    const kv = this.ctx.storage.kv;
    const key = totals ? 'webhook-totals' : counts;
    if (value === undefined) return kv.get(key);
    if (value === '') kv.delete(key);
    else kv.put(key, value);
  };
  sendWebhook = async ({ url, headers, body }, signal) => {
    const response = await fetch(url, { method: 'POST', headers, body, redirect: 'manual', signal });
    response.body?.cancel().catch(() => {});
    return response.status;
  };
  sending = new Map();
  trackAttempts = attempts => {
    for (const work of attempts) this.ctx.waitUntil(work);
  };

  // An empty object has no durable high-water mark, including after deleteAll.
  // Only the very next dispatch after a negative probe may initialize it.
  #reservation;
  now = () => Date.now();

  tokenCalls = (user, value) => {
    const kv = this.ctx.storage.kv;
    const key = `token-calls:${user}`;
    if (value === undefined) return kv.get(key);
    if (value === '') kv.delete(key);
    else kv.put(key, value);
  };

  async alarm() {
    const plan = await turn(this.ctx, async () => {
      this.planned = false; // The platform gives up on an alarm that keeps failing. The next call must arm it again.
      const storage = this.ctx.storage;
      const prearm = () => wake(storage, this.now(), null, { consuming: true });
      if (!this.db) {
        if (isEmpty(storage)) return;
        // Consuming deadlines writes KV. Only a confirmed compatible stamp permits even a retry guard.
        try { this.db = open(storage, 'workspace'); }
        catch (error) {
          if (error?.retryOpen === true) await prearm();
          throw error;
        }
      }
      const due = await prearm();
      const { batch, claims } = await schedule(this, due);
      for (const claim of claims) this.sending.set(claim.id, new AbortController());
      return { batch, claims, db: this.db };
    });
    if (!plan) return;
    const { batch, claims, db } = plan;
    const attempts = this.trackAttempts(claims.map(claim => attempt(this, db, claim)));
    if (!batch?.removals.length) return attempts;
    try { await removeUploads(this.env.FILES, batch.key, batch.removals); }
    catch { return; } // The claim already armed its retry.
    await turn(this.ctx, async () => {
      if (db !== this.db) return;
      db.uploads_removed(JSON.stringify(batch.key), JSON.stringify(batch.removals), BigInt(this.now()));
      await schedule(this);
    });
    return attempts;
  }

  // No application command runs here. An empty database still needs the
  // immediately preceding negative probe before we may create its schema.
  start(key, deadline, order) {
    return turn(this.ctx, async () => {
      handoffTime(deadline);
      if (!owns(this, key.id)) throw Error('Wrong object');
      const storage = this.ctx.storage;
      if (order !== undefined) {
        if (this.#reservation?.order !== order - 1 || this.#reservation.key !== JSON.stringify(key) ||
            order <= lastOrder(storage.kv)) throw Error('Missing probe');
      } else if (this.db || isEmpty(storage)) return;
      this.db ??= open(storage, 'workspace');
      if (order !== undefined) await wake(storage, this.now(), null, { deadline });
    });
  }

  receive(message, deadline, order) {
    const received = Date.now();
    return turn(this.ctx, async () => {
      const admittedAt = Date.now();
      const wait = Number.isSafeInteger(received) && received >= 0 && Number.isSafeInteger(admittedAt)
        && admittedAt >= received ? admittedAt - received : undefined;
      // A newer projection may have cleared Server's repair mark while this RPC waited.
      handoffTime(deadline);
      const [key, command] = JSON.parse(message);
      if (!owns(this, key.id)) throw new Error('Wrong object');
      const storage = this.ctx.storage;
      const creating = Object.hasOwn(command, 'Initialize');
      const forgetting = command === 'Forget';
      const sequenced = key.id !== 0 && ordered(command);
      if (sequenced) {
        const probe = this.#reservation;
        if (!key.id || !Number.isSafeInteger(order) || order <= lastOrder(storage.kv) || (probe && order <= probe.order)) {
          throw new Error('Stale handoff');
        }
        this.#reservation = undefined;
        if (creating && (probe?.order !== order - 1 || probe.key !== JSON.stringify(key))) {
          throw new Error('Missing probe');
        }
      }
      // A lookup, restore or purge must not create a missing database.
      const empty = !this.db && isEmpty(storage);
      if (empty && !creating && key.id !== 0) {
        // Forget is issued only after the directory recorded successful removal of all files.
        if (forgetting) return { reply: JSON.stringify({ Ok: null }) };
        if (command === 'Probe') {
          this.#reservation = { key: JSON.stringify(key), order };
          return { reply: JSON.stringify({ Ok: false }) };
        }
        throw new Error('Missing workspace');
      }
      this.db ??= open(storage, 'workspace');
      // Only verified commands can introduce earlier cleanup. The gate spans the
      // prearm; check the deadline and repeat admission in the synchronous write.
      const profile = command.Directory?.pending.change.Profile;
      const directory = profile ? profile.changes_avatar || profile.changes_profile : command.Directory;
      const unsubscribe = command.Call?.op === 'push.unsubscribe';
      const verified = key.id !== 0 && (command.Call || command.Join) && this.db.event_guard(message);
      const changing = key.id !== 0 && (creating || command.Advance || command.Reconcile || command.Create || command.UndoToken || command.Commit ||
        directory || command.Stage || command.Discarded || command.Call?.staged || command.Send ||
        command.Push?.Message || (command.Post && command.Post.notification !== 'Failed') || (verified && !unsubscribe));
      // An ordered unsubscribe must not await after the fence. Other initial calls
      // prearm after identifying the caller in Rust, without a second charge.
      const writing = changing || command.Directory || (verified && unsubscribe);
      if (writing) {
        try { await wake(storage, this.now(), null, { deadline, admission: !changing }); }
        catch (error) {
          if (!command.Post) throw error;
          // Record the failed prearm without permitting the post to commit.
          command.Post.notification = 'Failed';
          message = JSON.stringify([key, command]);
        }
      }
      handoffTime(deadline);
      // Keep the fence outside the command's SQL transaction, even for rolled-back reads.
      if (sequenced) storage.kv.put('handoffOrder', order);
      let reply, signal, count, check, armed = false;
      const prearm = async () => {
        if (changing) return;
        try {
          await wake(storage, this.now(), null, { deadline, admission: true });
          armed = true;
        } catch (error) {
          if (!looks(command.Call?.op)) throw error;
          this.planned = false; // The call can still be counted. Plan its cleanup after it, or with the next one.
        }
        handoffTime(deadline);
      };
      const measure = command.CheckDatabase ? () => storage.sql.databaseSize : undefined;
      try { [reply, signal] = await this.db.receive(message, this.tokenCalls, this.webhookCounts, BigInt(this.now()), prearm, measure, wait, this.reportWebhook); }
      finally { [count, check] = this.db.take_changes(); }
      // Neither a health probe nor a non-member warning read schedules work, even after eviction.
      if (command === 'Health' || command.DeliveryWarning) return { reply };
      const recheck = check || Object.hasOwn(command, 'Advance');
      const result = JSON.parse(reply);
      if (command === 'Probe' && result.Ok === false) this.#reservation = { key: JSON.stringify(key), order };
      const ok = Object.hasOwn(result, 'Ok');
      if (ok && command.Commit?.op === 'webhook.delete' && (result.Ok?.answer ?? result.Ok)?.Ok) {
        this.sending.get(command.Commit.checked.input.webhook_id)?.abort();
      }
      if (ok && command.Advance?.closed) {
        for (const controller of this.sending.values()) controller.abort();
      }
      const bootstrap = command.Push?.Expire?.Scan?.after === 0;
      if (ok && (creating || command.Advance || command.Reconcile || bootstrap)) {
        // Invalidate outstanding refusals even on a same-generation handoff.
        // Clear a durable suspension before replanning so the guard can recover it.
        this.handoff = Symbol();
        const state = storage.kv.get(hooks);
        if (state?.schedule && JSON.parse(state.schedule).suspended) {
          delete state.schedule;
          storage.kv.put(hooks, state);
        }
      }
      const admitted = ok && result.Ok !== null && result.Ok !== false && (result.Ok?.answer ?? result.Ok)?.Ok !== 'NoMembership' &&
        (!command.Mine || result.Ok[0] !== null) && (!command.Listen || result.Ok.some(answer => answer?.Admitted));
      const attached = command.Call?.op === 'message.send' && result.Ok?.answer?.Ok?.Answer?.files?.length;
      if (ok && bootstrap) await schedule(this);
      else if (!changing && !attached && this.planned && (writing || armed)) {
        // A charge cannot cancel or advance an interrupted transfer's independent guard.
        try {
          const now = this.now();
          const expiry = this.db.workspace_expiry(BigInt(now), false) ?? null;
          await wake(storage, now, { expiry }, { admission: true });
        } catch { this.planned = false; } // The admission guard is durable.
      } else if (writing || armed || attached || (!this.planned && admitted && key.id !== 0 && !forgetting)) {
        try { await schedule(this); }
        catch {
          this.planned = false;
          // Never turn a committed result into a retry. Writes already armed recovery.
          if (!writing && !armed) {
            try { await wake(storage, this.now()); } catch { /* Retry after the next admission. */ }
          }
        }
      }
      if (!ok) return { reply, recheck, count, key };
      if (forgetting) {
        await storage.deleteAlarm();
        handoffTime(deadline);
        await storage.deleteAll();
        this.db?.free();
        this.db = undefined;
        this.planned = false;
      }
      return { reply, recheck, count, key: count || signal ? key : undefined, signal };
    });
  }
}
