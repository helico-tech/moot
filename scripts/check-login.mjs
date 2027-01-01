// Chromium supplies real WebAuthn assertions. Only local workerd sees the synthetic credentials.
import { isolated } from './check-outbound.mjs';
import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { join } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import { isDeepStrictEqual } from 'node:util';
import { Miniflare } from 'miniflare';
import { chromium } from 'playwright';
import { providerBindings } from './check-provider-browser.mjs';

const secret = () => randomBytes(32).toString('base64url');
const original = 'https://moot.example', moved = 'https://chat.example';
const name = '__Host-moot_session';
const text = value => ({ type: 'text', value });

async function accountTokens(server, call, check, browser) {
  const create = 'account.create_token', list = 'account.list_tokens', revoke = 'account.revoke_token';
  const bearer = made => ({ authorization: `Bearer ${made.secret}` });
  const workspaceToken = { authorization: 'Bearer moot_not-a-real-token' };
  await check(200, 'channel.show', { channel: 'general' }, workspaceToken, '/first');
  for (const op of [create, list, revoke, 'account.set_admin']) {
    await check(401, op, {}, {});
    await check(401, op, {}, { ...browser, ...workspaceToken });
  }
  for (const [input, field] of [[{ name: ' ' }, 'name'], [{ name: 'a', may: 'admin' }, 'may'],
    [{ name: 'a', manage_days: 1 }, 'manage_days'], [{ name: 'a', may: 'manage', manage_days: 91 }, 'manage_days']]) {
    assert.equal((await call(create, input, 400)).error.field, field);
  }
  assert.deepEqual(await call(list), { items: [], count: 0, limit: 10, truncated: false, next_cursor: null });
  const laptop = await call(create, { name: '  My   laptop ' });
  const read = await call(create, { name: 'Reader', may: 'read' });
  const manage = await call(create, { name: 'Agent', may: 'manage' });
  assert.ok(/^moot_server_[A-Za-z0-9_-]{43}$/.test(laptop.secret));
  assert.equal(await server.matchesToken(laptop.token.id, laptop.secret), 1);
  assert.deepEqual([laptop.token.name, laptop.token.may, laptop.token.manage_until], ['My laptop', 'write', null]);
  assert.equal(manage.token.manage_until - manage.token.created_at, 7 * 86_400_000);
  const page = await check(200, list, {}, bearer(read));
  assert.ok(!JSON.stringify(page).includes('moot_server_'));
  assert.deepEqual(page.items, [laptop.token, { ...read.token, current: true }, manage.token]);
  assert.ok((await call(list)).items[1].last_used_at);
  await check(401, 'channel.show', { channel: 'general' }, bearer(read), '/first');
  await check(403, create, { name: 'forbidden' }, bearer(laptop));
  for (const [op, input] of [[create, { name: 'another' }], ['account.set_admin', { account: 'owner', server_admin: false }]]) {
    for (const who of [bearer(manage), { ...browser, ...bearer(manage) }]) {
      assert.equal((await check(403, op, input, who)).error.code, 'needs_person');
    }
    assert.equal((await call(op, { ...input, question: 'not-a-real-question' }, 410)).error.code, 'gone');
  }
  assert.equal((await call(list)).count, 3);
  assert.equal((await call(revoke, {}, 400)).error.field, 'token_id');
  const target = { token_id: laptop.token.id };
  await check(403, revoke, { ...target, sure: true }, bearer(read));
  const other = { ...browser, cookie: `${name}=not-a-real-session-ana` };
  await check(404, revoke, target, other);
  await check(404, revoke, { ...target, sure: true }, other);
  const { error } = await check(400, revoke, { ...target, sure: false }, bearer(manage));
  assert.equal(error.field, 'sure');
  assert.deepEqual(error.about, { action: 'Revoke an access token of the server', workspace: null,
    lines: ['“My laptop”, of @owner, never used'], input: target });
  assert.ok(!error.message.includes('laptop'));
  await check(200, list, {}, bearer(laptop));
  await check(200, revoke, { ...error.about.input, sure: true }, bearer(manage));
  await check(401, list, {}, bearer(laptop));
  const own = (await check(400, revoke, {}, bearer(read))).error.about;
  assert.deepEqual(own.input, { token_id: read.token.id });
  assert.equal(own.lines[1], 'This is the one that you are using.');
  await check(200, revoke, { sure: true }, bearer(read));
  await check(401, list, {}, { ...browser, ...bearer(read) });
  await call(revoke, { token_id: read.token.id, sure: true }, 404);
  const unused = await call(create, { name: 'Unused', may: 'manage', manage_days: 90 });
  assert.equal(unused.token.manage_until - unused.token.created_at, 90 * 86_400_000);
  for (let i = 0; i < 8; ++i) await call(create, { name: `Laptop ${i}` });
  await call(create, { name: 'Eleventh' }, 409);
  await server.ageUnusedToken(unused.token.id);
  await check(401, list, {}, bearer(unused));
  assert.equal((await call(list)).count, 9);
  const replacement = await call(create, { name: 'Replacement' });
  await check(200, revoke, { token_id: replacement.token.id, sure: true }, bearer(replacement));
  await check(401, list, {}, bearer(replacement));
  const last = (await call(list)).items.at(-1);
  const preview = (await call(revoke, { token_id: last.id }, 400)).error.about;
  assert.deepEqual(await call(revoke, { ...preview.input, sure: true }), {});
  await call(revoke, { ...preview.input, sure: true }, 404);
  console.log('PASS: server token grants, one-time secrets, scope, safe previews, revocation, capacity, expiry and blocked approval bypasses');
  return bearer(manage);
}

// Failure diagnostics must never include a question, link, credential or returned secret.
function samePrivate(actual, expected) {
  // Repeated answers have distinct request numbers, not distinct operation results.
  if (actual?.request && expected?.request) actual = { ...actual, request: expected.request };
  if (actual?.error?.request && expected?.error?.request) {
    actual = { ...actual, error: { ...actual.error, request: expected.error.request } };
  }
  assert.ok(isDeepStrictEqual(actual, expected), 'The private response did not match');
}

