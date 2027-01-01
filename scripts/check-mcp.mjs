// These calls use the directory and Workspace databases, never the wire fixture's answers.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { fixture } from './check-routing.mjs';

const site = 'https://moot.example';
const serverRead = { authorization: 'Bearer moot_server_not-a-real-token' };
const serverManage = { authorization: 'Bearer moot_server_not-a-real-manage' };
const read = { authorization: 'bEaReR  moot_not-a-real-token' };
const manage = { authorization: 'Bearer moot_not-a-real-manage' };
const cookie = { origin: site, cookie: '__Host-moot_session=not-a-real-session-ana' };
const forged = { principal: { Session: { id: 1 } }, command: 'Forget', approved: true, request: '00000000',
  op: 'workspace.delete', workspace: 'harbour', number: '00000000', key: { id: 1 } };
const list = { jsonrpc: '2.0', method: 'tools/list', id: 1 };
const invoke = (name, args = {}) => ({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } });

export async function admission(mf, exact, wire) {
  const { server, call, team } = await fixture(mf);
  const buffers = await mf.dispatchFetch(site + '/', { headers: { 'mcp-buffers': 'yes' } });
  const busy = [503, 'unavailable', true];
  assert.deepEqual(await buffers.json(), { noRead: busy, noRpc: busy, normal: [200, null, false], reads: 2, dispatches: 1, held: true });
  console.log('PASS: shared MCP buffer limit before reading and dispatch, held through RPC and fully released');
  const numbers = new Set();
  async function send(address, who, message, status = 200, method = 'POST') {
    const path = address ? `${address}/mcp` : 'mcp';
    const defaults = [['content-type', 'application/json'], ['accept', 'application/json, text/event-stream'],
      ['x-request-id', '00000000'], ['x-moot-user', '1'], ['x-moot-account', '11']];
    const supplied = Array.isArray(who) ? who : Object.entries(who);
    const headers = defaults.filter(([name]) => !supplied.some(([key]) => key.toLowerCase() === name)).concat(supplied);
    const body = typeof message === 'string' ? message : JSON.stringify(message);
    const reply = await mf.dispatchFetch(`${site}/${path}`, { method, headers, body: method === 'GET' ? undefined : body });
    const text = await reply.text();
    assert.equal(reply.status, status, `${path}: ${text.slice(0, 512)}`);
    assert.equal(reply.headers.get('www-authenticate'), status === 401 ? 'Bearer' : null);
    assert.equal(reply.headers.get('set-cookie'), null);
    const number = reply.headers.get('x-request-id');
    assert.match(number, /^[0-9a-hjkmnp-tv-z]{8}$/);
    assert.ok(!numbers.has(number) && number !== '00000000');
    numbers.add(number);
    assert.doesNotMatch(text, /not-a-real-(token|session|manage)|private (action|storage|Server) failure/);
    if (status === 406) return assert.match(text, /^Not Acceptable:/);
    if (!text || status === 405) return;
    const value = exact(text);
    if (status === 429) {
      assert.ok(value.error.retry_after > 0);
      assert.equal(reply.headers.get('retry-after'), String(value.error.retry_after));
    } else assert.equal(reply.headers.get('retry-after'), null);
    if (value.error?.request) assert.equal(value.error.request, number);
    if ([401, 403, 413, 503].includes(status)) assert.equal(value.error.request, number);
    if (value.result?.isError) {
      assert.equal(value.result.structuredContent.error.request, number);
      assert.deepEqual(exact(value.result.content[0].text), value.result.structuredContent);
    }
    return value;
  }
  async function stream(address, who, mode, status) {
    const path = address ? `${address}/mcp` : 'mcp';
    const headers = { 'x-check-stream': mode, 'x-request-id': '00000000', 'content-type': 'application/json',
      accept: 'application/json, text/event-stream', ...who };
    const response = await mf.dispatchFetch(`${site}/${path}`, { method: 'POST', headers, body: JSON.stringify(list) });
    const text = await response.text();
    assert.equal(response.status, 200, `${path} ${mode}: ${text.slice(0, 256)}`);
    const check = JSON.parse(text);
    assert.equal(check.status, status, text);
    assert.deepEqual(check.deadlines, status === 403 ? [] : [4000]);
    assert.deepEqual([check.locked, check.cancelled, check.dispatches], [false, status === 400 && mode === 'stall', status === 401 ? 1 : 0]);
    assert.deepEqual([check.kind, check.cache, check.challenge], ['application/json', 'no-store', status === 401 ? 'Bearer' : null]);
    assert.match(check.number, /^[0-9a-hjkmnp-tv-z]{8}$/);
    assert.ok(!numbers.has(check.number) && check.number !== '00000000');
    numbers.add(check.number);
    const body = JSON.parse(check.result);
    if (status === 401) return assert.equal(body.error.request, check.number);
    const forbidden = status === 403;
    assert.deepEqual(body, { error: { code: forbidden ? 'forbidden' : 'invalid',
      message: forbidden ? 'This request came from another site.' : 'The request broke off.',
      field: null, retry_after: null, open_url: null, question: null, expires_at: null, prove: null, about: null,
      request: check.number } });
  }
  async function tool(address, who, name, args = {}, code) {
    const { result } = await send(address, who, invoke(name, args));
    assert.equal(result.isError, !!code, name + ': ' + result.content[0].text);
    const answer = result.structuredContent;
    if (code) assert.equal(answer.error.code, code, name);
    return code ? answer.error : answer;
  }
  assert.equal((await tool('', {}, 'server_info')).needs_setup, true);
  await server.seed();
  await server.seedMcp();
  await wire(mf, true);
  assert.equal(await server.repairWake() !== null, false, 'discovery and reads do not need directory repair');
  const create = { name: 'Team harbour', address: 'harbour' };
  const mutation = invoke('workspace_create', create);
  await server.faultAt('repair alarm');
  await send('', serverRead, list);
  await send('', read, mutation, 401);
  await tool('', serverManage, 'account_show');
  await tool('', serverManage, 'workspace_delete', { address: 'harbour' }, 'not_found');
  await tool('', serverManage, 'workspace_create', { ...create, approved: true }, 'invalid');
  await tool('', cookie, 'workspace_create', create, 'unauthorized');
  assert.equal(await server.usedToken('check'), null);
  await tool('', { ...cookie, ...serverRead }, 'workspace_create', create, 'forbidden');
  assert.equal(await server.info('harbour'), undefined);
  assert.ok(await server.usedToken('check')); // a resolved server tool, even on refusal
  async function unavailable() {
    const { error } = await send('', serverManage, mutation, 503);
    assert.equal(error.code, 'unavailable');
    assert.equal(error.message, 'That didn’t work. Try again.');
    assert.equal(await server.info('harbour'), undefined, 'no reservation before the repair alarm');
    assert.equal(await server.repairWake() !== null, false);
  }
  await unavailable();
  // The same fault must still be in memory. An uncaught rejection inside the gate would reset the object.
  await unavailable();
  await server.faultAt('Server RPC');
  await unavailable();
  await server.faultAt(null);
  assert.equal((await tool('', serverManage, 'workspace_create', create)).id, 1n);
  assert.equal(await server.repairWake() !== null, true, 'admitted workspace creation needs directory repair');
  console.log('PASS: MCP skips needless alarms, contains a rejected alarm and redacts an outer Server RPC failure');
  assert.equal((await server.info('harbour')).actions, 1);
  assert.equal((await tool('', serverRead, 'account_show')).workspaces[0].address, 'harbour');
  const workspace = team(1);
  await workspace.seed();
  const url = `${site}/harbour/invite#not-a-real-invite`;
  assert.equal((await tool('', {}, 'invite_show', { url })).me, 'none');
  await call('invite.join', { url }, { ...cookie, cookie: '__Host-moot_session=not-a-real-session-ben' });
  await workspace.seedWebhookOperations(Date.now() + 86_400_000);
  await workspace.seedMcpMember();
  const tooMuch = ' '.repeat(256 * 1024 + 1);
  for (const [address, good, wrong, name] of [['', serverRead, read, 'account_show'], ['harbour', read, serverRead, 'channel_show']]) {
    const page = site + (address ? '/harbour/settings/tokens' : '/account/tokens');
    for (const mode of ['stall', 'error']) {
      await stream(address, { ...wrong, origin: 'https://other.example' }, mode, 403);
      await stream(address, wrong, mode, 400);
      await stream(address, good, mode, 400);
    }
    await stream(address, wrong, 'complete', 401);
    const repeated = [['origin', 'null'], ['origin', site]];
    await send(address, [...repeated, ...Object.entries(good)], list, 403);
    await send(address, [...repeated, ...Object.entries(wrong)], list, 403);
    await send(address, [...repeated, ...Object.entries(wrong)], tooMuch, 403);
    for (const origin of ['null', site + '.evil.example', 'https://other.example', `null, ${site}`, `${site}, null`]) {
      await send(address, { ...good, origin }, list, 403);
      await send(address, { ...wrong, origin }, tooMuch, 403);
    }
    await send(address, wrong, tooMuch, 413);
    await send(address, { ...good, accept: '*/*' }, list, 406);
    for (const bad of [wrong, { authorization: 'Bearer' }, { authorization: 'Bearer not-a-real-session-ana' }]) {
      for (const verb of ['POST', 'GET']) {
        const refusal = await send(address, { ...cookie, ...bad, accept: '*/*' }, '{', 401, verb);
        assert.equal(refusal.error.open_url, page);
      }
    }
    for (const who of [cookie, {}, { ...cookie, authorization: 'Basic ignored' }]) {
      assert.equal((await tool(address, who, name, forged, 'unauthorized')).open_url, page);
    }
    // Native compares host and port, not scheme: TLS can end at a proxy.
    for (const origin of ['https://MOOT.EXAMPLE', 'http://moot.example']) {
      assert.ok((await send(address, { ...good, origin }, list)).result.tools.length > 10);
    }
    await send(address, good, '', 405, 'GET');
    const unknown = await send(address, good, invoke(address ? 'account_show' : 'channel_show'));
    assert.equal(unknown.error.code, -32602n);
  }
  console.log('PASS: MCP origin before body, stalled and rejected streams before bearer lookup, complete numbered errors in both scopes');
  assert.equal(await workspace.usedToken('check'), null);
  assert.equal((await tool('missing', {}, 'server_info')).needs_setup, false);
  const absent = await tool('missing', cookie, 'channel_show', {}, 'unauthorized');
  assert.equal(absent.open_url, `${site}/missing/settings/tokens`);
  assert.equal((await send('missing', read, list, 401)).error.open_url, absent.open_url);
  assert.equal(await server.lastLookup(), '0:McpBearer');
  await server.faultAt('before McpBearer');
  assert.equal((await send('harbour', read, list, 503)).error.code, 'unavailable');
  await server.faultAt(null);
  console.log('PASS: MCP origin, size, bearer-only identity, anonymous tools, wrong scope, missing workspace and numbered refusals');

  const before = await workspace.webhookEffects();
  const remove = { webhook_id: 1, sure: true };
  const deletion = invoke('webhook_delete', remove);
  Object.assign(deletion, forged);
  Object.assign(deletion.params, forged);
  const denied = await send('harbour', { ...cookie, ...read }, deletion);
  assert.equal(denied.result.structuredContent.error.code, 'forbidden');
  const member = { authorization: 'Bearer moot_not-a-real-member' };
  await tool('harbour', member, 'webhook_delete', remove, 'forbidden');
  await tool('harbour', member, 'channel_show', { channel: 'plans' }, 'not_found');
  assert.equal(await workspace.usedToken('check'), null); // Workspace refused before the handler
  assert.equal((await tool('harbour', read, 'server_info')).needs_setup, false);
  const used = await workspace.usedToken('check');
  assert.ok(used);
  assert.equal((await tool('harbour', read, 'channel_show', { channel: 'plans' })).name, 'plans');
  assert.equal(await workspace.usedToken('check'), used);
  await send('harbour', manage, { ...deletion, id: undefined }, 202);
  assert.equal((await send('harbour', manage, { ...deletion, params: { ...deletion.params, requestState: null } })).error.code, -32602n);
  assert.equal(await workspace.usedToken('manage'), null);
  await tool('harbour', manage, 'webhook_delete', { ...remove, ...forged }, 'invalid');
  await tool('', serverManage, 'workspace_delete', { address: 'harbour', approved: true }, 'invalid');
  const noApproval = await send('', serverManage, { ...invoke('workspace_delete', { address: 'harbour' }), ...forged });
  assert.equal(noApproval.result.structuredContent.error.code, 'needs_person');
  assert.equal((await server.info('harbour')).actions, 1);
  const large = JSON.stringify(invoke('webhook_delete', remove)).replace('"id":1', '"id":-9223372036854775808')
    .replace('"webhook_id":1', '"webhook_id":9223372036854775807');
  const missing = await send('harbour', manage, large);
  assert.equal(missing.id, -9223372036854775808n);
  assert.equal(missing.result.structuredContent.error.code, 'not_found');
  assert.equal(exact(await workspace.lastWebhookInput()).webhook_id, 9223372036854775807n);
  const revokedGroup = '2001:db8:20:5::';
  await server.setPeer(revokedGroup + '1');
  await server.keyMode('info');
  await server.faultAt('revoke after lookup');
  const temporary = { authorization: 'Bearer moot_not-a-real-temporary' };
  const revoked = await tool('harbour', temporary, 'webhook_delete', remove, 'unauthorized');
  await server.faultAt(null);
  const digest = createHash('sha256').update(revokedGroup).digest('hex').toUpperCase();
  const debt = JSON.parse(await server.addresses()).find(row => row.kind === 'token' && row.digest === digest);
  assert.equal(debt.full_at - debt.charged_at, 50, 'charge the failed tool lookup once');
  assert.equal((await server.guesses(revokedGroup)).tries, 1, 'observe the failed tool lookup once');
  const lines = JSON.parse(await server.takeReports());
  assert.deepEqual(lines.map(l => [l.event, l.kind, l.op, l.via, l.request]),
    [['auth.bad_key', 'token', 'webhook.delete', 'mcp', revoked.request]]);
  await server.setPeer('2001:db8::1');
  await send('harbour', temporary, list, 401);
  await workspace.changeHook('refuse action');
  await tool('harbour', manage, 'webhook_delete', remove, 'internal');
  await workspace.changeHook('allow write');
  assert.equal(await workspace.webhookEffects(), before);
  assert.equal((await tool('harbour', manage, 'webhook_list')).count, 2n);
  assert.deepEqual(await tool('harbour', manage, 'webhook_delete', remove), {});
  const { actions, events } = JSON.parse(await workspace.webhookEffects());
  assert.deepEqual(actions, [{ by_id: 1, key: 'token', token_id: 3, asked_by: null, on: 'webhook', target_id: 1, channel_id: 2 }]);
  assert.equal(events.length, 1);
  assert.equal((await tool('harbour', manage, 'webhook_list')).count, 1n);
  assert.ok(await workspace.usedToken('manage'));

  const content = Buffer.from('GIF89a-local').toString('base64');
  const upload = { name: 'local.gif', content };
  await tool('harbour', read, 'file_upload', upload, 'forbidden');
  const { file } = await tool('harbour', manage, 'file_upload', upload);
  const file_id = Number(file.id);
  const note = { channel: 'general', text: 'Attached', file_ids: [file_id], nonce: 'via-mcp' };
  const sent = await tool('harbour', manage, 'message_send', note);
  assert.equal(sent.files[0].id, file.id);
  assert.deepEqual(await tool('harbour', manage, 'message_send', note), sent);
  // A bearer edit can commit directly in Workspace. It still needs durable event recovery.
  await workspace.forgetWake();
  await workspace.alarmFault('fail');
  const edit = { message_id: Number(sent.id), text: 'Changed' };
  await tool('harbour', manage, 'message_edit', edit, 'unavailable');
  assert.equal(await workspace.alarmWriteCount(), 1);
  await workspace.alarmFault(null);
  assert.deepEqual(await tool('harbour', read, 'message_show', { message_id: edit.message_id }), sent);
  assert.equal((await tool('harbour', manage, 'message_edit', edit)).text, edit.text);
  assert.ok(await workspace.wake());
  const download = JSON.stringify(invoke('file_download', { file_id, inline: true })).replace('"id":1', '"id":9223372036854775807');
  const inline = await send('harbour', read, download);
  assert.equal(inline.id, 9223372036854775807n);
  assert.equal(inline.result.isError, false);
  assert.equal(inline.result.structuredContent, undefined);
  const [metadata, image] = inline.result.content;
  assert.deepEqual(image, { type: 'image', data: content, mimeType: 'image/gif' });
  assert.equal(exact(metadata.text).content, null);
  const { download_url } = await tool('harbour', read, 'file_download', { file_id });
  const bytes = await mf.dispatchFetch(download_url);
  assert.equal(bytes.status, 200);
  assert.equal(Buffer.from(await bytes.arrayBuffer()).toString('base64'), content);
  const { upload_url } = await tool('harbour', manage, 'file_upload', { name: 'raw.txt' });
  const post = () => mf.dispatchFetch(upload_url, { method: 'POST', body: 'raw' });
  assert.equal((await post()).status, 200);
  assert.equal((await post()).status, 410);
  console.log('PASS: real MCP inline upload, message attachment and retry, opaque download id, image blocks and keyed transfers');
  await server.setClock(Date.now() + 86_400_000); // Clear short-lived link allowances.
  await server.pushRun(Date.now() + 86_400_000);
  const beforeChange = await server.accessWake();
  assert.ok(await server.usedToken('manage'));
  const kept = 30 * 86_400_000, now = Date.now();
  assert.ok(beforeChange > now + kept, `Expected a later access deadline, got ${beforeChange - now} ms`);
  await server.faultAt('before arm');
  await send('', serverManage, invoke('account_update', { handle: 'other-name' }), 503);
  await server.faultAt(null);
  assert.equal((await tool('', serverManage, 'account_show')).account.handle, 'ana');
  assert.equal((await tool('', serverManage, 'account_update', { handle: 'other-name' })).handle, 'other-name');
  const afterChange = await server.accessWake();
  assert.ok(afterChange >= now + kept && afterChange <= Date.now() + kept, 'arm access before an MCP handle change');
  const group = '2001:db8:20:6::';
  await server.setPeer(group + '1');
  // Inserting another address can collect the previous charge after just 50 ms.
  await server.at(Date.now());
  const foreign = { ...serverRead, origin: 'https://other.example' };
  await send('', foreign, list, 403);
  await send('missing', serverRead, list, 401);
  await tool('', {}, 'server_info');
  await server.at(null);
  for (const kind of ['site', 'token', 'anonymous']) assert.equal(await server.addressBucket(kind, group), 1, kind);
  await server.setPeer(group + 'ffff');
  await send('', foreign, list, 429);
  await send('harbour', serverRead, list, 429);
  await tool('', {}, 'server_info', {}, 'rate_limited');
  await tool('harbour', read, 'server_info'); // uses the Workspace token, not the anonymous bucket
  await send('', serverRead, list);
  await server.setPeer('2001:db8::1');
  console.log('PASS: independent MCP wrong-site, wrong-token and anonymous debt on a trusted address group');
  // Workspace creation shares an account allowance across distinct server tokens.
  const operator = { authorization: 'Bearer moot_server_not-a-real-manager' };
  for (let i = 0; i < 10; i++) {
    const { result } = await send('', serverManage, invoke('workspace_create'));
    if (result.structuredContent.error.code === 'rate_limited') break;
    assert.equal(result.structuredContent.error.code, 'invalid');
  }
  await send('', operator, list);
  assert.equal(await server.usedToken('operator'), null, 'discovery does not count as token use');
  await tool('', operator, 'workspace_create', { name: 'No room', address: 'full' }, 'rate_limited');
  assert.ok(await server.usedToken('operator'), 'a rate-limited resolved server tool still uses its token');
  assert.equal(await server.info('full'), undefined);
  console.log('PASS: a rate-limited MCP server tool notes first token use without creating a workspace');
  await server.remove('harbour');
  await send('harbour', manage, list, 401);
  assert.equal(await server.lastLookup(), '0:McpBearer');
  console.log('PASS: real MCP server and workspace reads and writes, role and grant checks, opaque ids, approval fence, rollback, event and token use');
}
