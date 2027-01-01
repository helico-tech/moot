// Local workerd only. The first calls use the real objects and fixture session, including a workspace hop.
import worker from './worker.mjs';

export async function checkLog(env) {
  const secret = 'not-a-real-secret';
  const headers = { origin: env.MOOT_URL, cookie: '__Host-moot_session=not-a-real-session-ana',
    'content-type': 'application/json', 'user-agent': secret, 'x-request-id': '7k2m9xqd', 'cf-connecting-ip': '192.0.2.199' };
  const debug = { MOOT_LOG: 'error,http=debug', MOOT_LOG_SLOW: 'off' };
  const slow = { ...debug, MOOT_LOG_SLOW: '1ms' };
  const saved = {}, lines = [], results = [];
  const call = async (path, settings, body = '{}', extra = {}) => {
    const request = new Request(env.MOOT_URL + path + '?' + secret, { method: 'POST', headers: { ...headers, ...extra }, body });
    const response = await worker.fetch(request, { ...env, ...settings });
    const number = response.headers.get('x-request-id');
    if (number === '7k2m9xqd') throw Error('A client cannot choose the request number');
    if (response.status >= 400 && response.body && (await response.json()).error.request !== number) {
      throw Error('A refusal needs the same request number as its header');
    }
    results.push({ status: response.status, number, lines: lines.splice(0) });
  };
  // Private fault injection, never a deployment setting or a request parameter.
  const delayed = reply => ({ getByName: () => ({ async request() {
    await new Promise(resolve => setTimeout(resolve, 12));
    if (!reply) throw Error(secret);
    return JSON.stringify([reply[0], JSON.stringify(reply[1])]);
  } }) });
  try {
    for (const level of ['debug', 'info', 'warn', 'error', 'log']) {
      saved[level] = console[level];
      console[level] = (...args) => lines.push([level, ...args]);
    }
    await call('/api/v1/account.show', {});
    await call('/api/v1/account.show', { MOOT_LOG: 'debug,http=info' });
    await call('/harbour/api/v1/channel.show', debug, '{"channel":"general"}');
    await call('/api/v1/account.show', debug, JSON.stringify({ [secret]: secret }));
    await call('/api/v1/account.show', debug, '{}', { cookie: '' });
    await call('/' + secret + '/api/v1/' + secret, debug, '{}', { authorization: 'Bearer ' + secret });
    await call('/api/v1/server.info', debug, secret.repeat(16_000));
    await call('/' + secret, debug);
    await call('/api/v1/account.show', { ...slow, SERVER: delayed([400, { error: { code: 'invalid', message: secret } }]) });
    await call('/api/v1/account.show', { ...slow, SERVER: delayed([500, { error: { code: 'internal', message: secret } }]) });
    await call('/api/v1/account.show', { ...slow, SERVER: delayed(null) });
    await call('/api/v1/account.show', { ...debug, SERVER: delayed([400, { error: { code: secret, field: 'limit', message: secret } }]) },
      '{}', { authorization: 'Bearer ' + secret, 'user-agent': 'moot/' + secret });
    await call('/api/v1/account.show', { MOOT_LOG: secret });
    await call('/api/v1/account.show', { MOOT_LOG: 'error', SERVER: delayed(null) });
    let dispatched = false;
    const local = { ...env, ...debug, SERVER: { getByName() { dispatched = true; throw Error(secret); } } };
    const get = await worker.fetch(new Request(env.MOOT_URL + '/test/api/v1/message.send', { headers }), local);
    const number = get.headers.get('x-request-id'), { error } = await get.json();
    if (error.code !== 'no_operation' || error.request !== number) throw Error('Expected a numbered method refusal');
    results.push({ status: get.status, number, lines: lines.splice(0) });

    // Exercise the real getrandom import with a partially written buffer. No switch in the Worker.
    const request = new Request(env.MOOT_URL + '/api/v1/account.show', { method: 'POST', headers, body: secret });
    const original = Object.getOwnPropertyDescriptor(crypto, 'getRandomValues');
    let failed;
    try {
      Object.defineProperty(crypto, 'getRandomValues', { configurable: true, value(bytes) {
        bytes.fill(123, 0, 4);
        throw Error(secret);
      } });
      failed = await worker.fetch(request, local);
    } finally {
      if (original) Object.defineProperty(crypto, 'getRandomValues', original);
      else delete crypto.getRandomValues;
    }
    const randomFailure = { status: failed.status, number: failed.headers.get('x-request-id'), body: await failed.json(),
      lines: lines.splice(0), dispatched };
    return Response.json({ results, randomFailure });
  } finally {
    Object.assign(console, saved);
  }
}