// A fresh Server and real WebAuthn proofs. The browser never sees the program's answer.
async function approvals({ call, check, post, session, sign, create, server, deploy, clearKeys }) {
  // A mismatch may attach booleans to the assertion error, never either response.
  assert.throws(() => samePrivate({ question: 'not-a-real-question' }, {}), {
    actual: false, expected: true, message: 'The private response did not match',
  });
  const issue = 'account.create_token', link = 'account.sign_in_link', make = 'passkey.create';
  const show = 'allow.show', answer = 'allow.answer';
  const token = async name => {
    const made = await call(issue, { name, may: 'manage' });
    return { headers: { authorization: `Bearer ${made.secret}`, 'user-agent': 'moot/local' }, id: made.token.id };
  };
  const program = await token('Program'), other = await token('Other');
  // Separate synthetic clients keep their own address buckets, with the production limits intact.
  const ana = { origin: original, cookie: `${name}=not-a-real-session-ana`, 'cf-connecting-ip': '192.0.2.11' };
  const here = async () => ({ origin: original, cookie: `${name}=${(await session()).value}` });
  const another = async () => {
    const made = await call(link);
    const response = await post('auth.use_link', { token: new URL(made.url).hash.slice(1) });
    assert.equal(response.status, 200);
    await response.json();
    return { origin: original, cookie: response.headers.get('set-cookie').split(';')[0], 'cf-connecting-ip': '192.0.2.12' };
  };
  const ask = async (op, input, headers = program.headers) => {
    const { error } = await check(403, op, input, headers);
    assert.equal(error.code, 'needs_person');
    const { question, open_url, expires_at } = error;
    assert.ok(open_url.startsWith(original + '/account/allow#') && expires_at > Date.now());
    const page = { secret: new URL(open_url).hash.slice(1) };
    assert.ok(question && page.secret && question !== page.secret);
    const again = { ...input, question };
    const poll = (status = 200) => check(status, op, again, headers);
    samePrivate((await poll(403)).error, error);
    return { page, again, poll, error };
  };
  const press = async ({ page }, headers = null) => {
    const shown = headers ? await check(200, show, page, headers) : await call(show, page);
    assert.equal(shown.prove, 'passkey');
    return { ...page, allow: true, ...await sign(shown.start) };
  };
  const allow = async (question, outcome = 'done') => {
    const proof = await press(question);
    samePrivate(await call(answer, proof), { outcome, message: null });
    return proof;
  };
  const cancel = async q => {
    samePrivate(await call(answer, { ...q.page, allow: false }), { outcome: 'no', message: null });
    assert.equal((await q.poll(403)).error.code, 'forbidden');
    assert.equal((await call(show, q.page)).outcome, 'no');
  };
  const input = { name: '  My   laptop ' };
  // No other attempt or answer can hide a lease left behind by a revoked requester.
  assert.equal(await server.memoryUntil(), 0);
  const revokeToken = 'account.revoke_token';
  for (const lost of [false, true]) {
    const ending = await token('Revoked before approval');
    const pendingApproval = await ask(issue, input, ending.headers);
    const assertion = await press(pendingApproval);
    const target = { token_id: ending.id, sure: true };
    await call(revokeToken, { token_id: ending.id }, 400);
    await call('account.set_admin', { account: 'owner', server_admin: true }); // No change to grants.
    if (lost) {
      for (const fault of ['before', 'unknown']) {
        await server.failCommit(fault);
        await call(revokeToken, target, 500);
        samePrivate((await pendingApproval.poll(403)).error, pendingApproval.error);
        assert.equal(await server.memoryUntil(), pendingApproval.error.expires_at);
      }
      await server.failCommit('after');
    }
    await call(revokeToken, target, lost ? 500 : 200);
    assert.equal(await server.memoryUntil(), 0);
    await pendingApproval.poll(401);
    await call(answer, assertion, 410);
    await call(show, pendingApproval.page, 410);
  }
  const leaving = await token('Leaving during a browser step');
  const step = await ask(make, {}, leaving.headers);
  await allow(step, 'go');
  await check(200, 'auth.logout', {}, leaving.headers);
  assert.equal(await server.memoryUntil(), 0);
  await call(show, step.page, 410);
  for (const logout of [true, false]) {
    const browser = await another();
    const session_id = (await check(200, 'auth.list_sessions', {}, browser)).items.find(one => one.current).id;
    const own = (await check(403, make, {}, browser)).error;
    await check(200, 'passkey.start', {}, browser);
    assert.equal(await server.memoryUntil(), own.expires_at);
    await server.failCommit('after');
    if (logout) await check(500, 'auth.logout', {}, browser);
    else await call('auth.revoke_session', { session_id }, 500);
    assert.equal(await server.memoryUntil(), 0);
    await check(401, 'auth.list_sessions', {}, browser);
    await call(show, { secret: new URL(own.open_url).hash.slice(1) }, 410);
  }
  // An Open question can still be answered elsewhere; Going belongs to the one proving browser.
  const elsewhere = await another();
  const started = await ask(make, {});
  const goElsewhere = await post(answer, await press(started, elsewhere), elsewhere);
  assert.equal((await goElsewhere.json()).outcome, 'go');
  const rotatedThere = { ...elsewhere, cookie: goElsewhere.headers.get('set-cookie').split(';')[0] };
  const stillOpen = await ask(issue, input, other.headers);
  await press(stillOpen, rotatedThere);
  await check(200, 'auth.logout', {}, rotatedThere);
  await started.poll(410);
  samePrivate((await stillOpen.poll(403)).error, stillOpen.error);
  assert.equal(await server.memoryUntil(), stillOpen.error.expires_at);
  const collecting = await token('Collect after revocation');
  const doneBefore = await ask(issue, input, collecting.headers);
  await allow(doneBefore);
  const kept = await server.memoryUntil();
  assert.ok(kept > doneBefore.error.expires_at);
  await wait(5); // Make the pending and completed deadlines distinguishable.
  const later = await ask(issue, input, collecting.headers);
  assert.ok(later.error.expires_at > kept);
  await call(revokeToken, { token_id: collecting.id, sure: true });
  assert.equal(await server.memoryUntil(), kept);
  await call(show, later.page, 410);
  const collected = await doneBefore.poll();
  await call(revokeToken, { token_id: collected.token.id, sure: true });
  assert.equal(await server.memoryUntil(), kept);
  console.log('PASS: revocation releases unanswered approvals and dependent challenges only after commit; completed answers keep their deadline');

  const q = await ask(issue, input), otherQ = await ask(issue, input);
  assert.equal(await server.memoryUntil(), otherQ.error.expires_at);
  assert.ok(q.again.question !== otherQ.again.question, 'Distinct calls must receive distinct questions');
  const shown = await call(show, q.page);
  assert.deepEqual([shown.operation, shown.asked_with.token_id, shown.asked_with.name, shown.asked_how],
    [issue, program.id, 'Program', 'cli']);
  assert.deepEqual(shown.lines, ['“My laptop”, for @owner, may write']);
  assert.ok(!JSON.stringify(shown).includes(q.again.question));
  await check(401, show, q.page, { origin: original });
  await check(410, show, q.page, ana);
  await check(410, answer, { ...q.page, allow: false }, ana);
  await check(403, show, q.page, { ...await here(), ...program.headers });
  await check(403, answer, { ...q.page, allow: false }, { ...await here(), origin: moved });
  await call(show, { secret: q.again.question }, 410);
  await check(410, issue, q.again, other.headers);
  await call(issue, q.again, 410);
  await check(410, make, q.again, program.headers);
  await check(400, issue, { ...q.again, may: 'manage' }, program.headers);
  assert.equal((await check(404, 'provider.connect', {}, program.headers)).error.message, 'This server has no login provider.');
  await check(410, 'token.create', q.again, await here(), '/first');
  await check(401, 'token.create', q.again, program.headers, '/first');
  await check(410, 'webhook.create', { kind: 'incoming', name: 'Posts', channel: 'general', question: q.again.question }, await here(), '/first');
  const yes = { ...q.page, allow: true };
  assert.equal((await call(answer, yes, 403)).error.prove, 'passkey');
  const there = await another();
  for (const wrong of [await sign(), await press(otherQ), await press(q, there)]) {
    await call(answer, { ...wrong, ...yes }, 400);
  }
  const challenge = await sign(shown.start);
  await call('auth.finish', challenge, 400);
  await call(answer, { ...yes, ...challenge }, 400);
  const broken = await press(q);
  broken.credential.response.signature = 'AA';
  await call(answer, broken, 401);
  assert.equal((await call('account.list_tokens')).count, 2);
  await cancel(otherQ);
  const old = await here(), proof = await allow(q);
  await check(401, 'account.show', {}, old);
  await call(answer, proof, 410);
  const made = await q.poll();
  assert.ok(made.secret.startsWith('moot_server_'));
  samePrivate(await q.poll(), made);
  samePrivate(await check(200, issue, { ...q.again, name: 'My laptop', may: 'write' }, program.headers), made);
  await check(400, issue, { ...q.again, name: 'Different' }, program.headers);
  await check(400, issue, { ...q.again, extra: true }, program.headers);
  await check(410, issue, q.again, other.headers);
  const done = await call(show, q.page);
  assert.equal(done.outcome, 'done');
  assert.ok(done.start === null, 'A completed question cannot issue a challenge');
  assert.ok(!JSON.stringify(done).includes(made.secret));
  assert.equal((await call('account.list_tokens')).count, 3);
  console.log('PASS: requester-bound replay, original inputs, cancellation, challenge purpose, session, origin, rotation and secret isolation');

  const race = await ask(issue, { name: 'Exactly once' });
  const clients = [there, await another()];
  const proofs = [await press(race, clients[0]), await press(race, clients[1])];
  const results = await Promise.all(clients.map((headers, i) => post(answer, proofs[i], headers)));
  assert.deepEqual(results.map(r => r.status).sort(), [200, 410]);
  assert.equal((await race.poll()).token.name, 'Exactly once');
  assert.equal((await call('account.list_tokens')).count, 4);
  const changed = await ask(issue, { name: 'Changed' });
  const stale = await press(changed), before = await here();
  await call('account.update', { handle: 'renamed' });
  assert.equal((await call(answer, stale, 409)).error.message, 'This changed since you looked. Look again.');
  await check(401, 'account.show', {}, before);
  assert.ok((await call(show, changed.page)).lines[0].includes('@renamed'));
  assert.equal((await call('account.list_tokens')).count, 4);
  await allow(changed);
  await call('account.update', { handle: 'owner' });
  const revoked = await ask(issue, { name: 'Revoked' }, other.headers);
  const pending = await press(revoked);
  await call('account.revoke_token', { token_id: other.id, sure: true });
  await call(answer, pending, 410);
  await call(answer, { ...revoked.page, allow: false }, 410);
  await call(show, revoked.page, 410);
  await revoked.poll(401);
  const questions = [];
  for (let i = 0; i < 5; i++) questions.push(await ask(issue, input));
  assert.ok((await check(429, issue, input, program.headers)).error.retry_after > 0);
  for (const one of questions) await cancel(one);
  const dead = await ask(link, { account: 'ben' });
  await check(200, 'account.update', { handle: 'benny' }, { ...ana, cookie: `${name}=not-a-real-session-ben` });
  assert.equal((await call(show, dead.page)).outcome, 'refused');
  await dead.poll(404);
  const askedLink = await ask(link, { account: '@Ana' });
  await allow(askedLink);
  const given = await askedLink.poll();
  assert.ok(given.expires_at <= Date.now() + 600_000 && given.expires_at > Date.now());
  assert.ok(!JSON.stringify(await call(show, askedLink.page)).includes(given.url));
  const promoted = await ask('account.set_admin', { account: 'benny', server_admin: true });
  await allow(promoted);
  assert.equal((await promoted.poll()).server_admin, true);
  assert.equal((await check(200, 'account.set_admin', { account: 'benny', server_admin: true }, program.headers)).id, 12);
  const spare = await call('workspace.create', { address: 'spare', name: 'Spare' });
  const demoteCal = await ask('account.set_admin', { account: 'cal', server_admin: false });
  const closeFirst = await ask('workspace.delete', { address: 'first' });
  const clicked = await press(demoteCal);
  await server.swapApprovalTargets();
  const changedAccount = await call(answer, clicked, 409);
  assert.ok(!changedAccount.error.message.includes('Look again'));
  for (const [changed, status] of [[demoteCal, 409], [closeFirst, 410]]) {
    const shown = await call(show, changed.page);
    assert.equal(shown.outcome, 'refused');
    assert.ok(!shown.start && !shown.prove);
    samePrivate(shown.lines, changed.error.about.lines);
    const { error } = await changed.poll(status);
    assert.equal(error.message, shown.message);
    if (status === 410) assert.deepEqual([error.code, error.field], ['gone', 'question']);
  }
  await server.swapApprovalTargets();
  assert.equal((await server.info('first')).deletions, 0);
  assert.equal((await server.info('spare')).deletions, 0);
  const same = await ask('workspace.delete', { address: 'first' });
  const different = await ask('workspace.delete', { address: 'spare' });
  for (const [address, fault] of [['first', 'before Advance'], ['spare', 'after Advance']]) {
    const deletion = await ask('workspace.delete', { address });
    assert.ok((await call(show, deletion.page)).lines[0].includes('/' + address));
    await server.disarm();
    await server.faultAt(fault);
    await allow(deletion);
    assert.ok(await server.armed());
    const committed = await deletion.poll();
    assert.ok(committed.deleted_at && committed.address === address);
    assert.equal((await call(show, deletion.page)).outcome, 'done');
    const pending = await server.info(address);
    assert.deepEqual([pending.dirty, pending.deletions], [1, 1]);
    await check(404, 'channel.show', { channel: 'general' }, await here(), '/' + address);
    assert.equal(await server.runRepair(), false);
    samePrivate(await call('workspace.delete', { address }), committed);
    assert.equal((await server.info(address)).dirty, 1);
    await server.faultAt(null);
    if (address === 'first') samePrivate(await call('workspace.delete', { address }), committed);
    else assert.equal(await server.runRepair(), true);
    const repaired = await server.info(address);
    assert.deepEqual([repaired.dirty, repaired.deletions, repaired.generation], [0, 1, pending.generation]);
    samePrivate(await deletion.poll(), committed);
    assert.equal((await call(show, deletion.page)).outcome, 'done');
    if (address === 'first') {
      assert.equal((await call(show, same.page)).outcome, 'done');
      assert.equal((await same.poll()).id, committed.id);
      await server.swapApprovalTargets(); // The replacement is already deleted: never give out its details.
      assert.equal((await call(show, different.page)).outcome, 'refused');
      const { error } = await different.poll(410);
      assert.equal(error.message, 'This question is over. It may have been done: look first, and then ask again without question.');
      await server.swapApprovalTargets();
    }
  }
  assert.deepEqual(JSON.parse(await server.approvalActions()), [
    [link, 1, 'session', null, program.id, 11], ['account.set_admin', 1, 'session', null, program.id, 12],
    ['workspace.delete', 1, 'session', null, program.id, 1], ['workspace.delete', 1, 'session', null, program.id, spare.id],
  ]);
  console.log('PASS: competing answers, changed and refused targets, revoked requesters, five open questions, program links and role audit');
  console.log('PASS: committed approvals survive interrupted and lost Advance replies, with one deletion, direct retry and alarm repair');

  const current = (await call('auth.list_sessions')).items.find(one => one.current);
  const revoke = await ask('auth.revoke_session', { session_id: current.id });
  assert.equal((await call(show, revoke.page)).lines.at(-1), 'This is the one that you are using.');
  await allow(revoke);
  assert.ok(!await session());
  samePrivate(await revoke.poll(), {});
  await call('auth.finish', await sign());
  const open = await ask(make, { name: '  New   key ' });
  const fake = { ...open.page, attempt: 'not-an-attempt', credential: {} };
  await call('passkey.finish', fake, 410);
  // Both sessions hold valid assertions for this browser step before either one answers.
  const browsers = [await another(), await another()];
  const ready = [await press(open, browsers[0]), await press(open, browsers[1])];
  const claims = await Promise.all(browsers.map((headers, i) => post(answer, ready[i], headers)));
  assert.deepEqual(claims.map(r => r.status).sort(), [200, 410]);
  const won = claims.findIndex(r => r.ok), loser = browsers[1 - won];
  const winner = { ...browsers[won], cookie: claims[won].headers.get('set-cookie').split(';')[0] };
  samePrivate(await claims[won].json(), { outcome: 'go', message: null });
  await check(401, 'account.show', {}, browsers[won]);
  await check(410, show, open.page, loser);
  await check(410, answer, { ...open.page, allow: false }, loser);
  await check(410, answer, ready[won], winner);
  assert.equal((await check(200, show, open.page, winner)).outcome, 'go');
  await clearKeys();
  const add = { ...await create(await check(200, 'passkey.start', {}, winner)), ...open.page, name: 'Ignored' };
  await check(410, 'passkey.finish', add, loser);
  const key = await check(200, 'passkey.finish', add, winner);
  await check(401, 'account.show', {}, winner);
  assert.equal(key.name, 'New key');
  samePrivate(await open.poll(), key);
  await call('passkey.finish', add, 410);
  assert.equal((await call(show, open.page)).outcome, 'done');
  const abandoned = await ask(make, { name: 'Abandoned' });
  await allow(abandoned, 'go');
  await cancel(abandoned);
  await call('passkey.finish', { ...add, ...abandoned.page }, 410);
  assert.equal((await call('passkey.list')).count, 2);
  console.log('PASS: two proving sessions compete for one browser step; only its winner can resume, cancel or finish');
  const own = (await call(make, {}, 403)).error;
  const ownPage = { secret: new URL(own.open_url).hash.slice(1) };
  assert.equal((await call(show, ownPage)).asked_how, 'web');
  await check(410, make, { question: own.question }, await another());
  await call(answer, { ...ownPage, allow: false });
  assert.equal((await call(make, { question: own.question }, 403)).error.code, 'forbidden');
  const beforeEnd = await ask(issue, { name: 'Still waiting' });
  const remove = await ask('passkey.delete', { passkey_id: 1 });
  await allow(remove);
  samePrivate(await remove.poll(), {});
  samePrivate(await q.poll(), made);
  await beforeEnd.poll(401);
  await check(401, issue, { ...q.again, name: 'Different' }, program.headers);
  await check(401, issue, input, program.headers);
  await call(show, beforeEnd.page, 410);
  assert.equal((await call('account.list_tokens')).count, 0);
  const demoting = await token('Before demotion');
  const pendingRole = await ask(issue, input, demoting.headers);
  const waiting = await press(pendingRole);
  const demotion = await ask('account.set_admin', { account: 'owner', server_admin: false }, demoting.headers);
  await allow(demotion);
  assert.equal((await demotion.poll()).server_admin, false);
  await call(answer, waiting, 410);
  await call(answer, { ...pendingRole.page, allow: false }, 410);
  await call(show, pendingRole.page, 410);
  assert.equal((await pendingRole.poll(403)).error.code, 'forbidden');
  const final = await token('After rotation');
  const completed = await ask(link, {}, final.headers);
  await allow(completed);
  const answerDeadline = await server.memoryUntil();
  assert.ok(answerDeadline > completed.error.expires_at && answerDeadline <= Date.now() + 600_000);
  assert.equal((await completed.poll()).handle, 'owner');
  assert.equal(await server.memoryUntil(), answerDeadline);
  const lost = await ask(issue, input, final.headers);
  const pressed = await press(lost);
  assert.equal(await server.memoryUntil(), lost.error.expires_at);
  await deploy();
  await call(answer, pressed, 410);
  await call(show, lost.page, 410);
  await lost.poll(410);
  await completed.poll(410);
  await q.poll(401);
  assert.equal((await call('account.list_tokens')).count, 2);
  console.log('PASS: self-revocation beats rotation, browser steps tied to Allow, ended and downgraded grants, open and completed questions lost on eviction');

  // A browser with no passkey here has to make its first one. No other session can use its preview.
  const anaToken = { authorization: 'Bearer moot_server_not-a-real-token-manage' };
  const needs = await ask(issue, input, anaToken);
  assert.equal((await check(200, show, needs.page, ana)).needs_passkey, true);
  await check(409, answer, { ...needs.page, allow: true }, ana);
  const anaLink = await check(200, link, {}, ana);
  const opened = await post('auth.use_link', { token: new URL(anaLink.url).hash.slice(1) });
  assert.equal(opened.status, 200);
  await opened.json();
  const second = { ...ana, cookie: opened.headers.get('set-cookie').split(';')[0] };
  const first = await ask(make, {}, anaToken);
  const go = { ...first.page, allow: true };
  await check(409, answer, go, ana);
  assert.equal((await check(200, show, first.page, ana)).prove, null);
  await check(409, answer, go, second);
  assert.equal((await check(200, show, first.page, second)).prove, null);
  assert.equal((await check(200, answer, go, ana)).outcome, 'go');
  await check(410, answer, go, second);
  const start = await check(200, 'passkey.start', {}, ana);
  await clearKeys();
  const finish = { ...first.page, ...await create(start), name: 'First passkey' };
  await check(410, 'passkey.finish', finish, second);
  const keyOfAna = await check(200, 'passkey.finish', finish, ana);
  samePrivate(await first.poll(), keyOfAna);
  const wrongAccount = await ask(issue, input, final.headers);
  await call(answer, await press(wrongAccount), 401);
  assert.equal((await call('account.show')).account.handle, 'owner');
  await cancel(wrongAccount);
  const late = await ask(make, { name: 'Too late' }, anaToken);
  const proofOfAna = await press(late, second);
  const going = await post(answer, proofOfAna, second);
  assert.equal((await going.json()).outcome, 'go');
  const rotated = { ...second, cookie: going.headers.get('set-cookie').split(';')[0] };
  await check(200, 'account.revoke_token', { sure: true }, anaToken);
  await check(410, answer, { ...late.page, allow: false }, rotated);
  await late.poll(401);
  await check(410, 'passkey.finish', { ...finish, ...late.page }, rotated);
  assert.equal((await check(200, 'passkey.list', {}, rotated)).count, 1);
  console.log('PASS: first passkey needs a session-bound preview, another account cannot prove, and a revoked requester cannot finish');
}

