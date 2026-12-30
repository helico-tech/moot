// Local subclasses only. Neither fixture accounts nor failure switches exist in worker.mjs.
import { Server, Workspace } from './worker.mjs';
import { TestProvider } from './check-provider.mjs';

const hash = text => crypto.subtle.digest('SHA-256', new TextEncoder().encode(text));
const day = 86_400_000;

export class CheckServer extends Server {
  constructor(ctx, env) {
    if (env.BEFORE_EXPIRY) {
      const { files, address, full } = JSON.parse(env.BEFORE_EXPIRY);
      const sql = ctx.storage.sql;
      for (const file of files) sql.exec(file + '\n; SELECT 1;');
      sql.exec('CREATE TABLE moot_schema(singleton INTEGER PRIMARY KEY, kind TEXT, version INTEGER)');
      sql.exec("INSERT INTO moot_schema VALUES (1, 'server', ?)", files.length);
      sql.exec('INSERT INTO link_limits VALUES (?, ?)', new Uint8Array(address).buffer, full);
    }
    const provider = env.TEST_PROVIDER ? new TestProvider(env.TEST_PROVIDER) : null;
    if (env.TEST_PROVIDER === 'throwing-getter') {
      env = Object.create(env, { MOOT_OIDC_CLIENT_SECRET: { get() { throw Error('not-a-real-secret'); } } });
    }
    super(ctx, env, provider?.fetch);
    this.provider = provider;
    const send = this.send;
    this.send = async (id, message) => {
      const [, command] = JSON.parse(message);
      const op = command.Create ? 'Create' + Object.keys(command.Create.creation)[0] :
        typeof command === 'string' ? command : Object.keys(command)[0];
      this.lookup = `${id}:${op}`;
      if (this.provider && ['MayJoin', 'Join'].includes(op) && /not-a-real-|id\.example|private-subject|__Host-/.test(message)) {
        throw Error('Private provider data in workspace RPC');
      }
      if (['PrepareApproval', 'CheckApproval', 'CreateInvite', 'CreateToken', 'CreateRole', 'CheckRoleLoss', 'ConfirmToken', 'UndoToken'].includes(op) &&
          (/not-a-real-|__Host-|"question":"|"credential"|"secret"|moot_[\w-]{43}/.test(message))) {
        throw Error('Private approval data in workspace RPC');
      }
      if (command.Create && this.fault === 'revoke at commit') {
        await this.env.WORKSPACES.getByName(id).changeGrant(command.Create.authority.grant.Token[0], 'revoke');
      }
      if (op === 'CreateToken' && this.fault === 'ordinary conflict') {
        return JSON.stringify({ Err: { code: 'conflict', message: 'This changed since you looked. Look again.' } });
      }
      if (op === 'CreateToken' && this.fault === 'full at commit') {
        await this.env.WORKSPACES.getByName(id).token('moot_not-a-real-final-slot', 'read');
      }
      if (op === 'CreateToken' && this.fault === 'rename at commit') {
        await this.env.WORKSPACES.getByName(id).renameBot(command.Create.creation.Token.input.user, 'replaced');
      }
      if (op === 'CreateRole') {
        const team = this.env.WORKSPACES.getByName(id);
        if (this.fault === 'expire at role commit') await team.changeGrant(command.Create.authority.grant.Token[0], 'expire');
        if (['rename role target', 'replace role target', 'already changed', 'only owner', 'demote actor'].includes(this.fault)) {
          await team.changeRoleFixture(this.fault);
        }
        if (['rollback role', 'lost role receipt'].includes(this.fault)) await team.loseWorkspaceReceipt(this.fault === 'rollback role');
      }
      if (this.fault === 'unknown role' && op === 'CheckRoleLoss') throw Error('Readback failed');
      if (this.fault === `before ${op}`) throw new Error('Interrupted');
      const reply = await send(id, message);
      // The first check in allow.answer is authority only. Lose the second, after proof and claim.
      if (this.fault === 'lost final preview' && command.CheckApproval?.input) {
        if (this.at) Date.now = () => this.at;
        throw Error('Lost preview');
      }
      if (this.fault === 'unknown role' && op === 'CreateRole') throw Error('Lost reply');
      if (this.fault === 'late role' && op === 'CheckApproval') Date.now = () => this.at;
      if (op === 'CheckApproval' && this.fault === 'expire approver') {
        this.ctx.storage.sql.exec('UPDATE sessions SET last_used_at = ? WHERE account_id = 1', Date.now() - 90 * day);
      }
      if (this.fault === 'expire server token' && op === 'Mine') this.ageUnusedToken(6);
      if (command.Create && this.fault === `malformed ${op}`) return JSON.stringify({ Ok: {} });
      if (op === 'CreateToken' && this.fault) {
        const team = this.env.WORKSPACES.getByName(id);
        if (this.fault === 'clock after create' || (this.fault === 'rename at commit' && this.at)) Date.now = () => this.at;
        if (['manage deadline', 'idle deadline', 'no deadline'].includes(this.fault)) {
          await team.grantDeadline(command.Create.authority.grant.Token[0], this.fault, this.at);
        }
        if (this.fault === 'end session after create') this.forget(1);
        if (this.fault === 'replace before undo') await team.changeGrant(JSON.parse(reply).Ok.id, 'replace');
        if (['before UndoToken', 'after UndoToken', 'expire after create'].includes(this.fault)) {
          await team.changeGrant(command.Create.authority.grant.Token[0], 'expire');
        }
      }
      if (op === 'ConfirmToken' && ['manage deadline', 'idle deadline'].includes(this.fault)) Date.now = () => this.at;
      if (this.fault === 'lost confirmation and undo' && ['ConfirmToken', 'UndoToken'].includes(op)) throw Error('Lost reply');
      if (this.fault === `after ${op}`) throw new Error('Lost reply');
      return reply;
    };
  }
  async request(message) {
    // Only the isolated clock scenarios advance time; restore it even if the request fails.
    const now = Date.now;
    let reply;
    try { reply = await super.request(message); }
    finally { if (Date.now !== now) Date.now = now; }
    if (this.fault === 'after role request' && JSON.parse(message).op === 'user.set_role') throw Error('Lost reply');
    if (this.fault === 'after token request' && JSON.parse(message).op === 'token.create') throw Error('Lost reply');
    if (this.fault === 'after invite request' && JSON.parse(message).op === 'invite.create') throw Error('Lost reply');
    if (this.fault !== 'previous server.info' || JSON.parse(message).op !== 'server.info') return reply;
    return JSON.stringify([...JSON.parse(reply).slice(0, 3), 'previous-deployment']);
  }
  async redirect(message) {
    if (this.fault === 'before redirect') throw Error('Interrupted');
    const reply = await super.redirect(message);
    if (this.fault === 'after redirect') throw Error('Lost reply');
    return reply;
  }
  memoryUntil() { return this.memory.until; }
  async seed() {
    const sql = this.ctx.storage.sql;
    const now = Date.now();
    for (const [id, name, admin] of [[11, 'ana', 1], [12, 'ben', 0], [13, 'cal', 1]]) {
      sql.exec('INSERT INTO accounts (id, uid, handle, name, server_admin, created_at) VALUES (?, ?, ?, ?, ?, ?)',
        id, new Uint8Array(16).fill(id).buffer, name, name, admin, now);
      sql.exec('INSERT INTO sessions (account_id, hash, created_at, verified_at, last_used_at) VALUES (?, ?, ?, ?, ?)',
        id, await hash(`not-a-real-session-${name}`), now, now, now);
    }
    for (const [id, suffix, may, until] of [[11, '', 'read'], [11, '-write', 'write'],
      [11, '-manage', 'manage', now + day], [11, '-expired', 'manage', now], [12, '-member', 'manage', now + day],
      [11, '-idle', 'read']]) {
      sql.exec(`INSERT INTO tokens (account_id, hash, name, may, manage_until, created_at) VALUES (?, ?, 'check', ?, ?, ?)`,
        id, await hash(`moot_server_not-a-real-token${suffix}`), may, until ?? null, now);
    }
  }
  connectProvider() {
    const sql = this.ctx.storage.sql;
    sql.exec("UPDATE accounts SET issuer = 'https://id.example', subject = '7' WHERE id = 11");
    sql.exec("UPDATE accounts SET issuer = 'https://id.example/', subject = '8' WHERE id = 12");
  }
  async providerSession(cookie, age = false) {
    const sql = this.ctx.storage.sql;
    const digest = await hash(cookie.split('=')[1]);
    if (age) sql.exec('UPDATE sessions SET last_used_at = ? WHERE hash = ?', Date.now() - day, digest);
    return JSON.stringify(sql.exec('SELECT id, account_id, verified_at FROM sessions WHERE hash = ?', digest).one());
  }
  providerPasskey(host = 'moot.example', account = 11) {
    this.ctx.storage.sql.exec(`INSERT INTO passkeys (account_id, credential_id, data, host, name, created_at, last_used_at)
      VALUES (?, ?, '{}', ?, 'Test', 1, 1)`, account, new TextEncoder().encode(host).buffer, host);
  }
  async staleProviderSession(cookie) {
    this.ctx.storage.sql.exec('UPDATE sessions SET verified_at = ? WHERE hash = ?', Date.now() - day, await hash(cookie.split('=')[1]));
  }
  authorize(url, test, subject, op) { return this.provider.authorize(url, test, subject, op); }
  providerState() {
    return JSON.stringify({ calls: this.provider.calls, paused: !!this.provider.resume, aborted: this.provider.aborted });
  }
  async expiredProvider(path, cookie) {
    const url = new URL(path, this.env.MOOT_URL);
    const message = { site: this.env.MOOT_URL, op: url.pathname, cookie, body: JSON.stringify(Object.fromEntries(url.searchParams)) };
    const now = Date.now;
    try {
      Date.now = () => now() + 300_000;
      return JSON.parse(await this.redirect(JSON.stringify(message)))[0];
    } finally { Date.now = now; }
  }
  resumeProvider() { this.provider.resume(); }
  access() {
    const sql = this.ctx.storage.sql;
    return sql.exec(`SELECT (SELECT count(*) FROM accounts) AS accounts,
      (SELECT count(*) FROM sessions) AS sessions, (SELECT count(*) FROM passkeys) AS passkeys,
      (SELECT count(*) FROM actions WHERE op = 'setup.finish') AS setup,
      (SELECT count(*) FROM actions WHERE op = 'rescue' AND target_id = 1 AND by_id IS NULL) AS rescued,
      (SELECT count(*) FROM access_keys WHERE used_at IS NOT NULL) AS used`).one();
  }
  // Only for the single, isolated expiry scenario. No other request runs in this isolate.
  async expired(token, when) {
    const site = this.env.MOOT_URL;
    const message = { site, origin: site, op: 'auth.use_link', address: '192.0.2.9',
      content_type: 'application/json', body: JSON.stringify({ token }) };
    const now = Date.now;
    try {
      Date.now = () => when;
      return JSON.parse(await this.request(JSON.stringify(message)))[0];
    } finally { Date.now = now; }
  }
  earlier() { this.ctx.storage.sql.exec('UPDATE accounts SET created_at = created_at - ? WHERE id = 1', day); }
  operatorKeyCounts() {
    return this.ctx.storage.sql.exec('SELECT count(*) AS total, sum(active) AS active FROM access_keys').one();
  }
  rescueActive() {
    return this.ctx.storage.sql.exec("SELECT count(*) AS n FROM access_keys WHERE purpose = 'rescue' AND active").one().n;
  }
  staleOwner() { this.ctx.storage.sql.exec('UPDATE sessions SET verified_at = ? WHERE account_id = 1', Date.now() - day); }
  ageUnusedToken(id) { this.ctx.storage.sql.exec('UPDATE tokens SET created_at = ? WHERE id = ?', Date.now() - 90 * day, id); }
  async matchesToken(id, secret) {
    return this.ctx.storage.sql.exec('SELECT hash = ? AS matches FROM tokens WHERE id = ?', await hash(secret), id).one().matches;
  }
  approvalActions() {
    return JSON.stringify(this.ctx.storage.sql.exec(`SELECT op, by_id, key, token_id, asked_by, target_id
      FROM actions WHERE asked_by IS NOT NULL ORDER BY seq`).raw().toArray());
  }
  accountActions() {
    return JSON.stringify(this.ctx.storage.sql.exec(`SELECT op, by_id, key, token_id, asked_by, "on", target_id, owner_id, role
      FROM actions WHERE op IN ('account.set_admin', 'account.create_token', 'account.revoke_token') ORDER BY seq`).raw().toArray());
  }
  async link(token, expires) {
    this.ctx.storage.sql.exec(`INSERT INTO links (kind, hash, account_id, created_at, expires_at) VALUES ('sign_in', ?, 1, ?, ?)`,
      await hash(token), Date.now(), expires);
  }
  // Reads throw to roll back. Interrupt the first matching write, on either side of commit.
  failCommit(when, deleting = null) {
    const storage = this.ctx.storage;
    const transact = storage.transactionSync.bind(storage);
    storage.transactionSync = work => {
      const skipped = transact(() => {
        work();
        // Skip the heartbeat before workspace.delete, not the deletion itself.
        if (deleting && !storage.sql.exec('SELECT deleted_at FROM workspaces WHERE address = ?', deleting).one().deleted_at) return true;
        delete storage.transactionSync;
        if (when === 'unknown') {
          storage.transactionSync = () => { delete storage.transactionSync; throw Error('Readback failed'); };
        }
        if (when !== 'after') throw Error('Rollback');
      });
      if (skipped) return true;
      throw Error('Lost reply');
    };
  }
  faultAt(fault, at) { this.fault = fault; this.at = at; }
  lastLookup() { return this.lookup; }
  swapApprovalTargets() {
    const sql = this.ctx.storage.sql;
    // Swap only the public names; keep both original identities intact.
    for (const [table, column, a, b] of [['accounts', 'handle', 'ana', 'cal'], ['workspaces', 'address', 'first', 'spare']]) {
      for (const [from, to] of [[a, 'temporary'], [b, a], ['temporary', b]]) {
        sql.exec(`UPDATE ${table} SET ${column} = ? WHERE ${column} = ?`, to, from);
      }
    }
  }
  info(address) {
    const sql = this.ctx.storage.sql;
    const [row] = sql.exec(`SELECT id, ready, dirty, purging, incarnation, generation,
      (SELECT count(*) FROM actions WHERE op = 'workspace.create' AND target_id = w.id) AS actions,
      (SELECT count(*) FROM actions WHERE op = 'workspace.delete' AND target_id = w.id) AS deletions,
      (SELECT count(*) FROM memberships WHERE workspace_id = w.id) AS memberships
      FROM workspaces w WHERE address = ?`, address).toArray();
    return row;
  }
  age(address, days, jumped) {
    const sql = this.ctx.storage.sql, now = Date.now();
    sql.exec('UPDATE workspaces SET deleted_at = ? WHERE address = ?', now - days * day, address);
    sql.exec('UPDATE cleanup_clock SET soonest = ?, seen = ?', now - day, jumped ? now - 2 * day : now);
  }
  async runRepair() {
    return this.ctx.blockConcurrencyWhile(async () => {
      try { await this.db.repair(this.send); return true; } catch { return false; }
    });
  }
  async arm() {
    if (this.fault === 'before arm') throw Error('Interrupted');
    return super.arm();
  }
  async wakeAt() { return this.ctx.storage.getAlarm(); }
  async accessTurn(at, action, fault) {
    const storage = this.ctx.storage;
    const now = Date.now;
    try {
      Date.now = () => at;
      if (action === 'alarm') {
        // Delivery consumes the old wake before the handler runs.
        await storage.deleteAlarm();
        if (fault) this.failCommit(fault);
        try { await this.alarm(); return true; } catch { return false; }
      }
      const site = this.env.MOOT_URL;
      const message = { site, origin: site, op: action, address: '192.0.2.9',
        content_type: 'application/json', body: action === 'auth.use_link' ? '{"token":"wrong"}' : '{}' };
      if (action === 'account.list_tokens') message.authorization = 'Bearer moot_server_not-a-real-token';
      const [status, reply] = JSON.parse(await this.request(JSON.stringify(message)));
      return [status, reply.error?.retry_after ?? null];
    } finally { Date.now = now; }
  }
  tokenTimes() {
    return this.ctx.storage.sql.exec('SELECT created_at, last_used_at FROM tokens WHERE id = 1').raw().toArray();
  }
  fillExpiryBatch(at) {
    const sql = this.ctx.storage.sql;
    const old = at - 90 * day;
    for (let id = 1; id <= 63; id++) {
      const key = new Uint8Array(32).fill(id).buffer;
      sql.exec('INSERT INTO sessions (account_id, hash, created_at, verified_at, last_used_at) VALUES (13, ?, 0, 0, ?)', key, old);
      sql.exec("INSERT INTO tokens (account_id, hash, name, may, created_at) VALUES (13, ?, 'Test', 'read', ?)", key, old);
    }
  }
  expiryRows(at) {
    const sql = this.ctx.storage.sql;
    sql.exec(`INSERT INTO access_keys VALUES (zeroblob(32), 'rescue', zeroblob(32), NULL, 0, 1);
      INSERT INTO links (kind, hash, created_at) VALUES ('setup', zeroblob(32), 0)`);
    for (let id = 1; id <= 68; id++) {
      const due = at + (id === 67 ? 1 : id === 68 ? 2000 : 0);
      const last = due - 90 * day;
      const key = new Uint8Array(32).fill(id).buffer;
      sql.exec('INSERT INTO accounts (id, uid, handle, name, created_at) VALUES (?, ?, ?, ?, 0)',
        id, key.slice(0, 16), `user${id}`, 'Test');
      sql.exec('INSERT INTO old_handles VALUES (?, ?, ?)', `old${id}`, id, due);
      sql.exec('INSERT INTO sessions (account_id, hash, verified_at, created_at, last_used_at) VALUES (?, ?, 0, 0, ?)', id, key, last);
      sql.exec(`INSERT INTO tokens (account_id, hash, name, may, created_at, last_used_at) VALUES (?, ?, 'Test', 'read', ?, ?)`,
        id, key, id % 2 ? last : 0, id % 2 ? null : last);
      sql.exec(`INSERT INTO links (kind, hash, account_id, created_at, expires_at) VALUES ('sign_in', ?, ?, 0, ?)`, key, id, due);
      sql.exec('INSERT INTO link_limits VALUES (?, ?, ?)', key, due, at - 1000);
    }
  }
  expiryReads() {
    const sql = this.ctx.storage.sql, exec = sql.exec.bind(sql), reads = [];
    sql.exec = (...args) => {
      const cursor = exec(...args);
      reads.push(cursor);
      return cursor;
    };
    try {
      this.db.next_wake(false);
      return reads.reduce((n, cursor) => n + cursor.rowsRead, 0);
    } finally { delete sql.exec; }
  }
  extendAccess(at) {
    const sql = this.ctx.storage.sql;
    sql.exec('UPDATE old_handles SET until = ? WHERE account_id = 66', at);
    sql.exec('UPDATE sessions SET last_used_at = ? WHERE account_id = 66', at - 90 * day);
    sql.exec('UPDATE tokens SET last_used_at = ? WHERE account_id = 66', at - 90 * day);
    sql.exec('UPDATE links SET expires_at = ? WHERE account_id = 66', at);
    sql.exec('UPDATE link_limits SET full_at = ? WHERE rowid = 66', at);
  }
  accessCounts() {
    const sql = this.ctx.storage.sql;
    return sql.exec(`SELECT (SELECT count(*) FROM old_handles), (SELECT count(*) FROM sessions),
      (SELECT count(*) FROM tokens), (SELECT count(*) FROM links WHERE kind = 'sign_in'),
      (SELECT count(*) FROM link_limits), (SELECT count(*) FROM links WHERE kind = 'setup'),
      (SELECT count(*) FROM access_keys WHERE purpose = 'rescue' AND NOT active AND used_at = 1)`)
      .raw().toArray()[0];
  }
  debt() { return this.ctx.storage.sql.exec('SELECT full_at, charged_at FROM link_limits').raw().toArray(); }
  reverseBuckets(at) {
    const sql = this.ctx.storage.sql;
    for (let id = 1; id <= 66; id++) {
      sql.exec('INSERT INTO link_limits VALUES (?, ?, ?)', new Uint8Array(32).fill(id).buffer,
        id === 1 ? at : at + 95_000, id === 1 ? at - 1000 : at + 90_000);
    }
  }
  ageAccess(at, token) {
    const sql = this.ctx.storage.sql;
    if (token) sql.exec('UPDATE tokens SET last_used_at = ? WHERE id = 3', at - 90 * day);
    else sql.exec('UPDATE sessions SET last_used_at = ? WHERE account_id = 11', at - 90 * day);
  }
  retainWorkspace(at) {
    const sql = this.ctx.storage.sql;
    sql.exec(`INSERT INTO workspaces (address, name, ready, created_at, deleted_at) VALUES ('gone','Gone',1,0,?)`, at);
  }
  async armNow() { await this.ctx.storage.setAlarm(Date.now()); }
  async armed() { return await this.ctx.storage.getAlarm() !== null; }
  async disarm() { await this.ctx.storage.deleteAlarm(); }
  forget(id) { this.ctx.storage.sql.exec('DELETE FROM sessions WHERE account_id = ?', id); }
}

export class CheckWorkspace extends Workspace {
  async seed() {
    const sql = this.ctx.storage.sql;
    const now = Date.now();
    sql.exec(`INSERT INTO channels (kind, name, created_by, created_at) VALUES ('private', 'plans', 1, ?)`, now);
    sql.exec('INSERT INTO members (user_id, channel_id, joined_at) VALUES (1, 2, ?)', now);
    sql.exec(`INSERT INTO tokens (user_id, hash, name, may, created_by, created_at) VALUES (1, ?, 'check', 'read', 1, ?)`,
      await hash('moot_not-a-real-token'), now);
    sql.exec('INSERT INTO invites (hash, created_by, created_at, expires_at) VALUES (?, 1, ?, ?)',
      await hash('not-a-real-invite'), now, now + day);
  }
  async token(token, may) {
    const now = Date.now();
    return this.ctx.storage.sql.exec(`INSERT INTO tokens (user_id, hash, name, may, manage_until, created_by, created_at)
      VALUES (1, ?, 'check', ?, ?, 1, ?) RETURNING id`, await hash(token), may, may === 'manage' ? now + day : null, now).one().id;
  }
  async changeGrant(id, change) {
    const sql = this.ctx.storage.sql;
    switch (change) {
      case 'revoke': return void sql.exec('DELETE FROM tokens WHERE id = ?', id);
      case 'expire': return void sql.exec('UPDATE tokens SET manage_until = ? WHERE id = ?', Date.now(), id);
      case 'replace': return void sql.exec('UPDATE tokens SET hash = ? WHERE id = ?', await hash('moot_not-a-real-replacement'), id);
      case 'demote': return void sql.exec("UPDATE users SET role = 'member' WHERE id = 1");
      case 'reassign': return void sql.exec('UPDATE users SET account = ? WHERE id = 1', new Uint8Array(16).fill(12).buffer);
      default: throw Error('Unknown fixture');
    }
  }
  grantDeadline(id, which, at) {
    const sql = this.ctx.storage.sql;
    if (which === 'idle deadline') sql.exec('UPDATE tokens SET last_used_at = ? WHERE id = ?', at - 90 * day, id);
    else sql.exec('UPDATE tokens SET manage_until = ? WHERE id = ?', which === 'no deadline' ? null : at, id);
  }
  loseWorkspaceReceipt(rollback = false) {
    const storage = this.ctx.storage;
    const transact = storage.transactionSync.bind(storage);
    storage.transactionSync = work => {
      transact(() => {
        work(); // Reads always throw. Interrupt only a successful write.
        delete storage.transactionSync;
        if (rollback) throw Error('Rollback');
      });
      throw Error('Lost receipt');
    };
  }
  tokenState() {
    const sql = this.ctx.storage.sql;
    // Never return a digest or a credential. Count audit rows independently to detect orphaned actions.
    return JSON.stringify({
      tokens: sql.exec('SELECT id, user_id, created_by, length(hash) FROM tokens ORDER BY id').raw().toArray(),
      actions: sql.exec(`SELECT target_id, owner_id, by_id, key, token_id, asked_by FROM actions
        WHERE op = 'token.create' ORDER BY seq`).raw().toArray(),
    });
  }
  tokenTargets() {
    const sql = this.ctx.storage.sql;
    sql.exec(`INSERT INTO users (kind, name, handle, account, created_at) VALUES ('human', 'Ana', 'ana', ?, ?)`,
      new Uint8Array(16).fill(11).buffer, Date.now());
    for (const handle of ['stock', 'incoming', 'inactive']) this.bot(handle);
    sql.exec(`INSERT INTO webhooks (kind, name, channel_id, user_id, hash, created_by, created_at)
      VALUES ('incoming', 'Incoming', 1, 4, ?, 1, ?)`, new ArrayBuffer(32), Date.now());
    this.deactivate(5);
  }
  roleTargets() {
    this.tokenTargets();
    const sql = this.ctx.storage.sql;
    sql.exec(`INSERT INTO users (kind, name, handle, account, role, created_at, deactivated_at)
      VALUES ('human', 'Cal', 'cal', ?, 'owner', ?, ?)`, new Uint8Array(16).fill(13).buffer, Date.now(), Date.now());
  }
  changeRoleFixture(change) {
    const sql = this.ctx.storage.sql;
    switch (change) {
      case 'rename role target': return void sql.exec("UPDATE users SET handle = 'another' WHERE id = 2");
      case 'already changed': return void sql.exec("UPDATE users SET role = 'admin' WHERE id = 2");
      case 'only owner': return void sql.exec("UPDATE users SET role = 'member' WHERE id = 2");
      case 'demote actor': return void sql.exec("UPDATE users SET role = 'admin' WHERE id = 1");
      case 'restore owner': return void sql.exec("UPDATE users SET role = 'owner' WHERE id = 1");
      case 'replace role target': case 'restore role target':
        return void sql.exec('UPDATE users SET account = ? WHERE id = 2',
          new Uint8Array(16).fill(change === 'replace role target' ? 12 : 11).buffer);
      default: throw Error('Unknown fixture');
    }
  }
  roleState() {
    const sql = this.ctx.storage.sql;
    return JSON.stringify({
      roles: sql.exec('SELECT role FROM users WHERE id IN (1, 2) ORDER BY id').toArray().map(row => row.role),
      grants: sql.exec('SELECT id, may, manage_until IS NOT NULL FROM tokens ORDER BY id').raw().toArray(),
      actions: sql.exec(`SELECT target_id, owner_id, by_id, key, token_id, asked_by, role FROM actions
        WHERE op = 'user.set_role' ORDER BY seq`).raw().toArray(),
      events: sql.exec(`SELECT payload FROM events WHERE type = 'user.updated' AND channel_id IS NULL AND user_id IS NULL
        ORDER BY seq`).toArray().map(row => JSON.parse(row.payload).user),
    });
  }
  renameBot(id, handle) {
    this.ctx.storage.sql.exec("UPDATE users SET handle = ? WHERE id = ? AND kind = 'bot'", handle, id);
  }
  invites() {
    return JSON.stringify(this.ctx.storage.sql.exec(`SELECT i.id, length(i.hash), a.by_id, a.key, a.token_id, a.asked_by
      FROM invites i LEFT JOIN actions a ON a.op = 'invite.create' AND a.target_id = i.id ORDER BY i.id`).raw().toArray());
  }
  async invitation(token) {
    this.ctx.storage.sql.exec('INSERT INTO invites (hash, created_by, created_at, expires_at) VALUES (?, 1, ?, ?)',
      await hash(token), Date.now(), Date.now() + day);
  }
  async expireInvitation(token) {
    this.ctx.storage.sql.exec('UPDATE invites SET expires_at = ? WHERE hash = ?', Date.now(), await hash(token));
  }
  bot(handle) {
    this.ctx.storage.sql.exec(`INSERT INTO users (kind, name, handle, created_at) VALUES ('bot', 'Robot', ?, ?)`, handle, Date.now());
  }
  state() {
    const sql = this.ctx.storage.sql;
    if (!sql.exec("SELECT name FROM sqlite_schema WHERE name = 'workspace'").toArray().length) return null;
    return JSON.stringify(sql.exec(`SELECT length(push_key) AS bytes, (SELECT count(*) FROM users) AS users,
      (SELECT count(*) FROM members WHERE channel_id = 1) AS members, (SELECT count(*) FROM events) AS events,
      (SELECT sum(uses) FROM invites) AS used FROM workspace`).one());
  }
  async erase() {
    await this.ctx.storage.deleteAll();
    this.db?.free();
    this.db = undefined;
  }
  deactivate(id = 2) { this.ctx.storage.sql.exec('UPDATE users SET deactivated_at = ? WHERE id = ?', Date.now(), id); }
  handles(id) {
    const sql = this.ctx.storage.sql;
    const current = sql.exec('SELECT handle FROM users WHERE id = ?', id).one().handle;
    const updates = sql.exec("SELECT payload FROM events WHERE type = 'user.updated' ORDER BY seq").toArray()
      .map(row => JSON.parse(row.payload).user).filter(user => user.id === id).map(user => user.handle);
    return JSON.stringify([current, updates]);
  }
  replaceStamp(stamp) { this.ctx.storage.sql.exec('UPDATE workspace SET incarnation = ?', stamp); }
}