// A private fixture can vary the entry independently of the Server and inspect the RPC envelope.
// Move only the timer callback to its deadline. Restore the admission and alarm clocks first.
export function bodyTimer(timer, deadlines) {
  return (fn, ms, ...args) => {
    deadlines?.push(ms);
    if (ms !== 4000) return timer(fn, ms, ...args);
    return timer(() => {
      const clock = Date.now;
      Date.now = () => clock() + ms;
      try { fn(...args); } finally { Date.now = clock; }
    }, 10);
  };
}

export async function capture(request, env) {
  const lines = [], saved = {};
  let extra = null, dispatches = 0, cancelled = false, wire, sent, returned = false, lateAfterResponse;
  const tasks = [], observations = [];
  let late;
  const fault = request.headers.get('x-check-observation');
  const read = request.headers.get('x-check-read');
  const timer = globalThis.setTimeout;
  const entry = { ...env, MOOT_LOG: request.headers.get('x-check-log'), MOOT_LOG_SLOW: request.headers.get('x-check-slow') ?? 'off',
    VERSION: { id: request.headers.get('x-check-entry') },
    SERVER: { getByName: name => ({ async httpProblem(data) {
      observations.push(JSON.parse(data));
      if (fault === 'defer') return false;
      const server = env.SERVER.getByName(name);
      if (fault === 'bad') data = JSON.stringify({ ...JSON.parse(data), account: 777 });
      if (fault === 'version') await server.serverVersion('00000000-0000-4000-8000-000000000002');
      const pending = server.httpProblem(data);
      if (fault === 'late') {
        late = pending.then(async decision => {
          await new Promise(resolve => timer(resolve, 50));
          lateAfterResponse = returned;
          return decision;
        });
        return late;
      }
      const decision = await pending;
      if (fault === 'reject') throw Error('not-a-real-secret');
      return decision;
    }, async mcp(...args) {
      dispatches++;
      const reply = await env.SERVER.getByName(name).mcp(...args);
      if (request.headers.has('x-check-lost')) throw Error('not-a-real-secret');
      const result = JSON.parse(reply);
      wire = result.body;
      if (result.diagnostics) [extra] = JSON.parse(result.diagnostics);
      if (request.headers.has('x-check-delay')) await new Promise(resolve => setTimeout(resolve, 12));
      return reply;
    }, async request(...args) {
      dispatches++;
      const message = JSON.parse(args[0]);
      sent = { bytes: message.body?.length, oversized: message.oversized };
      const reply = await env.SERVER.getByName(name).request(...args);
      if (request.headers.has('x-check-lost')) throw Error('not-a-real-secret');
      if (fault === 'binding') entry.SERVER.getByName = () => { throw Error('not-a-real-secret'); };
      const [encoded, diagnostics] = Array.isArray(reply) ? reply : [reply];
      const tuple = JSON.parse(encoded);
      if (tuple[0] === 200) wire = tuple[1];
      extra = diagnostics ? JSON.parse(diagnostics)[0] : tuple[5] ?? null;
      if (extra && request.headers.has('x-check-stale')) {
        extra[2] = Date.now() - 1;
        return JSON.stringify(tuple);
      }
      if (request.headers.has('x-check-delay')) await new Promise(resolve => setTimeout(resolve, 12));
      return reply;
    } }) } };
  try {
    for (const level of ['debug', 'info', 'warn', 'error', 'log']) {
      saved[level] = console[level];
      console[level] = record => lines.push(record);
    }
    if (read) {
      // Supply a complete, actionable JSON prefix, then fail or stall before EOF.
      const bytes = new Uint8Array(await request.arrayBuffer());
      let first = true;
      const body = new ReadableStream({
        pull(controller) {
          if (first) { first = false; controller.enqueue(bytes); }
          else if (read === 'slow') return new Promise(resolve => timer(() => { controller.close(); resolve(); }, 250));
          else if (read === 'broken') controller.error(Error('not-a-real-secret'));
          else return new Promise(() => {});
        },
        cancel() { cancelled = true; },
      });
      request = new Request(request.url, { method: request.method, headers: request.headers, body });
      if (read === 'stall') globalThis.setTimeout = bodyTimer(timer);
    }
    if (fault === 'late') globalThis.setTimeout = (fn, ms, ...args) => timer(fn, ms === 2000 ? 10 : ms, ...args);
    const pending = worker.fetch(request, entry, { waitUntil(task) { tasks.push(task); } });
    const response = await pending;
    returned = true;
    const text = await response.text();
    await Promise.all(tasks);
    if (late) await late;
    if (wire != null && text !== wire) throw Error('Changed a successful Rust response');
    return Response.json({ status: response.status, number: response.headers.get('x-request-id'),
      retry: response.headers.get('retry-after'), body: text ? JSON.parse(text) : null, lines, extra,
      dispatches, renewed: response.headers.has('set-cookie'), retained: tasks.includes(pending), cancelled, sent, observations, lateAfterResponse });
  } finally {
    globalThis.setTimeout = timer;
    Object.assign(console, saved);
  }
}