// A real passkey protects both steps for a program. Only the local provider receives the synthetic code.
async function providerApproval({ call, check, page, sign, server, mf }) {
  const made = await call('account.create_token', { name: 'Program', may: 'manage' });
  const headers = { authorization: `Bearer ${made.secret}` };
  const approve = async (op, outcome) => {
    const { error } = await check(403, op, {}, headers);
    const secret = new URL(error.open_url).hash.slice(1);
    const view = await call('allow.show', { secret });
    assert.equal(view.prove, 'passkey');
    assert.ok(view.lines[0].startsWith('Harbour ID'));
    const yes = { secret, allow: true };
    assert.equal((await call('allow.answer', yes, 403)).error.prove, 'passkey');
    const proof = await sign(view.start);
    assert.equal((await call('allow.answer', { ...yes, ...proof })).outcome, outcome);
    return { secret, poll: () => check(200, op, { question: error.question }, headers) };
  };
  const connect = await approve('provider.connect', 'go');
  const to = '/account/allow';
  const { url } = await call('provider.start', { to, secret: connect.secret });
  const jar = await page.context().cookies(original);
  const cookies = jar.map(c => `${c.name}=${c.value}`).join('; ');
  const get = path => mf.dispatchFetch(original + path, { redirect: 'manual', headers: { cookie: cookies } });
  const location = (await get(url)).headers.get('location');
  assert.ok(!location.includes(connect.secret) && jar.every(c => !location.includes(c.value)));
  const callback = await server.authorize(location, 'ok', 'private-subject-owner', 'provider.start');
  const reply = await get(callback);
  assert.ok(reply.status === 303 && reply.headers.get('location') === original + to && !reply.headers.has('set-cookie'));
  samePrivate(await connect.poll(), {});
  assert.ok((await call('account.show')).connected);
  const disconnect = await approve('provider.disconnect', 'done');
  // The token ended because of the approved action. It may still collect that one answer.
  await check(401, 'account.show', {}, headers);
  samePrivate(await disconnect.poll(), {});
  assert.equal((await call('account.show')).connected, false);
  assert.equal((await call('passkey.list')).count, 1);
  console.log('PASS: Chromium passkey approval for a program to connect and disconnect, including collection after self-revocation');
}

// Use a clean workspace and a real passkey. Only the original program can collect a link.
async function workspaceApproval({ call, check, post, session, sign, server, mf, deploy }) {
  const op = 'invite.create', show = 'allow.show', answer = 'allow.answer';
  const teams = await mf.getDurableObjectNamespace('WORKSPACES');
  const team = teams.getByName('1');
  const here = async () => ({ origin: original, cookie: `${name}=${(await session()).value}` });
  const create = (headers, input = {}, status = 200, address = '/first') => check(status, op, input, headers, address);
  const client = async (label, may = 'manage', workspace = team) => {
    const token = 'moot_not-a-real-' + label;
    const id = await workspace.token(token, may);
    return { id, headers: { authorization: 'Bearer ' + token, 'user-agent': 'moot/local' } };
  };
  const program = await client('inviter'), other = await client('other');
  const ask = async (who = program, input = {}, address = '/first') => {
    const { error } = await create(who.headers, input, 403, address);
    assert.ok(error.code === 'needs_person' && error.open_url.startsWith(original + '/account/allow#'));
    const page = { secret: new URL(error.open_url).hash.slice(1) };
    const again = { ...input, question: error.question };
    const poll = (status = 200) => create(who.headers, again, status, address);
    samePrivate((await poll(403)).error, error);
    return { page, again, poll, error };
  };
  const press = async q => {
    const shown = await call(show, q.page);
    assert.equal(shown.prove, 'passkey');
    return { ...q.page, allow: true, ...await sign(shown.start) };
  };
  const audit = async () => JSON.parse(await team.invites());
  const link = async (made, days, uses) => {
    assert.ok(made.url.startsWith(original + '/first/invite#') && /^[\w-]{43}$/.test(made.url.split('#')[1]));
    assert.equal(made.invite.max_uses, uses);
    assert.equal(made.invite.expires_at - made.invite.created_at, days * 86_400_000);
    await call('invite.show', { url: made.url });
  };
  await create({}, {}, 401);
  await create(await here(), {}, 404, '/nowhere');
  await create({ ...await here(), origin: moved }, {}, 403);
  await create({ ...await here(), authorization: 'Bearer moot_server_not-a-real-token-manage' }, {}, 401);
  for (const may of ['read', 'write']) {
    const restricted = await client(may, may);
    const denied = await create({ ...await here(), ...restricted.headers }, { days: 0 }, 403);
    assert.ok(denied.error.code === 'forbidden' && !denied.error.question);
  }
  await create(program.headers, { max_uses: 101 }, 400);
  await create(program.headers, { days: 0 }, 400);
  await create(program.headers, { site: moved }, 400);
  await server.staleOwner();
  assert.equal((await create(await here(), {}, 403)).error.prove, 'passkey');
  await call('auth.finish', await sign());
  await link(await create({ ...await here(), 'x-forwarded-host': 'elsewhere.example' }), 7, 10);
  assert.deepEqual(await audit(), [[1, 32, 1, 'session', null, null]]);
  const control = await client('control'), live = await ask(control);
  await press(live);
  await wait(5);
  const scoped = await client('scope');
  const stale = await ask(scoped), sibling = await ask(scoped, { days: 2 });
  await press(stale);
  await press(sibling);
  await server.faultAt('after CheckApproval');
  const transient = await call(show, stale.page, 503);
  await server.faultAt(null);
  assert.equal(transient.error.message, 'That didn’t work. Try again.');
  for (const q of [stale, sibling]) samePrivate((await q.poll(403)).error, q.error);
  assert.equal(await server.memoryUntil(), sibling.error.expires_at);
  assert.ok(sibling.error.expires_at > live.error.expires_at);
  await team.changeGrant(scoped.id, 'revoke');
  await call(show, stale.page, 410);
  assert.equal(await server.memoryUntil(), live.error.expires_at); // No second check for the sibling.
  samePrivate((await live.poll(403)).error, live.error);
  await team.changeGrant(control.id, 'revoke');
  await call(show, live.page, 410);
  assert.equal(await server.memoryUntil(), 0); // All three dependent passkey attempts are gone too.

  await call('workspace.create', { address: 'second', name: 'Second' });
  const second = teams.getByName('2');
  const twin = await client('inviter', 'manage', second); // Same id and hash but a different workspace.
  const kept = await ask(program);
  await wait(5);
  const closing = await ask(twin, {}, '/second');
  await press(closing);
  assert.ok(closing.error.expires_at > kept.error.expires_at);
  for (const fault of ['before', 'after']) {
    await server.failCommit(fault, 'second');
    await call('workspace.delete', { address: 'second' }, 500);
    if (fault === 'before') {
      assert.equal(await server.memoryUntil(), closing.error.expires_at);
      samePrivate((await closing.poll(403)).error, closing.error);
    }
  }
  assert.equal(await server.memoryUntil(), kept.error.expires_at);
  await call(show, closing.page, 410);
  samePrivate((await kept.poll(403)).error, kept.error);
  await call('workspace.restore', { address: 'second' });
  await closing.poll(410);
  await call(answer, { ...kept.page, allow: false });
  console.log('PASS: confirmed workspace closure or grant loss releases only its unanswered leases, not a rollback or lost read');

  const q = await ask(program, { days: 1, max_uses: 1 }), no = await ask();
  samePrivate(q.error.about, { action: 'Create a link that lets people in', workspace: 'First',
    lines: ['1 person, for 1 day'], input: { days: 1, max_uses: 1 } });
  const view = await call(show, no.page);
  assert.deepEqual([view.operation, view.workspace_address, view.workspace_name, view.asked_how,
    view.asked_with.workspace_address, view.asked_with.token_id, view.asked_with.name, view.lines],
    [op, 'first', 'First', 'cli', 'first', program.id, 'check', ['10 people, for 7 days']]);
  await create(other.headers, q.again, 410);
  await create(await here(), q.again, 410);
  await create(program.headers, { ...q.again, days: 2 }, 400);
  await create(program.headers, { ...q.again, max_uses: 2 }, 400);
  await check(410, show, q.page, { origin: original, cookie: `${name}=not-a-real-session-ana` });
  await create(program.headers, q.again, 410, '/second');
  await call(answer, { ...q.page, allow: true, ...await sign(view.start) }, 400);
  samePrivate(await call(answer, { ...no.page, allow: false }), { outcome: 'no', message: null });
  assert.equal((await no.poll(403)).error.code, 'forbidden');
  const expired = await here(), assertion = await press(q);
  await server.providerSession(expired.cookie, true); // Make this session due for the hourly touch.
  await server.faultAt('expire approver');
  const rejected = await post(answer, assertion, expired);
  await server.faultAt(null);
  assert.equal(rejected.status, 401);
  assert.equal(rejected.headers.has('set-cookie'), false);
  await create(expired, {}, 401);
  assert.equal((await audit()).length, 1);
  samePrivate((await q.poll(403)).error, q.error);
  await call('auth.finish', await sign());
  await call(answer, assertion, 400); // A new sign-in cannot reuse the previous browser's proof.
  const before = await here(), proof = await press(q);
  samePrivate(await call(answer, proof), { outcome: 'done', message: null });
  await create(before, {}, 401);
  await call(answer, proof, 410);
  const made = await q.poll();
  await link(made, 1, 1);
  assert.ok(!JSON.stringify(await call(show, q.page)).includes(made.url));
  await create(program.headers, q.again, 410, '/second');
  await create(other.headers, q.again, 410);
  await create(program.headers, { ...q.again, days: 3 }, 400);
  const { incarnation } = await server.info('first');
  await team.replaceStamp('different-incarnation');
  await q.poll(404);
  await team.replaceStamp(incarnation);
  const sameGrant = await ask(program);
  await team.changeGrant(program.id, 'expire');
  await call(show, sameGrant.page, 410);
  await server.faultAt('after invite request');
  const lostCollection = await q.poll(503);
  await server.faultAt(null);
  assert.ok(lostCollection.error.code === 'unavailable' && lostCollection.error.message.includes('send it again'));
  samePrivate(await q.poll(), made);
  await team.changeGrant(program.id, 'revoke');
  samePrivate(await q.poll(), made);
  await create(program.headers, {}, 401);
  assert.deepEqual(await audit(), [[1, 32, 1, 'session', null, null], [2, 32, 1, 'session', null, program.id]]);
  console.log('PASS: invite.create browser freshness, exact Allow preview, passkey proof, cancellation, trusted link, audit and scoped collection after revocation');

  for (const change of ['revoke', 'expire', 'replace']) {
    const requester = await client(change);
    const pending = await ask(requester);
    const proof = await press(pending);
    await team.changeGrant(requester.id, change);
    const replacement = change === 'replace' && await ask({ headers: { authorization: 'Bearer moot_not-a-real-replacement' } });
    await call(answer, proof, 410);
    if (replacement) samePrivate((await replacement.poll(403)).error, replacement.error);
    await call(show, pending.page, 410);
    await pending.poll(change === 'expire' ? 403 : 401);
  }
  const warning = 'The invite link may have been created. Check your invites and revoke any unwanted link before asking again.';
  // Once dispatched, a rejected RPC cannot say which side of the write it stopped on.
  for (const [fault, count] of [['before CreateInvite', 2], ['after CreateInvite', 3], ['malformed CreateInvite', 4], ['revoke at commit', 4]]) {
    const pending = await ask(await client(fault.split(' ')[0]));
    const proof = await press(pending);
    await server.faultAt(fault);
    const page = await call(answer, proof);
    await server.faultAt(null);
    await call(answer, proof, 410);
    const denied = fault === 'revoke at commit';
    const status = denied ? 410 : 500;
    const result = await pending.poll(status);
    samePrivate(await pending.poll(status), result);
    const { error } = result;
    if (denied) assert.ok(error.code === 'gone' && error.message !== warning);
    else assert.ok(error.code === 'internal' && error.message === warning);
    samePrivate(page, { outcome: 'refused', message: error.message });
    const replay = await call(show, pending.page);
    samePrivate({ outcome: replay.outcome, message: replay.message }, page);
    assert.equal((await audit()).length, count);
  }
  await server.faultAt('after PrepareApproval');
  assert.equal((await create(await here(), {}, 503)).error.message, 'That didn’t work. Try again.');
  await server.faultAt('after CreateInvite');
  assert.ok((await create(await here(), {}, 500)).error.message === warning);
  await server.faultAt(null);
  await team.loseWorkspaceReceipt();
  assert.ok((await create(await here(), {}, 500)).error.message === warning);
  await server.faultAt('after invite request');
  const outer = await create(await here(), {}, 503);
  await server.faultAt(null);
  samePrivate(outer, lostCollection);
  assert.equal((await audit()).length, 7);
  console.log('PASS: ambiguous invite creation warns both callers without replay; a lost collection response remains retryable');
  const race = await ask(other), one = await press(race), two = await press(race);
  const headers = await here();
  const responses = await Promise.all([one, two].map(proof => post(answer, proof, headers)));
  assert.deepEqual(responses.map(r => r.status).sort(), [200, 401]);
  await call('auth.finish', await sign());
  const accepted = await race.poll();
  samePrivate(await create(other.headers, { ...race.again, days: 7, max_uses: 10 }), accepted);
  assert.equal((await audit()).length, 8);
  console.log('PASS: Workspace grant replacement, expiry, revocation inside the handoff, competing proofs and lost invite replies never repeat a write');

  const pending = await ask(other);
  await call('workspace.delete', { address: 'first' });
  await call(show, pending.page, 410);
  await call('workspace.restore', { address: 'first' });
  await call(show, pending.page, 410);
  await pending.poll(410);
  await race.poll(410);
  const role = await ask(other);
  await team.changeGrant(other.id, 'demote');
  const member = await ask(other);
  await call(show, role.page, 410);
  await role.poll(410);
  samePrivate((await member.poll(403)).error, member.error);
  await team.deactivate(1);
  await call(answer, { ...member.page, allow: false }, 410);
  await create(await here(), {}, 404);
  const uid = await ask(twin, {}, '/second');
  const full = await ask(twin, {}, '/second'), shownFull = await ask(twin, {}, '/second');
  const proofBeforeFull = await press(full);
  for (let i = 0; i < 100; ++i) await second.invitation(`not-a-real-full-invite-${i}`);
  // Reaching the invite limit refuses the operation, not the requester. Both hear the same refusal.
  const refusal = await call(answer, proofBeforeFull);
  assert.equal(refusal.outcome, 'refused');
  assert.equal((await full.poll(409)).error.message, refusal.message);
  assert.equal((await call(show, shownFull.page)).outcome, 'refused');
  await shownFull.poll(409);
  await second.changeGrant(twin.id, 'reassign');
  await call(show, uid.page, 410);
  await uid.poll(410);
  assert.equal((await audit()).length, 8);
  await deploy();
  await uid.poll(410);
  console.log('PASS: Workspace approval lifecycle generation, role, active membership and account UID stay bound through proof and collection');
}

// Use real issued credentials for the browser, program and bot, not fixture hashes.
async function workspaceTokens({ call, check, session, sign, server, mf, deploy }) {
  const op = 'token.create', answer = 'allow.answer', show = 'allow.show';
  const teams = await mf.getDurableObjectNamespace('WORKSPACES'), team = teams.getByName('1');
  const state = async () => JSON.parse(await team.tokenState());
  const here = async () => ({ origin: original, cookie: `${name}=${(await session()).value}` });
  const bearer = made => ({ authorization: 'Bearer ' + made.secret });
  const create = (headers, input, status = 200, address = '/first') => check(status, op, input, headers, address);
  const direct = async (input, status) => create(await here(), input, status);
  const channel = (made, status = 200, address = '/first') => check(status, 'channel.show', { channel: 'general' }, bearer(made), address);
  const manage = { name: 'Manager', may: 'manage' };
  const bot = { name: '  Ship   orders ', user: '@stock', may: 'read' };
  const ask = async (who, input = bot) => {
    const { error } = await create(bearer(who), input, 403);
    assert.ok(error.code === 'needs_person' && error.open_url.startsWith(original + '/account/allow#'));
    const page = { secret: new URL(error.open_url).hash.slice(1) };
    const again = { ...input, question: error.question };
    const poll = (status = 200) => create(bearer(who), again, status);
    samePrivate((await poll(403)).error, error);
    return { error, page, again, poll };
  };
  const press = async q => {
    const shown = await call(show, q.page);
    assert.equal(shown.prove, 'passkey');
    return { ...q.page, allow: true, ...await sign(shown.start) };
  };
  const fault = async (at, run, when) => {
    await server.faultAt(at, when);
    try { return await run(); } finally { await server.faultAt(null); }
  };
  await team.tokenTargets();
  await call('workspace.create', { address: 'second', name: 'Second' });
  await create({}, manage, 401);
  await create({ ...await here(), origin: moved }, manage, 403);
  await create(await here(), manage, 404, '/nowhere');
  const account = await call('account.create_token', manage);
  await create({ ...await here(), ...bearer(account) }, manage, 401);
  await call(op, manage, 404);
  for (const [input, field] of [[{ name: ' ' }, 'name'], [{ name: 'One', manage_days: 1 }, 'manage_days'],
    [{ ...manage, manage_days: 91 }, 'manage_days'], [{ ...manage, user: 'stock' }, 'may'], [{ ...bot, user: 4 }, 'user']]) {
    assert.equal((await direct(input, 400)).error.field, field);
  }
  await direct({ ...bot, user: 'inactive' }, 409);
  await direct({ ...bot, user: 'ana' }, 403);
  await direct({ ...bot, user: '9223372036854775807' }, 404);
  const member = { origin: original, cookie: `${name}=not-a-real-session-ana` };
  await create(member, bot, 403); // A server admin is still only a member here.
  const memberKey = await create(member, manage);
  await create(bearer(memberKey), bot, 403);
  await server.staleOwner();
  assert.equal((await direct(manage, 403)).error.prove, 'passkey');
  await call('auth.finish', await sign());
  const own = await direct({ name: '  My   laptop ', user: 'owner' });
  assert.ok(/^moot_[\w-]{43}$/.test(own.secret));
  samePrivate(own.token, { id: 2, name: 'My laptop', user_id: 1, may: 'write', manage_until: null,
    created_at: own.token.created_at, created_by: 1, current: false, last_hour: 0, last_used_at: null });
  await channel(own);
  await channel(own, 401, '/second');
  await check(401, 'account.list_tokens', {}, bearer(own));
  await check(401, 'account.create_token', manage, bearer(own));
  await create({ ...await here(), ...bearer(own) }, {}, 403);
  const program = await direct(manage);
  assert.equal(program.token.manage_until - program.token.created_at, 7 * 86_400_000);
  assert.deepEqual(await state(), { tokens: [[1, 2, 2, 32], [2, 1, 1, 32], [3, 1, 1, 32]], actions: [] });
  const robot = await direct(bot);
  await channel(robot);
  assert.equal((await create(bearer(robot), {}, 403)).error.message, 'A bot cannot do this.');
  await create(bearer(program), { ...bot, user: 'incoming' }, 400);
  await create(bearer(program), { ...bot, user: 'ana' }, 403);
  assert.deepEqual((await state()).actions, [[4, 3, 1, 'session', null, null]]);
  console.log('PASS: browser token.create, fresh proof, real workspace and server boundaries, member and bot limits, webhook refusal and audit');

  const q = await ask(program), other = await ask(program, manage);
  samePrivate(q.error.about, { action: 'Create an access token', workspace: 'First', lines: ['“Ship orders”, for @stock, may read'],
    input: { name: 'Ship orders', may: 'read', user: 3 } });
  samePrivate(other.error.about.input, { ...manage, user: 1, manage_days: 7 });
  const view = await call(show, q.page);
  assert.deepEqual([view.operation, view.workspace_address, view.asked_with.token_id, view.lines], [op, 'first', program.token.id, q.error.about.lines]);
  await create(bearer(memberKey), q.again, 410);
  await create(await here(), q.again, 410);
  await create(bearer(program), q.again, 401, '/second');
  await check(410, 'invite.create', { question: q.error.question }, bearer(program), '/first');
  await create(bearer(program), { ...q.again, may: 'write' }, 400);
  await create(bearer(program), { ...q.again, user: 'owner' }, 400);
  await create(bearer(program), { ...q.again, name: 'Other' }, 400);
  samePrivate((await create(bearer(program), { ...q.again, user: 'stock' }, 403)).error, q.error);
  await call(answer, { ...other.page, allow: true, ...await sign(view.start) }, 400);
  await call(answer, { ...other.page, allow: false });
  assert.equal((await other.poll(403)).error.code, 'forbidden');
  const changed = await press(q);
  await team.renameBot(3, 'orders');
  await team.bot('stock'); // The handle now names another bot, but the preview pinned id 3.
  await call(answer, changed, 409);
  const again = await call(show, q.page);
  samePrivate(again.lines, ['“Ship orders”, for @orders, may read']);
  const proof = { ...q.page, allow: true, ...await sign(again.start) };
  samePrivate(await call(answer, proof), { outcome: 'done', message: null });
  await call(answer, proof, 410);
  const made = await q.poll();
  assert.ok(made.token.user_id === 3 && made.token.created_by === 1 && made.token.name === 'Ship orders');
  assert.ok(!JSON.stringify(await call(show, q.page)).includes(made.secret));
  await channel(made);
  await team.changeGrant(program.token.id, 'expire');
  await create(bearer(program), bot, 403);
  const lost = await fault('after token request', () => q.poll(503));
  assert.ok(lost.error.code === 'unavailable' && lost.error.message.includes('send it again'));
  samePrivate(await q.poll(), made);
  await team.changeGrant(program.token.id, 'revoke');
  samePrivate(await create(bearer(program), { ...q.again, user: 3, name: 'Ship orders' }), made);
  await create(bearer(program), { ...q.again, user: 6 }, 401);
  assert.deepEqual((await state()).actions, [[4, 3, 1, 'session', null, null], [5, 3, 1, 'session', null, 3]]);
  console.log('PASS: canonical bot target, changed preview, cancellation, private passkey approval and scoped collection after token expiry and revocation');

  const issuer = await direct(manage);
  const complete = async (issue, at, when) => {
    const assertion = await press(issue);
    return fault(at, () => call(answer, assertion), when);
  };
  const renamed = await ask(issuer), prior = await state(), oldProof = await press(renamed);
  const oldBrowser = await here();
  await wait(10); // A renewed deadline would be observably different.
  const mismatch = await fault('rename at commit', () => call(answer, oldProof, 409));
  assert.equal(mismatch.error.code, 'conflict');
  assert.equal(mismatch.error.message, 'This changed since you looked. Look again.');
  assert.deepEqual(await state(), prior);
  assert.equal(await server.memoryUntil(), renamed.error.expires_at);
  samePrivate((await renamed.poll(403)).error, renamed.error);
  await check(401, show, renamed.page, oldBrowser);
  await call(answer, oldProof, 400);
  const reviewed = await call(show, renamed.page);
  assert.equal(reviewed.expires_at, renamed.error.expires_at);
  samePrivate(reviewed.lines, ['“Ship orders”, for @replaced, may read']);
  const confirm = { ...renamed.page, allow: true, ...await sign(reviewed.start) };
  samePrivate(await call(answer, confirm), { outcome: 'done', message: null });
  const accepted = await renamed.poll();
  assert.equal(accepted.token.user_id, 6);
  await channel(accepted);
  samePrivate(await renamed.poll(), accepted);
  assert.deepEqual((await state()).actions, [...prior.actions, [accepted.token.id, 6, 1, 'session', null, issuer.token.id]]);
  await team.renameBot(6, 'stock');
  console.log('PASS: transactional preview mismatch reopens the same question with its original deadline and requires a new passkey review');

  const unchangedAfterReview = await state();
  const conflict = await ask(issuer);
  // Even the exact same public error text is not the typed no-write reply.
  samePrivate(await complete(conflict, 'ordinary conflict'), { outcome: 'refused', message: mismatch.error.message });
  assert.equal((await conflict.poll(409)).error.message, mismatch.error.message);
  const late = await ask(issuer), lateProof = await press(late);
  await wait(10); // Running is live, but there is no Open time left to resume.
  await fault('rename at commit', () => call(answer, lateProof, 410), late.error.expires_at);
  await team.renameBot(6, 'stock');
  assert.deepEqual(await state(), unchangedAfterReview);

  const across = await ask(issuer, { ...manage, manage_days: 1 });
  await wait(10);
  assert.equal((await complete(across, 'clock after create', across.error.expires_at + 1)).outcome, 'done');
  const short = await across.poll();
  await channel(short);
  assert.equal(short.token.manage_until - short.token.created_at, 86_400_000);
  const before = await state();
  const over = await ask(issuer);
  assert.equal((await complete(over, 'clock after create', over.error.expires_at + 600_000)).outcome, 'refused');
  await over.poll(410);
  assert.deepEqual(await state(), before);
  await fault('clock after create', () => direct(bot, 403), Date.now() + 700_000);
  assert.deepEqual(await state(), before);
  await fault('end session after create', () => direct(bot, 401));
  assert.deepEqual(await state(), before);
  await call('auth.finish', await sign());
  const ended = await ask(issuer);
  assert.equal((await complete(ended, 'end session after create')).outcome, 'refused');
  await ended.poll(401);
  assert.deepEqual(await state(), before);
  await call('auth.finish', await sign());
  const expired = await ask(issuer);
  assert.equal((await complete(expired, 'expire after create')).outcome, 'refused');
  await expired.poll(410);
  assert.deepEqual(await state(), before);
  const revoked = await direct(manage), pending = await ask(revoked);
  const invitation = await check(403, 'invite.create', {}, bearer(revoked), '/first');
  const page = { secret: new URL(invitation.error.open_url).hash.slice(1) };
  await call(show, page);
  assert.equal((await complete(pending, 'revoke at commit')).outcome, 'refused');
  await pending.poll(410);
  await call(show, page, 410);
  assert.deepEqual(await state(), before);
  console.log('PASS: live Running claim outlasts Open; expired claim, ended session and late grant loss never issue a token or leave an audit');

  for (const at of ['manage deadline', 'idle deadline', 'no deadline']) {
    const requester = await direct({ ...manage, manage_days: 90 });
    const pending = await ask(requester), snapshot = await state();
    const deadline = Date.now() + 60_000;
    assert.equal((await complete(pending, at, deadline)).outcome, 'refused');
    await pending.poll(410);
    assert.deepEqual(await state(), snapshot);
  }
  console.log('PASS: requester management and idle deadlines are checked at receipt, including equality and a missing management deadline');

  const warning = 'The token may have been created. Check your tokens and revoke any unwanted token before asking again.';
  for (const [at, count] of [['before CreateToken', 0], ['after CreateToken', 1], ['malformed CreateToken', 1],
    ['before UndoToken', 1], ['after UndoToken', 0], ['replace before undo', 1], ['lost confirmation and undo', 0]]) {
    const issue = await ask(await direct(manage)), snapshot = await state();
    const page = await complete(issue, at);
    samePrivate(page, { outcome: 'refused', message: warning });
    const result = await issue.poll(500);
    assert.ok(result.error.code === 'internal' && result.error.message === warning && !result.secret);
    samePrivate(await issue.poll(500), result);
    const after = await state();
    assert.equal(after.tokens.length - snapshot.tokens.length, count);
    assert.equal(after.actions.length - snapshot.actions.length, count);
    assert.deepEqual(after.tokens.slice(0, snapshot.tokens.length), snapshot.tokens);
  }
  const requesting = await direct(manage), unchanged = await state();
  for (const at of ['after ConfirmToken', 'before ConfirmToken']) {
    const request = await ask(requesting);
    const refused = await complete(request, at);
    const result = await request.poll(500);
    const message = 'No token was issued. Start a new request for approval.';
    assert.ok(result.error.code === 'internal' && result.error.message === message && !result.secret);
    samePrivate(refused, { outcome: 'refused', message });
    const shown = await call(show, request.page);
    samePrivate({ outcome: shown.outcome, message: shown.message }, refused);
    samePrivate(await fault('after token request', () => request.poll(503)), lost);
    samePrivate(await request.poll(500), result);
    assert.deepEqual(await state(), unchanged);
  }
  console.log('PASS: a lost confirmation followed by confirmed undo is terminal for the approving page and program, not a cached 503');
  await fault('after ConfirmToken', () => direct(bot, 503));
  assert.deepEqual(await state(), unchanged);
  await team.loseWorkspaceReceipt();
  assert.ok((await direct(bot, 500)).error.message === warning);
  const outer = await fault('after token request', () => direct(bot, 503));
  samePrivate(outer, lost);
  assert.equal((await state()).tokens.length, unchanged.tokens.length + 2);
  console.log('PASS: unconfirmed token creation or guarded undo withholds credentials and never retries; lost outer responses give recovery advice');

  const full = await direct(manage), last = await ask(full, manage);
  const signature = await press(last);
  const n = (await state()).tokens.filter(([, owner]) => owner === 1).length;
  for (let i = n; i < 49; i++) await direct({ name: 'Filler' });
  // Fill the last slot inside the handoff, after all previews succeeded. Not all conflicts reopen the question.
  const refusal = await fault('full at commit', () => call(answer, signature));
  assert.equal(refusal.outcome, 'refused');
  assert.equal(refusal.message, 'There are already 50 tokens. Revoke one first.');
  assert.equal((await last.poll(409)).error.message, refusal.message);
  assert.equal((await call(show, last.page)).outcome, 'refused');
  await direct(manage, 409);
  await direct(bot);
  await team.changeGrant(full.token.id, 'demote');
  await channel(made, 401);
  await channel(own);
  await direct(bot, 403);
  await deploy();
  await last.poll(410);
  await channel(short);
  console.log('PASS: per-user token capacity at approval, bot maker demotion and durable hash authentication after loss of a private answer');
}

async function workspaceRoles({ call, check, session, sign, server, mf }) {
  const op = 'user.set_role', answer = 'allow.answer', show = 'allow.show';
  const teams = await mf.getDurableObjectNamespace('WORKSPACES'), team = teams.getByName('1');
  const state = async () => JSON.parse(await team.roleState());
  const here = async () => ({ origin: original, cookie: `${name}=${(await session()).value}` });
  const ana = { origin: original, cookie: `${name}=not-a-real-session-ana` };
  const bearer = made => ({ authorization: 'Bearer ' + made.secret });
  const token = (headers, input = { name: 'Manager', may: 'manage' }, where = '/first') =>
    check(200, 'token.create', input, headers, where);
  const channel = (made, status = 200) => check(status, 'channel.show', { channel: 'general' }, bearer(made), '/first');
  const role = (headers, input, status = 200, where = '/first') => check(status, op, input, headers, where);
  const direct = async (input, status) => role(await here(), input, status);
  const to = (user, role) => ({ user, role });
  const promote = to('@ana', 'admin'), demote = to(2, 'member'), owner = to(2, 'owner');
  const fault = async (at, run, when) => {
    await server.faultAt(at, when);
    try { return await run(); } finally { await server.faultAt(null); }
  };
  const ask = async (who, input, operation = op, address = '/first') => {
    const request = (fields, status) => check(status, operation, fields, bearer(who), address);
    const { error } = await request(input, 403);
    assert.ok(error.code === 'needs_person' && error.open_url.startsWith(original + '/account/allow#'));
    const page = { secret: new URL(error.open_url).hash.slice(1) };
    const again = { ...input, question: error.question };
    const poll = (status = 200) => request(again, status);
    samePrivate((await poll(403)).error, error);
    return { error, page, again, poll };
  };
  const press = async q => {
    const shown = await call(show, q.page);
    assert.equal(shown.prove, 'passkey');
    return { ...q.page, allow: true, ...await sign(shown.start) };
  };
  const approve = async (q, at, status) => {
    const proof = await press(q);
    return fault(at, () => call(answer, proof, status));
  };
  const pending = who => ask(who, { name: 'Pending' }, 'token.create');
  const downgraded = async who => {
    await channel(who);
    const row = (await state()).grants.find(([id]) => id === who.token.id);
    assert.deepEqual(row, [who.token.id, 'write', 0]);
  };
  await team.roleTargets();
  await role({}, promote, 401);
  await role({ ...await here(), origin: moved }, promote, 403);
  await role(ana, promote, 403); // Server admin, workspace member.
  await role(bearer(await call('account.create_token', { name: 'Server', may: 'manage' })), promote, 401);
  await direct({ ...promote, uid: 11 }, 400);
  await direct(to(3, 'admin'), 400);
  await direct(to('cal', 'owner'), 409);
  await direct(to('nobody', 'member'), 404);
  await direct(to(1, 'member'), 409); // A deactivated owner doesn't count.
  const manager = await token(await here()), member = await token(ana);
  await role(bearer(member), promote, 403);
  const memberQuestion = await pending(member);
  const originalState = await state();
  const noop = await role(bearer(manager), demote);
  assert.equal(noop.role, 'member');
  assert.deepEqual(Object.keys(noop).sort(), ['avatar_url', 'created_at', 'deactivated_at', 'handle', 'id', 'kind', 'name', 'role', 'status']);
  await server.staleOwner();
  samePrivate(await direct(demote), noop);
  assert.equal((await direct(promote, 403)).error.prove, 'passkey');
  assert.deepEqual(await state(), originalState);
  samePrivate((await memberQuestion.poll(403)).error, memberQuestion.error);
  await call('auth.finish', await sign());
  const admin = await direct(promote);
  assert.deepEqual(admin, { ...noop, role: 'admin' });
  assert.equal(await server.memoryUntil(), 0);
  await downgraded(member);
  await role(bearer(member), promote, 403);
  for (const input of [to(1, 'member'), to(1, 'owner'), owner]) await role(ana, input, 403);
  const adminGrant = await token(ana), bot = await token(ana, { name: 'Stock', user: 3 });
  const otherBot = await token(await here(), { name: 'Other', user: 3 });
  const open = await ask(adminGrant, demote);
  samePrivate(open.error.about.lines, ['@ana, “Ana”: from admin to member',
    'Bots whose token they made, and webhooks they made, stop until an admin makes new ones.']);
  await direct(owner);
  await downgraded(adminGrant);
  assert.equal(await server.memoryUntil(), 0);
  const ownerGrant = await token(ana);
  await direct(promote);
  await downgraded(ownerGrant);
  await channel(bot);
  const before = await state();
  assert.deepEqual(before.events.map(user => user.role), ['admin', 'owner', 'admin']);
  assert.deepEqual(before.events[0], admin);
  assert.deepEqual(before.actions, before.events.map(user => [2, 2, 1, 'session', null, null, user.role]));
  console.log('PASS: user.set_role browser freshness, hierarchy, last active owner, exact no-op, public event and audit; every change ends management only');

  const live = await token(ana), liveQuestion = await pending(live);
  const warning = 'The role may have changed. Check the person’s role before asking again.';
  for (const at of ['before CreateRole', 'rollback role']) {
    assert.equal((await fault(at, () => direct(demote, 500))).error.message, warning);
    assert.equal(await server.lastLookup(), '1:CheckRoleLoss');
    assert.equal(await server.memoryUntil(), liveQuestion.error.expires_at);
    samePrivate((await liveQuestion.poll(403)).error, liveQuestion.error);
    assert.deepEqual(await state(), { ...before, grants: [...before.grants, [live.token.id, 'manage', 1]] });
    await channel(bot);
  }
  assert.equal((await fault('lost role receipt', () => direct(demote, 500))).error.message, warning);
  assert.equal(await server.memoryUntil(), 0);
  await downgraded(live);
  await channel(bot, 401);
  await channel(otherBot);
  assert.equal((await state()).grants.some(([id]) => id === bot.token.id), false);
  assert.deepEqual((await state()).events, [...before.events, noop]);
  for (const [at, input] of [['malformed CreateRole', promote], ['unknown role', demote]]) {
    const question = await pending(await token(ana));
    assert.equal((await fault(at, () => direct(input, 500))).error.message, warning);
    assert.equal(await server.memoryUntil(), at === 'unknown role' ? question.error.expires_at : 0);
    assert.equal((await state()).roles[1], input.role);
    if (at === 'unknown role') {
      await check(410, show, question.page, ana);
      assert.equal(await server.memoryUntil(), 0);
    }
  }
  console.log('PASS: rollback, missing or malformed role receipt and unavailable readback preserve uncertainty and retire only confirmed losses, including bot grants');

  const q = await ask(manager, promote), no = await ask(manager, owner);
  samePrivate(q.error.about, { action: 'Change somebody’s role', workspace: 'First', lines: ['@ana, “Ana”: from member to admin'], input: to(2, 'admin') });
  samePrivate(no.error.about.lines, ['@ana, “Ana”: from member to owner',
    'An owner can do everything you can, also change your role or deactivate you.']);
  await role(bearer(manager), { ...q.again, role: 'owner' }, 400);
  await role(bearer(manager), { ...q.again, user: 1 }, 400);
  await role(bearer(manager), q.again, 401, '/second');
  await call(answer, { ...no.page, allow: false });
  assert.equal((await no.poll(403)).error.code, 'forbidden');
  const prior = await state();
  const retryPreview = async question => {
    const proof = await press(question), old = await here();
    const step = await fault('lost final preview', () => call(answer, proof, 503));
    assert.equal(step.error.code, 'unavailable');
    await check(401, show, question.page, old); // Accepted proof still rotates the cookie.
    await call(answer, proof, 400);
    samePrivate((await question.poll(403)).error, question.error);
  };
  await retryPreview(q);
  assert.deepEqual(await state(), prior);
  const siblingState = [await team.invites(), await team.tokenState()];
  for (const sibling of [await ask(manager, {}, 'invite.create'), await pending(manager)]) {
    await retryPreview(sibling);
    assert.equal((await call(show, sibling.page)).expires_at, sibling.error.expires_at);
    await call(answer, { ...sibling.page, allow: false });
    assert.equal((await sibling.poll(403)).error.code, 'forbidden');
  }
  samePrivate([await team.invites(), await team.tokenState()], siblingState);
  const fulfilled = await ask(manager, promote), replaced = await ask(manager, promote);
  await approve(q, 'rename role target', 409);
  assert.deepEqual(await state(), prior);
  samePrivate((await q.poll(403)).error, q.error);
  const review = await call(show, q.page);
  assert.equal(review.expires_at, q.error.expires_at);
  samePrivate(review.lines, ['@another, “Ana”: from member to admin']);
  await team.bot('ana'); // The original handle no longer belongs to this user.
  const proof = { ...q.page, allow: true, ...await sign(review.start) };
  assert.equal((await call(answer, proof)).outcome, 'done');
  await call(answer, proof, 410);
  const made = await q.poll();
  assert.deepEqual(made, { ...admin, handle: 'another' });
  samePrivate(await role(bearer(manager), { ...q.again, user: 2 }), made);
  assert.deepEqual((await state()).actions.at(-1), [2, 2, 1, 'session', null, manager.token.id, 'admin']);
  assert.deepEqual((await state()).events, [...prior.events, made]);
  await channel(bot, 401); // Neither a promotion nor a new token brings the bot's old secret back.
  console.log('PASS: role approval pins the user through handle reuse, reopens drift without extending the deadline and commits once after a new review');

  const initial = await state();
  const done = await call(show, fulfilled.page);
  assert.equal(done.outcome, 'done');
  assert.ok(done.start === null && done.prove === null && !done.needs_passkey);
  assert.equal(done.expires_at, fulfilled.error.expires_at);
  samePrivate(await call(show, fulfilled.page), done);
  await call(answer, { ...fulfilled.page, allow: false }, 410);
  samePrivate(await fulfilled.poll(), made);
  await team.changeRoleFixture('replace role target'); // Same visible user, role and id, different private account.
  assert.equal((await call(show, replaced.page)).outcome, 'refused');
  await replaced.poll(409);
  await team.changeRoleFixture('restore role target');
  assert.deepEqual(await state(), initial);
  console.log('PASS: a role already granted finishes on review without proof, mutation or private identity substitution');
  const change = await ask(manager, owner);
  await team.changeRoleFixture('replace role target');
  assert.equal((await call(show, change.page)).outcome, 'refused');
  await change.poll(409);
  await team.changeRoleFixture('restore role target');
  const swapped = await ask(manager, owner);
  assert.equal((await approve(swapped, 'replace role target')).outcome, 'refused');
  await swapped.poll(409);
  await team.changeRoleFixture('restore role target');
  const actor = await ask(manager, demote);
  assert.equal((await approve(actor, 'demote actor')).outcome, 'refused');
  await actor.poll(410);
  await team.changeRoleFixture('restore owner');
  assert.deepEqual(await state(), initial);
  const expired = await token(await here()), revoked = await ask(expired, demote);
  assert.equal((await approve(revoked, 'expire at role commit')).outcome, 'refused');
  await revoked.poll(410);
  const timed = await ask(manager, owner), stale = await press(timed);
  await fault('expire approver', () => call(answer, stale, 401));
  await call('auth.finish', await sign());
  const fresh = await press(timed);
  await fault('late role', () => call(answer, fresh, 410), timed.error.expires_at);
  const ends = await ask(manager, owner), lastProof = await press(ends);
  await wait(10); // The Running claim can still be live when the Open window closes.
  await fault('lost final preview', () => call(answer, lastProof, 410), ends.error.expires_at);
  await call(show, ends.page, 410);
  await ends.poll(410);
  console.log('PASS: losing a final Workspace preview leaves the original question retryable only until its original deadline');
  assert.deepEqual((await state()).events, initial.events);
  await direct(owner);
  const last = await ask(manager, to(1, 'admin'));
  assert.equal((await approve(last, 'only owner')).outcome, 'refused');
  assert.equal((await last.poll(409)).error.message, 'Make someone else an owner first.');
  const unchanged = await state(), already = await ask(manager, to(2, 'admin'));
  assert.equal((await approve(already, 'already changed')).outcome, 'done');
  samePrivate(await already.poll(), made);
  assert.deepEqual(await state(), { ...unchanged, roles: ['owner', 'admin'] });
  console.log('PASS: role write rechecks private account identity, actor, grant expiry, proving session, deadline, last owner and transactional no-op');

  const loss = await ask(manager, owner);
  const priorCount = (await state()).events.length;
  samePrivate(await approve(loss, 'after CreateRole'), { outcome: 'refused', message: warning });
  for (let i = 0; i < 2; ++i) assert.equal((await loss.poll(500)).error.message, warning);
  assert.equal((await state()).events.length, priorCount + 1);
  await call('workspace.create', { address: 'second', name: 'Second' });
  const other = await token(await here(), undefined, '/second');
  const separate = await ask(other, { name: 'Another' }, 'token.create', '/second');
  const mine = await ask(manager, to(1, 'member'));
  const sibling = await ask(manager, {}, 'invite.create'), sibling2 = await pending(await token(await here()));
  await press(sibling);
  assert.equal((await approve(mine)).outcome, 'done');
  await call(show, sibling.page, 410);
  await call(show, sibling2.page, 410);
  samePrivate((await separate.poll(403)).error, separate.error);
  await downgraded(manager);
  assert.equal((await fault('after role request', () => mine.poll(503))).error.code, 'unavailable');
  const steppedDown = await mine.poll();
  assert.deepEqual([steppedDown.id, steppedDown.role], [1, 'member']);
  samePrivate(await mine.poll(), steppedDown);
  samePrivate(await already.poll(), made);
  assert.equal((await loss.poll(500)).error.message, warning);
  assert.deepEqual((await state()).events.slice(priorCount).map(user => user.role), ['owner', 'member']);
  await role(bearer(other), mine.again, 410, '/second');
  console.log('PASS: lost approved role reply is terminal; self-demotion retires sibling approvals, not another workspace, ordinary access or completed answers');
}

export async function login(config, resourcePersistencePath) {
  const browser = await chromium.launch();
  const page = await browser.newPage();
  const setup = { token: secret(), workspace_name: 'First', workspace_address: 'first', name: 'Owner', handle: 'owner' };
  const owner = (key, at = Date.now()) => `owner:${at}:${key}`;
  let mf, site, server, pages = false, storage = resourcePersistencePath;
  const boot = async (rescue = '', version = 'one', address = original, key = setup.token, provider = false) => {
    await mf?.dispose();
    site = address;
    const env = { ...config.env, MOOT_URL: text(site), MOOT_SETUP_KEY: text(key), MOOT_RESCUE_KEY: text(rescue),
      VERSION: { type: 'json', value: { id: version } } };
    if (provider) Object.assign(env, providerBindings());
    mf = new Miniflare({ host: '127.0.0.1', port: 0, cf: false, enableDevRegistry: false,
      resourcePersistencePath: storage, workers: [isolated({ config: { ...config, env } })] });
    server = undefined;
    const receipt = await post('server.info', {}, { 'moot-deployment': 'not-the-deployment' });
    assert.equal(receipt.status, 200);
    assert.equal(receipt.headers.get('moot-deployment'), version);
    assert.equal(receipt.headers.get('cache-control'), 'no-store');
    await receipt.json();
  };
  const deploy = async (...options) => {
    await boot(...options);
    server = (await mf.getDurableObjectNamespace('SERVER')).getByName('server');
  };
  const post = (op, input = {}, headers = { origin: site }, workspace = '') => mf.dispatchFetch(`${site}${workspace}/api/v1/${op}`, {
    method: 'POST', headers: { 'content-type': 'application/json', ...headers }, body: JSON.stringify(input),
  });
  const check = async (status, op, input, headers, workspace) => {
    const response = await post(op, input, headers, workspace);
    assert.equal(response.status, status, `${op}: HTTP ${response.status}`);
    return response.json();
  };
  const session = async () => (await page.context().cookies(site)).find(c => c.name === name);
  const call = (op, input = {}, status = 200) => page.evaluate(async ({ op, input, status }) => {
    const response = await fetch('/api/v1/' + op, {
      method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(input),
    });
    if (response.status !== status) throw Error(`${op}: HTTP ${response.status}, expected ${status}`);
    return response.json();
  }, { op, input, status });
  const create = async ({ attempt, options }) => ({ attempt, credential: await page.evaluate(async options => {
    const publicKey = PublicKeyCredential.parseCreationOptionsFromJSON(options.publicKey);
    return (await navigator.credentials.create({ publicKey })).toJSON();
  }, options) });
  const sign = async start => {
    const { attempt, options } = start ?? await call('auth.start');
    const credential = await page.evaluate(async options => {
      const publicKey = PublicKeyCredential.parseRequestOptionsFromJSON(options.publicKey);
      return (await navigator.credentials.get({ publicKey })).toJSON();
    }, options);
    return { attempt, credential };
  };
  try {
    const transport = async route => {
      const request = route.request();
      if (request.method() !== 'POST') {
        // Playwright serves only the built sign-in pages and static files. All POSTs go through workerd.
        const path = new URL(request.url()).pathname;
        const dist = '../../crates/moot-web/ui/dist';
        if (pages && ['/login', '/setup', '/link'].includes(path)) return route.fulfill({ path: join(dist, 'index.html') });
        if (pages && /^\/(?:assets\/[\w.-]+|theme\.js|favicon\.svg|manifest\.webmanifest)$/.test(path)) {
          return route.fulfill({ path: join(dist, path) });
        }
        return route.fulfill({ contentType: 'text/html', body: '<title>moot</title>' });
      }
      const response = await mf.dispatchFetch(request.url(), { method: 'POST', headers: await request.allHeaders(), body: request.postData() });
      await route.fulfill({ status: response.status, headers: Object.fromEntries(response.headers), body: await response.text() });
    };
    await page.route('**/*', transport);
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('WebAuthn.enable');
    const { authenticatorId } = await cdp.send('WebAuthn.addVirtualAuthenticator', { options: {
      protocol: 'ctap2', transport: 'internal', hasResidentKey: true, hasUserVerification: true,
      isUserVerified: true, automaticPresenceSimulation: true,
    } });
    await deploy('', 'zero', original, '');
    await page.goto(site);
    assert.equal((await call('server.info')).needs_setup, true);
    await call('setup.start', setup, 404);
    await deploy();
    await call('setup.start', { ...setup, token: secret() }, 404);
    await check(403, 'setup.start', setup, {});
    assert.equal(await server.memoryUntil(), 0);
    const stale = await call('setup.start', setup);
    const deadline = await server.memoryUntil();
    // The durable bucket fills before the attempt ends. The attempt owns only the memory timer.
    const wake = await server.wakeAt();
    assert.ok(wake !== null && wake < deadline);
    assert.ok(deadline > Date.now() && deadline <= Date.now() + 300_000);
    await call('server.info');
    assert.equal(await server.memoryUntil(), deadline);
    await deploy();
    assert.equal(await server.memoryUntil(), 0);
    await call('setup.finish', { attempt: stale.attempt, credential: {} }, 400);
    const older = await call('setup.start', setup);
    const previous = await server.memoryUntil();
    await wait(5); // Distinct deadlines even on fast machines.
    const newer = await call('setup.start', setup);
    assert.ok(await server.memoryUntil() > previous);
    await call('setup.finish', { attempt: newer.attempt, credential: {} }, 400);
    assert.equal(await server.memoryUntil(), previous);
    await call('setup.finish', { attempt: older.attempt, credential: {} }, 400);
    assert.equal(await server.memoryUntil(), 0);
    const first = await create(await call('setup.start', setup));
    const second = await create(await call('setup.start', setup));
    await check(403, 'setup.finish', first, { origin: moved });
    const race = await Promise.all([post('setup.finish', first), post('setup.finish', second)]);
    assert.deepEqual(race.map(r => r.status).sort(), [200, 409]);
    const winner = race.findIndex(r => r.status === 200);
    const cookie = race[winner].headers.get('set-cookie');
    assert.ok(cookie?.startsWith(name + '='));
    const done = await race[winner].json();
    assert.equal(done.account.server_admin, true);
    assert.equal(done.workspace.address, 'first');
    assert.deepEqual({ ...await server.access() }, { accounts: 1, sessions: 1, passkeys: 1, setup: 1, rescued: 0, used: 1 });
    const other = [second, first][winner];
    await cdp.send('WebAuthn.removeCredential', { authenticatorId, credentialId: Buffer.from(other.credential.id, 'base64url').toString('base64') });
    await check(200, 'auth.logout', {}, { cookie: cookie.split(';')[0], origin: site });
    const interrupted = await sign();
    assert.ok(await server.memoryUntil() > Date.now());
    await boot(); // No fixture stub to keep Server alive during sign-in.
    await call('auth.finish', interrupted, 400);
    assert.ok(!await session());
    await call('setup.start', setup, 409);
    assert.equal((await call('server.info')).needs_setup, false);
    console.log('PASS: real Worker setup, no key, wrong key and origin, eviction, concurrent finishes, one account, reservation and audit');

    const login = await sign();
    await wait(17_000); // Longer than workerd's ordinary idle window.
    await check(403, 'auth.finish', login, { origin: site, 'sec-fetch-site': 'cross-site' });
    assert.equal((await call('auth.finish', login)).handle, 'owner');
    console.log('PASS: real passkey sign-in across 17 seconds of natural idle with no fixture stub');
    const before = await session();
    assert.ok(before?.secure && before.httpOnly && before.sameSite === 'Lax' && before.path === '/');
    assert.ok(Math.abs(before.expires - Date.now() / 1000 - 90 * 86400) < 60);
    await call('auth.finish', login, 400);
    await call('auth.finish', await sign());
    assert.ok((await session()).value !== before.value);
    await check(401, 'account.show', {}, { origin: site, cookie: `${name}=${before.value}` });
    const devices = await call('auth.list_sessions');
    assert.equal(devices.count, 1);
    assert.ok(devices.items[0].current && devices.items[0].user_agent.includes('Chrome'));
    const saved = `${name}=${(await session()).value}`;
    const made = await call('account.sign_in_link');
    const there = await post('auth.use_link', { token: new URL(made.url).hash.slice(1) });
    assert.equal(there.status, 200);
    const elsewhere = there.headers.get('set-cookie').split(';')[0];
    await there.json();
    const both = await call('auth.list_sessions');
    assert.equal(both.count, 2);
    const session_id = both.items.find(one => !one.current).id;
    await call('auth.revoke_session', { session_id });
    await check(401, 'account.show', {}, { origin: site, cookie: elsewhere });
    await call('auth.revoke_session', { session_id }, 404);
    await call('auth.logout');
    assert.ok(!await session());
    await deploy();
    await check(401, 'account.show', {}, { origin: site, cookie: saved });
    const link = { token: secret() };
    await server.link(link.token, Date.now() + 60_000);
    await check(403, 'auth.use_link', link, { origin: moved });
    await call('auth.use_link', link);
    await call('auth.use_link', link, 404);
    await call('auth.logout');
    console.log('PASS: real assertions, secure cookie rotation and revocation, devices and single-use links after restart');

    await server.earlier();
    const malformed = { token: secret() };
    await deploy(owner(`other:${Date.now()}:${malformed.token}`));
    await call('auth.use_link', malformed, 404);
    const rescue = { token: secret() };
    await deploy(owner(rescue.token, Date.now() - 600_000));
    await call('auth.use_link', rescue, 404);
    await deploy(owner(rescue.token), 'two');
    await call('auth.use_link', rescue, 404);
    const active = secret(), at = Date.now();
    await deploy(owner(active, at));
    assert.equal(await server.expired(active, at + 600_000), 404);
    await call('auth.use_link', { token: active }, 404); // Even a backward clock step cannot revive it.
    const retired = { token: secret() };
    const old = owner(retired.token);
    await deploy(old, 'before');
    await deploy('', 'removed');
    await deploy(old, 'before');
    await call('auth.use_link', retired, 404);
    const carried = { token: secret() };
    const same = owner(carried.token);
    await deploy(same, 'before');
    await deploy(same, 'after');
    await call('auth.use_link', carried, 404);
    const renamed = { token: secret() };
    const beforeRename = owner(renamed.token);
    await deploy(beforeRename);
    await call('auth.finish', await sign());
    await call('account.update', { handle: '@Owner' });
    assert.equal(await server.rescueActive(), 1);
    await server.faultAt('before Reconcile');
    assert.equal((await call('account.update', { handle: 'another' })).handle, 'another');
    assert.equal(await server.rescueActive(), 0);
    assert.equal((await server.info('first')).dirty, 1);
    await call('auth.use_link', renamed, 404);
    await deploy(beforeRename);
    assert.equal(await server.runRepair(), true);
    assert.equal((await server.info('first')).dirty, 0);
    await call('account.update', { handle: 'owner' });
    await call('auth.logout');
    await call('auth.use_link', renamed, 404);
    const demoted = { token: secret() };
    await deploy(owner(demoted.token));
    await call('auth.finish', await sign());
    const role = server_admin => ({ account: '@Owner', server_admin });
    const setAdmin = 'account.set_admin';
    await call(setAdmin, role(false), 409); // The only administrator stays one.
    await server.seed();
    await server.staleOwner();
    assert.equal((await call(setAdmin, role(true))).id, 1);
    await call(setAdmin, { account: 'absent', server_admin: true }, 404);
    assert.equal((await call(setAdmin, role(false), 403)).error.prove, 'passkey');
    assert.equal((await call('account.create_token', { name: 'stale' }, 403)).error.prove, 'passkey');
    await call('auth.finish', await sign());
    const browserHeaders = { origin: site, cookie: `${name}=${(await session()).value}` };
    const firstTeam = (await mf.getDurableObjectNamespace('WORKSPACES')).getByName('1');
    await firstTeam.token('moot_not-a-real-token', 'read');
    const manages = await accountTokens(server, call, check, browserHeaders);
    const ownLink = await call('account.sign_in_link');
    await check(200, 'account.list', {}, manages);
    assert.equal(await server.rescueActive(), 1);
    assert.equal((await call(setAdmin, role(false))).server_admin, false);
    assert.equal(await server.rescueActive(), 0);
    await call(setAdmin, role(true), 403);
    const downgraded = (await check(200, 'account.list_tokens', {}, manages)).items.find(item => item.current);
    assert.deepEqual([downgraded.may, downgraded.manage_until], ['write', null]);
    await call('auth.use_link', { token: new URL(ownLink.url).hash.slice(1) }, 404);
    await call('auth.logout');
    await call('auth.use_link', demoted, 404);
    const promote = { origin: site, cookie: `${name}=not-a-real-session-ana` };
    await check(200, setAdmin, role(true), promote);
    await check(200, setAdmin, role(true), promote);
    await check(403, 'account.list', {}, manages);
    assert.deepEqual(JSON.parse(await server.accountActions()), [
      [setAdmin, 1, 'session', null, null, 'account', 1, 1, 'account'],
      [setAdmin, 11, 'session', null, null, 'account', 1, 1, 'server_admin'],
    ]);
    await call('auth.use_link', demoted, 404);
    console.log('PASS: stale sessions, no-op and last administrator, real demotion, retired rescue and links, downgraded grants and role audit');
    const fresh = { token: secret() };
    await deploy('', 'three', moved, '');
    await page.goto(site);
    const envelope = owner(fresh.token);
    await deploy(envelope, 'four', moved, '');
    for (const headers of [{}, { origin: original }, { origin: moved, 'sec-fetch-site': 'cross-site' },
      { origin: original, authorization: 'Bearer not-a-real-token' }]) await check(403, 'auth.use_link', fresh, headers);
    await deploy(envelope, 'four', moved, '');
    const attempts = await Promise.all([post('auth.use_link', fresh), post('auth.use_link', fresh)]);
    assert.deepEqual(attempts.map(r => r.status).sort(), [200, 404]);
    const recovered = attempts.find(r => r.status === 200).headers.get('set-cookie').split(';')[0];
    await page.context().addCookies([{ name, value: recovered.slice(name.length + 1), url: site, secure: true, httpOnly: true }]);
    const oldKeys = (await call('passkey.list')).items;
    assert.equal(oldKeys.length, 1);
    assert.equal(oldKeys[0].works_here, false);
    const addition = await create(await call('passkey.start'));
    const added = await call('passkey.finish', addition);
    assert.equal(added.host, new URL(moved).hostname);
    assert.ok(added.works_here && added.current);
    await check(401, 'account.show', {}, { origin: site, cookie: recovered });
    const renamedKey = await call('passkey.update', { passkey_id: added.id, name: 'New address' });
    assert.equal(renamedKey.name, 'New address');
    await call('passkey.delete', { passkey_id: added.id }, 409);
    await call('passkey.delete', { passkey_id: oldKeys[0].id });
    await check(401, 'account.list_tokens', {}, manages);
    assert.equal((await call('account.list_tokens')).count, 0);
    await call('auth.logout');
    await call('auth.finish', await sign());
    assert.equal((await call('account.show')).sign_in_links.length, 1);
    const audit = await server.access();
    assert.equal(audit.rescued, 1);
    assert.equal(audit.used, 2);
    await deploy(envelope, 'four', moved, '');
    await call('auth.use_link', fresh, 404);
    await deploy(owner(fresh.token), 'five', moved, '');
    await call('auth.use_link', fresh, 404);
    console.log('PASS: rescue expiry from activation, retirement, admin recheck, hostname change, concurrent redemption and permanent replay refusal');
    let limited;
    for (let i = 0; i < 130; ++i) {
      const response = await post('auth.use_link', { token: 'wrong' });
      if (response.status === 429) { limited = response; break; }
      assert.equal(response.status, 404);
    }
    assert.ok(Number(limited?.headers.get('retry-after')) > 0);
    console.log('PASS: rejected link guesses charge the address bucket and return Retry-After');

    storage = join(resourcePersistencePath, 'approval');
    const clearKeys = () => cdp.send('WebAuthn.clearCredentials', { authenticatorId });
    await page.context().clearCookies();
    await clearKeys();
    await deploy();
    await page.goto(site);
    await call('setup.finish', await create(await call('setup.start', setup)));
    await server.seed();
    await approvals({ call, check, post, session, sign, create, server, deploy, clearKeys });

    storage = join(resourcePersistencePath, 'workspace-approval');
    await page.context().clearCookies();
    await clearKeys();
    await deploy();
    await page.goto(site);
    await call('setup.finish', await create(await call('setup.start', setup)));
    await server.seed();
    await workspaceApproval({ call, check, post, session, sign, server, mf, deploy });

    storage = join(resourcePersistencePath, 'workspace-tokens');
    await page.context().clearCookies();
    await clearKeys();
    await deploy();
    await page.goto(site);
    await call('setup.finish', await create(await call('setup.start', setup)));
    await server.seed();
    await workspaceTokens({ call, check, session, sign, server, mf, deploy });

    storage = join(resourcePersistencePath, 'workspace-roles');
    await page.context().clearCookies();
    await clearKeys();
    await deploy();
    await page.goto(site);
    await call('setup.finish', await create(await call('setup.start', setup)));
    await server.seed();
    await workspaceRoles({ call, check, session, sign, server, mf });

    storage = join(resourcePersistencePath, 'provider-approval');
    await page.context().clearCookies();
    await clearKeys();
    await deploy('', 'provider', original, setup.token, true);
    await page.goto(site);
    await call('setup.finish', await create(await call('setup.start', setup)));
    await providerApproval({ call, check, page, sign, server, mf });

    storage = join(resourcePersistencePath, 'registration');
    await page.context().clearCookies();
    await cdp.send('WebAuthn.clearCredentials', { authenticatorId });
    await deploy();
    await page.goto(site);
    await server.seed();
    const admin = { origin: site, cookie: `${name}=not-a-real-session-ana` };
    await check(200, 'workspace.create', { name: 'One', address: 'one' }, admin);
    await check(200, 'workspace.create', { name: 'Two', address: 'two' }, admin);
    const demo = { handle: 'ana' };
    const missing = await check(404, 'auth.nothing', demo, {});
    assert.equal(missing.error.code, 'no_operation');
    missing.error.message = missing.error.message.replace('auth.nothing', 'auth.demo');
    for (const result of [await check(404, 'auth.demo', demo, {}), await call('auth.demo', demo, 404)]) {
      assert.ok(result.error.request);
      assert.deepEqual(result, { error: { ...missing.error, request: result.error.request } });
    }
    const team = async () => (await mf.getDurableObjectNamespace('WORKSPACES')).getByName('1');
    const step = async (op, body, expected = 200, address = '/one', headers) => {
      const response = await post(`invite.${op}`, body, headers, address);
      assert.equal(response.status, expected, `invite.${op}: HTTP ${response.status}`);
      return response.json();
    };
    const request = { name: 'Dia', handle: 'dia', token: 'not-a-real-invite' };
    await (await team()).invitation(request.token);
    const noProvider = await step('use_provider', request, 404);
    assert.equal(noProvider.error.message, 'This server has no login provider.');
    const bearer = suffix => ({ authorization: `Bearer moot_not-a-real-token-${suffix}` });
    await (await team()).token('moot_not-a-real-token-read', 'read');
    await (await team()).token('moot_not-a-real-token-write', 'write');
    const teams = await mf.getDurableObjectNamespace('WORKSPACES');
    await teams.getByName('2').token('moot_not-a-real-token-foreign', 'read');
    await step('start', request, 200, '/one', {});
    await step('start', request, 403, '/one', { cookie: admin.cookie });
    await step('start', request, 403, '/one', { ...admin, ...bearer('read') });
    for (const token of ['write', 'unknown', 'foreign']) {
      await step('start', request, 200, '/one', { cookie: admin.cookie, ...bearer(token) });
    }
    const invalid = { ...request, token: 'wrong', handle: 'ana' };
    const denied = await step('start', invalid, 404);
    samePrivate((await step('start', invalid, 404, '/nowhere')).error, denied.error);
    assert.equal((await step('start', { ...request, handle: 'ana' }, 409)).error.field, 'handle');
    const early = await step('start', request);
    await deploy();
    await step('finish', { attempt: early.attempt, credential: {} }, 400);
    const wrongWorkspace = await create(await step('start', request));
    await step('finish', wrongWorkspace, 400, '/two');
    await step('finish', wrongWorkspace, 400);
    // Chromium has the passkey, but the failed registration never attached it to an account.
    const unknown = await post('auth.finish', await sign());
    assert.equal(unknown.status, 401);
    assert.equal(unknown.headers.has('set-cookie'), false);
    assert.deepEqual(await unknown.json(), { error: {
      code: 'unauthorized', message: 'moot does not know this passkey. It may have been removed, or made at another address.',
      field: null, retry_after: null, open_url: null, question: null, expires_at: null, prove: null, about: null,
      request: unknown.headers.get('x-request-id'),
    } });
    assert.equal((await check(401, 'account.show', {}, {})).error.open_url, `${site}/account/tokens`);
    console.log('PASS: non-demo lookup matches an unknown operation; only missing tokens get a recovery URL');
    const taken = await create(await step('start', { ...request, handle: 'helper' }));
    await (await team()).bot('helper');
    assert.equal((await step('finish', taken, 409)).error.field, 'handle');
    assert.equal((await server.access()).accounts, 3);
    await page.reload();
    await cdp.send('WebAuthn.clearCredentials', { authenticatorId });
    const a = await create(await step('start', request));
    const b = await create(await step('start', { ...request, handle: 'ellie' }));
    await step('finish', a, 403, '/one', { origin: moved });
    await step('finish', a, 403, '/one', { origin: moved, ...bearer('write') });
    await step('finish', a, 403, '/one', bearer('read'));
    const finishes = await Promise.all([a, b].map(body => post('invite.finish', body, undefined, '/one')));
    assert.deepEqual(finishes.map(r => r.status).sort(), [200, 410]);
    const joined = finishes.find(r => r.ok);
    const newcomer = joined.headers.get('set-cookie').split(';')[0];
    assert.equal((await joined.json()).server_admin, false);
    assert.equal((await server.access()).accounts, 4);
    assert.equal((await server.info('one')).memberships, 2);
    assert.equal((await check(200, 'account.show', {}, { cookie: newcomer, origin: site })).workspaces[0].address, 'one');
    await step('finish', a, 400);
    for (const where of ['before', 'after']) {
      await page.reload();
      await cdp.send('WebAuthn.clearCredentials', { authenticatorId });
      const token = `not-a-real-invite-${where}`;
      await (await team()).invitation(token);
      const credential = await create(await step('start', { ...request, token, handle: where }));
      await server.faultAt(`${where} Join`);
      await server.disarm();
      assert.equal(await server.armed(), false);
      await step('finish', credential, 503, '/one', bearer('write'));
      assert.equal(await server.armed(), true);
      assert.equal((await server.info('one')).dirty, 1);
      await deploy();
      assert.equal(await server.runRepair(), true);
      assert.equal((await call('auth.finish', await sign())).handle, where);
      assert.equal((await call('account.show')).workspaces.length, where === 'after' ? 1 : 0);
      await call('invite.join', { url: `${site}/one/invite#${token}` });
      assert.equal((await call('account.show')).workspaces.length, 1);
      await call('auth.logout');
    }
    assert.equal(JSON.parse(await (await team()).state()).used, 3);
    assert.equal((await server.info('one')).memberships, 4);
    console.log('PASS: invite registration, eviction, origin, workspace binding, bot conflict, one-use race and recovery on either side of Join');

    pages = true;
    for (const width of [1280, 390]) {
      storage = join(resourcePersistencePath, `ui-${width}`);
      await page.context().clearCookies();
      await page.setViewportSize({ width, height: 844 });
      await cdp.send('WebAuthn.clearCredentials', { authenticatorId });
      const setupKey = secret(), rescueKey = secret();
      const press = label => page.getByRole('button', { name: label, exact: true }).click();
      const paste = (label, key) => page.getByRole('textbox', { name: label }).evaluate((input, key) => {
        if (input.type !== 'password') throw Error('A key needs a masked field');
        input.value = key;
        input.dispatchEvent(new Event('input', { bubbles: true }));
      }, key);
      const privatePage = async key => {
        const history = await cdp.send('Page.getNavigationHistory');
        assert.ok(!JSON.stringify(history).includes(key));
        assert.ok(await page.evaluate(key => !JSON.stringify([window.history.state, sessionStorage, localStorage]).includes(key), key));
      };
      await deploy('', 'setup', original, setupKey);
      await page.goto(site + '/login');
      await page.getByRole('link', { name: 'Set up moot' }).click();
      await press('Use a setup key');
      await paste('Setup key', setupKey);
      await press('Continue');
      await page.getByLabel('Workspace name').fill('First');
      await page.getByLabel('Your name').fill('Owner');
      await privatePage(setupKey);
      // goTo replaces history before reloading. The URL alone does not mean the new page has loaded.
      await Promise.all([page.waitForEvent('load'), press('Make a passkey')]);
      await page.waitForURL(site + '/first/c/general');
      await privatePage(setupKey);
      assert.equal((await server.access()).setup, 1);
      await deploy(owner(rescueKey), 'rescue', moved, '');
      await page.goto(site + '/link');
      await page.getByText('Running version. It changes after you deploy.', { exact: true }).waitFor();
      await page.locator('code').getByText('rescue', { exact: true }).waitFor();
      await paste('Rescue key', rescueKey);
      await press('Sign in on this device');
      await page.getByRole('heading', { name: 'You’re signed in, Owner' }).waitFor();
      await privatePage(rescueKey);
      const added = page.waitForResponse(r => r.url().endsWith('/passkey.finish'));
      await press('Make a passkey');
      assert.equal((await added).status(), 200);
      assert.equal((await server.access()).passkeys, 2);
      // Stop background account reads and drain handlers before replacing the local runtime.
      await page.goto('about:blank');
      await page.unrouteAll({ behavior: 'wait' });
      await page.route('**/*', transport);
    }
    console.log('PASS: desktop and phone React setup, deployment receipt, rescue and replacement passkey without keys in history or browser storage');
  } finally {
    await browser.close();
    await mf?.dispose();
  }
}
