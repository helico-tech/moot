// Local subclasses only. Neither fixture accounts nor failure switches exist in worker.mjs.
import { Server, Workspace, serverAlarm } from './worker.mjs';
import { open } from './storage.mjs';
import { uploadSizes, checkReads } from './r2.mjs';

const hash = text => crypto.subtle.digest('SHA-256', new TextEncoder().encode(text));
const day = 86_400_000;

// A bucket charged before a backwards clock jump, or one that is full again.
function bucket(sql, kind, owner, debt) {
  const charged = Date.now() + (debt ? 120_000 : 0);
  sql.exec('UPDATE rate_buckets SET charged_at = ?, full_at = ? WHERE kind = ? AND owner = ?',
    charged, charged + debt, kind, owner);
  return sql.exec('SELECT full_at FROM rate_buckets WHERE kind = ? AND owner = ?', kind, owner).toArray()[0]?.full_at;
}

export class CheckServer extends Server {
  constructor(ctx, env) {
    super(ctx, env);
    const send = this.send;
    const observe = field => async (id, message) => {
      const [, command] = JSON.parse(message);
      const op = typeof command === 'string' ? command : Object.keys(command)[0];
      this[field] = `${id}:${op}`;
      if (this.fault === `before ${op}`) throw new Error('Interrupted');
      if (op === 'Probe' && this.fault === 'after Probe') this.probeWake = await this.ctx.storage.getAlarm();
      const reply = await send(id, message);
      if (op === 'Call') {
        this.calls++;
        if (this.clock) Date.now = () => this.clock[2];
        if (this.fault === 'stale timing') this.ctx.storage.sql.exec('UPDATE temporary_log SET generation = generation + 1');
      }
      if (op === 'Call' && this.hopClock != null) {
        this.completed = true;
        const finish = Date.now() + this.hopClock;
        Date.now = () => finish;
      }
      if (this.fault === `after ${op}`) throw new Error('Lost reply');
      return reply;
    };
    this.send = observe('lookup');
    this.repairSend = observe('repairLookup');
  }
  // Only a private check can enable the report sink. A normal call uses the unmodified Server.
  reports = [];
  counts = [];
  deliveries = 0;
  async alarm() {
    const db = { repair: (send, prearm) => this.withActions(view => view.repair(send, prearm)) };
    const repair = { ctx: this.ctx, db, arm: () => this.arm(), send: this.repairSend };
    await serverAlarm(repair, () => this.db.check_due(this.logEnv(), line => {
      if (this.fault === 'count sink') throw Error('not-a-real-secret');
      this.counts.push(JSON.parse(line));
    }));
    this.deliveries++;
  }
  async reportState() {
    const sql = this.ctx.storage.sql;
    const state = sql.exec(`SELECT
      (SELECT count(*) FROM diagnostic_problems) AS problems,
      (SELECT count(*) FROM diagnostic_repeats WHERE digest != x'') AS keys,
      (SELECT repeats FROM diagnostic_repeats WHERE digest = x'') AS others,
      (SELECT sum(repeats) FROM diagnostic_repeats WHERE digest != x'') AS repeats,
      (SELECT min(due) FROM diagnostic_repeats INDEXED BY diagnostic_due) AS due,
      (SELECT min(ends) FROM diagnostic_budgets INDEXED BY diagnostic_ends) AS ends,
      (SELECT lines FROM diagnostic_budgets) AS lines,
      (SELECT elapsed FROM diagnostic_clock) AS elapsed,
      (SELECT seen FROM diagnostic_clock) AS seen,
      (SELECT sum(json_array_length(ends)) FROM report_windows) AS charged`).one();
    return JSON.stringify({ ...state, wake: await this.ctx.storage.getAlarm(), deliveries: this.deliveries });
  }
  reportFields() {
    return JSON.stringify(this.ctx.storage.sql.exec(`SELECT fields FROM diagnostic_problems
      UNION ALL SELECT fields FROM diagnostic_repeats WHERE fields IS NOT NULL`).toArray());
  }
  corruptHttp() {
    this.ctx.storage.sql.exec(`UPDATE diagnostic_repeats SET fields = json_set(fields, '$.op', 'not-a-real-secret')
      WHERE event = 'http.unavailable' AND fields IS NOT NULL`);
  }
  corruptHttpProblem() {
    this.ctx.storage.sql.exec(`UPDATE diagnostic_problems SET event = 'http.slow' WHERE event = 'http.unavailable'`);
  }
  advanceCounts(ms) { this.ctx.storage.sql.exec('UPDATE diagnostic_clock SET seen = seen - ?', ms); }
  // Only test-local time jumps and synthetic state. Never change the actual request clock.
  fillKeys() {
    this.ctx.storage.sql.exec(`WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i < 999)
      INSERT INTO diagnostic_repeats SELECT 'app.failed', CAST(printf('%032d', i) AS BLOB), seen,
      60000, elapsed + 60000, 0, NULL FROM n, diagnostic_clock`);
  }
  replaceAsset() {
    this.ctx.storage.sql.exec(`UPDATE diagnostic_repeats SET fields = json_set(fields, '$.position[0]', json(?))
      WHERE fields IS NOT NULL`, JSON.stringify(Array(32).fill(0)));
  }
  busyMinute() {
    this.ctx.storage.sql.exec(`UPDATE diagnostic_budgets SET lines = 60,
      ends = (SELECT elapsed + 60000 FROM diagnostic_clock)`);
    this.ctx.storage.sql.exec('UPDATE diagnostic_repeats SET due = (SELECT elapsed FROM diagnostic_clock)');
  }
  corruptRepeats() {
    const sql = this.ctx.storage.sql;
    // Put a full batch of bad rows between two real, due repeats.
    sql.exec(`UPDATE diagnostic_repeats SET due = CASE json_extract(fields, '$.kind') WHEN 'crash' THEN 0 ELSE 33 END`);
    sql.exec(`WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i < 32)
      INSERT INTO diagnostic_repeats
      SELECT CASE i WHEN 3 THEN 'not-a-real-event' ELSE 'app.failed' END,
        CASE i WHEN 4 THEN x'' ELSE CAST(printf('%032d', i) AS BLOB) END, since, 60000, i, 1,
        CASE i WHEN 1 THEN '{not-a-real-secret' WHEN 2 THEN NULL WHEN 3 THEN fields
          ELSE json_set(fields, '$.page', 'not-a-real-secret') END
      FROM n, diagnostic_repeats WHERE due = 0`);
  }
  corruptProblem() {
    this.ctx.storage.sql.exec(`UPDATE diagnostic_problems SET fields = json_set(fields, '$.page', 'not-a-real-secret')
      WHERE seq = (SELECT min(seq) FROM diagnostic_problems)`);
  }
  diagnosticBoundary(which) {
    const sql = this.ctx.storage.sql, max = Number.MAX_SAFE_INTEGER;
    if (which === 'counts') {
      sql.exec('UPDATE diagnostic_problems SET occurrences = ?', max);
      sql.exec('UPDATE diagnostic_repeats SET repeats = ?', max);
    } else if (which === 'elapsed') {
      sql.exec('UPDATE diagnostic_clock SET elapsed = ?, seen = ?', max - 3_600_000, Date.now() - 60_000);
    } else if (which === 'sequence') {
      sql.exec('UPDATE diagnostic_clock SET elapsed = 0, seen = ?', Date.now());
      sql.exec('UPDATE diagnostic_problems SET seq = ?', max);
    }
  }
  diagnosticFault(fault) {
    const storage = this.ctx.storage;
    const server = this;
    let changed;
    const db = open({
      transactionSync: work => storage.transactionSync(() => {
        changed = false;
        const result = work();
        if (changed && fault === 'commit') throw Error('not-a-real-secret');
        return result;
      }),
      sql: { exec(statement, ...values) {
        if ((fault === 'touch' && /UPDATE (sessions|tokens) SET last_used_at/.test(statement)) ||
            (fault === 'log completion' && server.completed && statement.includes('UPDATE temporary_log')) ||
            (fault === 'change full' && statement.includes('UPDATE temporary_log SET by_id')) ||
            (fault === 'action' && statement.includes('INSERT INTO actions')) ||
            (fault === 'restart' && statement.includes('INSERT OR REPLACE INTO temporary_log')) ||
            (fault === 'log read' && statement.includes('SELECT version, generation, started_at FROM temporary_log'))) {
          throw Error('not-a-real-secret');
        }
        if (statement.includes('INSERT OR REPLACE INTO workspace_timings')) {
          server.timingWrites++;
          changed = true;
          if (fault === 'timing write') throw Error('not-a-real-secret');
        }
        if (fault === 'timing read' && statement.includes('FROM workspace_timings')) throw Error('not-a-real-secret');
        if (statement.includes('INSERT INTO actions')) changed = true;
        if (statement.includes('diagnostic_')) {
          changed = true;
          if (fault === 'unavailable' || (fault === 'full' && statement.includes('UPDATE diagnostic_repeats')) ||
            (fault === 'discard' && statement.includes('DELETE FROM diagnostic_repeats'))) {
            throw Error('not-a-real-secret');
          }
        }
        return storage.sql.exec(statement, ...values);
      } },
    }, 'server');
    this.db.free();
    this.db = db;
  }
  takeCounts() { return JSON.stringify(this.counts.splice(0)); }
  version = '00000000-0000-4000-8000-000000000001';
  serverVersion(id) { this.version = id; }
  producerMode(level) { this.producers = true; this.reportMode(level, 'off'); }
  inspect = record => {
    if (this.fault === 'individual sink') throw Error('not-a-real-secret');
    const line = JSON.parse(record);
    if (this.fault === 'reenter' && line.event === 'action.done') {
      this.rejected = false;
      try { this.db.check_due(this.logEnv(), () => {}); } catch { this.rejected = true; }
    }
    this.reports.push(line);
  };
  reentryRejected() { return this.rejected; }
  async withActions(work) {
    if (!this.producers) return work(this.db);
    const view = this.db.check_actions(this.logEnv(), this.inspect);
    try { return await work(view); } finally { view.free(); }
  }
  reportMode(level, slow, http = false) { this.reportLevel = level; this.slow = slow; this.http = http; }
  httpProblem(observation, at) {
    return this.ctx.blockConcurrencyWhile(async () => {
      if (!this.http) return true;
      try { await this.arm(); } catch { return true; }
      const original = Date.now;
      try {
        if (at != null) Date.now = () => at;
        return this.db.check_http(observation, this.logEnv()) ?? true;
      } finally { Date.now = original; }
    });
  }
  almostExpired() {
    this.expiresAt = Date.now() + 60_000;
    const used = this.expiresAt - 90 * day, sql = this.ctx.storage.sql;
    sql.exec('UPDATE sessions SET last_used_at = ? WHERE account_id = 11', used);
    sql.exec("UPDATE tokens SET created_at = ?, last_used_at = NULL WHERE may = 'manage'", used);
    return used;
  }
  credentialsUsed() {
    const sql = this.ctx.storage.sql;
    return [sql.exec('SELECT last_used_at FROM sessions WHERE account_id = 11').one().last_used_at,
      sql.exec("SELECT last_used_at FROM tokens WHERE may = 'manage'").one().last_used_at];
  }
  calls = 0;
  timingWrites = 0;
  timingClock(received, admitted, finished) { this.clock = [received, admitted, finished]; }
  timingState() {
    const slots = this.ctx.storage.sql.exec('SELECT * FROM workspace_timings ORDER BY workspace_id, slot').toArray();
    return JSON.stringify({ slots, calls: this.calls, writes: this.timingWrites });
  }
  corruptTiming(op) { this.ctx.storage.sql.exec('UPDATE workspace_timings SET op = ?', op); }
  healthMode(upload) { this.health = { upload }; }
  exhaustSession() {
    // The full bucket can have been collected while the other sessions were admitted.
    const sql = this.ctx.storage.sql;
    sql.exec("INSERT OR IGNORE INTO rate_buckets (kind, owner, full_at) VALUES ('session', 1, 0)");
    bucket(sql, 'session', 1, 15_000);
  }
  healthState() { return JSON.stringify(this.health); }
  databaseSize() { return this.ctx.storage.sql.databaseSize; }
  releaseFiles() {
    this.resumeList();
    this.resumeList = null;
  }
  expireManager() {
    this.ctx.storage.sql.exec("UPDATE tokens SET manage_until = ? WHERE may = 'manage'", Date.now() - 1);
  }
  rotate() { this.ctx.storage.sql.exec('UPDATE sessions SET hash = zeroblob(32) WHERE account_id = 11'); }
  async checkList(health, options) {
    const { prefix } = options;
    const page = ++health.pages;
    const object = { key: prefix + 'not-a-real-name', size: 5 };
    const more = { objects: [object], truncated: true, cursor: 'not-a-real-cursor' };
    switch (this.fault) {
      case 'pause list':
        if (page === 1) await new Promise(resolve => { this.resumeList = resolve; });
        break;
      case 'late list':
        await new Promise(resolve => setTimeout(resolve, 200));
        return more;
      case 'list failure': throw Error('not-a-real-secret');
      case 'second page':
        if (page === 1) return more;
        throw Error('not-a-real-secret');
      case 'page budget': return { objects: [{ ...object, key: prefix + String(page).padStart(2, '0') }],
        truncated: page !== 40, cursor: String(page) };
      case 'missing cursor': return { ...more, cursor: undefined };
      case 'same cursor': return { ...more, objects: [{ ...object, key: prefix + String(page) }] };
      case 'empty page': return { ...more, objects: [] };
      case 'oversized page': return { ...more, objects: Array(501).fill(object) };
      case 'invalid page': return { ...more, truncated: null };
      case 'duplicate key': return { ...more, truncated: page === 1 };
      case 'wrong prefix': return { truncated: false, objects: [{ ...object, key: 'not-a-real-secret' }] };
      case 'unsafe bytes': return { truncated: false, objects: [{ ...object, size: Number.MAX_SAFE_INTEGER + 1 }] };
      case 'fractional bytes': return { truncated: false, objects: [{ ...object, size: 0.5 }] };
      case 'negative bytes': return { truncated: false, objects: [{ ...object, size: -1 }] };
      case 'sum overflow': return { truncated: false, objects: [object,
        { key: object.key + '2', size: Number.MAX_SAFE_INTEGER }] };
    }
    return this.env.FILES.list(options);
  }
  async checkDatabase(health, id, message) {
    health.visited.push(Number(id));
    if (this.fault === 'stall' || (this.fault === 'stall recheck' && health.pages)) return new Promise(() => {});
    const reply = await this.send(id, message);
    const sql = this.ctx.storage.sql;
    if (this.fault === 'unused') {
      this.completed = true;
      Date.now = () => this.expiresAt;
    }
    if (this.fault === 'demote') sql.exec('UPDATE accounts SET server_admin = 0 WHERE id = 11');
    if (this.fault === 'expire') this.expireManager();
    if (this.fault === 'revoke') this.forget(11);
    if (this.fault === 'pending closure') sql.exec('UPDATE workspaces SET dirty = 1 WHERE id = ?', Number(id));
    if (this.fault === 'transition') sql.exec('UPDATE workspaces SET generation = generation + 1 WHERE id = ?', Number(id));
    if (this.fault === 'invalid reply') return '{"Ok":9007199254740993}';
    return reply;
  }
  checkDirectory(opening, purging, ready = 1) {
    this.ctx.storage.sql.exec('UPDATE workspaces SET opening = ?, purging = ?, ready = ? WHERE id = 1', opening, purging, ready);
  }
  logEnv() {
    return { MOOT_URL: this.env.MOOT_URL, MOOT_LOG: this.reportLevel, MOOT_LOG_SLOW: this.slow,
      MOOT_MAX_UPLOAD: this.health?.upload, MOOT_DATA: 'not-a-real-secret', MOOT_RESCUE_KEY: 'not-a-real-secret',
      VERSION: this.version == null ? undefined : { id: this.version } };
  }
  logRun() {
    return JSON.stringify(this.ctx.storage.sql.exec('SELECT generation, started_at FROM temporary_log').one());
  }
  lastRun() { this.ctx.storage.sql.exec('UPDATE temporary_log SET generation = ?', Number.MAX_SAFE_INTEGER); }
  logState() {
    return JSON.stringify(this.ctx.storage.sql.exec(`SELECT levels, slow, by_id, expires, length(version) AS bytes,
      (SELECT count(*) FROM actions WHERE op = 'server.set_log') AS changes FROM temporary_log`).one());
  }
  logDeadline(offset) {
    const now = Date.now(), expires = now + offset;
    this.ctx.storage.sql.exec('UPDATE temporary_log SET seen = ?, expires = ?',
      offset < 0 ? expires - 60_000 : now, expires);
    return expires;
  }
  jumpAfterCall(ms) { this.hopClock = ms; }
  reverseLogClock() {
    this.ctx.storage.sql.exec('UPDATE temporary_log SET seen = expires - 1');
  }
  takeReports() { return JSON.stringify(this.reports.splice(0)); }
  async anotherBrowser() {
    const now = Date.now();
    for (const [name, used] of [['second', now], ['expired', now - 90 * day]]) {
      this.ctx.storage.sql.exec('INSERT INTO sessions (account_id, hash, created_at, verified_at, last_used_at) VALUES (12, ?, ?, ?, ?)',
        await hash(`not-a-real-session-${name}`), used, used, used);
    }
  }
  async expiredBrowser() {
    return this.ctx.storage.sql.exec('SELECT last_used_at FROM sessions WHERE account_id = 12 AND hash = ?',
      await hash('not-a-real-session-expired')).one().last_used_at;
  }
  async request(message, number, cli) {
    this.lookup = undefined;
    if (!this.reportLevel && !this.health) return super.request(message);
    const received = this.clock?.[0] ?? Date.now();
    const health = this.health && JSON.parse(message).op === 'server.check'
      ? { upload: this.health.upload, visited: [], measured: 0, pages: 0 } : null;
    const at = health ? this.clock?.[1] : undefined;
    const budget = ['stall', 'late list', 'stall recheck'].includes(this.fault) ? 100 : undefined;
    const clock = this.fault === 'shared deadline' ? () => 1100 * (health.visited.length + health.pages) : Date.now;
    const read = health && checkReads(budget, clock);
    const gated = work => this.ctx.blockConcurrencyWhile(async () => {
      const original = Date.now;
      if (at != null) Date.now = () => at;
      try { return await work(); }
      finally {
        if (this.completed || this.clock || at != null) Date.now = original;
        this.clock = null;
        this.completed = false;
        this.hopClock = null;
      }
    });
    const result = await gated(async () => {
      const admitted = this.clock?.[1] ?? Date.now();
      await this.arm();
      let send = this.send, measure;
      if (health) {
        this.health = health;
        measure = () => {
          health.measured++;
          if (this.fault === 'size') throw Error('not-a-real-secret');
          if (this.fault === 'fraction') return 1.5;
          return this.databaseSize();
        };
        send = (id, message) => read(() => this.checkDatabase(health, id, message));
      }
      const admission = this.health && Number.isSafeInteger(received) && Number.isSafeInteger(admitted)
        ? [received, admitted] : undefined;
      const metadata = JSON.stringify({ number, cli: !!cli, http: !!this.http, admission, producers: !!this.producers });
      return this.db.check_report(message, send, metadata, this.logEnv(), this.inspect, measure);
    });
    if (typeof result === 'string') return result;
    let sizes;
    try {
      sizes = await uploadSizes(JSON.parse(result.prefixes()), options => read(() => this.checkList(health, options)));
    } catch { /* No partial results or provider error text. */ }
    return await gated(() => result.finish(sizes ? JSON.stringify(sizes) : '', this.logEnv()));
  }
  async seed() {
    const sql = this.ctx.storage.sql;
    const now = Date.now();
    for (const [id, name, admin] of [[11, 'ana', 1], [12, 'ben', 0], [13, 'cal', 1]]) {
      sql.exec('INSERT INTO accounts (id, uid, handle, name, server_admin, created_at) VALUES (?, ?, ?, ?, ?, ?)',
        id, new Uint8Array(16).fill(id).buffer, name, name, admin, now);
      sql.exec('INSERT INTO sessions (account_id, hash, created_at, verified_at, last_used_at) VALUES (?, ?, ?, ?, ?)',
        id, await hash(`not-a-real-session-${name}`), now, now, now);
    }
    sql.exec(`INSERT INTO tokens (account_id, hash, name, may, created_at) VALUES (11, ?, 'check', 'read', ?)`,
      await hash('moot_server_not-a-real-token'), now);
    sql.exec(`INSERT INTO tokens (account_id, hash, name, may, created_at, manage_until)
      VALUES (11, ?, 'operator', 'manage', ?, ?)`, await hash('moot_server_not-a-real-manager'), now, now + day);
    sql.exec(`INSERT INTO actions (time, key, op, "on") VALUES (?, 'command', 'setup-link', 'server')`, now - 366 * day);
  }
  publicLimits(resumed) { return this.db.public_limits(resumed); }
  async addressBucket(kind, group) {
    const sql = this.ctx.storage.sql, digest = await hash(group), now = Date.now() + 120_000;
    sql.exec(`UPDATE address_buckets SET charged_at = ?, full_at = ? WHERE kind = ? AND address = ?`,
      now, now + 15_000, kind, digest);
    return sql.exec('SELECT changes() AS n').one().n;
  }
  specialLimits(resumed) { return this.db.special_limits(resumed); }
  staleMembership() { this.ctx.storage.sql.exec('INSERT INTO memberships (account_id, workspace_id) VALUES (12, 1)'); }
  debt(kind, owner) {
    return this.ctx.storage.sql.exec('SELECT full_at - charged_at AS debt FROM rate_buckets WHERE kind = ? AND owner = ?',
      kind, owner).toArray()[0]?.debt;
  }
  bucket(kind, owner, debt) { return bucket(this.ctx.storage.sql, kind, owner, debt); }
  faultAt(fault) { this.fault = fault; }
  lastLookup() { return this.lookup; }
  lastRepairLookup() { return this.repairLookup; }
  info(address) {
    const sql = this.ctx.storage.sql;
    const [row] = sql.exec(`SELECT id, ready, dirty, purging, incarnation, generation,
      (SELECT count(*) FROM actions WHERE op = 'workspace.create' AND target_id = w.id) AS actions,
      (SELECT count(*) FROM memberships WHERE workspace_id = w.id) AS memberships
      FROM workspaces w WHERE address = ?`, address).toArray();
    return row;
  }
  async remove(address) {
    return this.ctx.blockConcurrencyWhile(async () => {
      await this.arm();
      const site = this.env.MOOT_URL;
      const message = { site, origin: site, op: 'workspace.delete', cookie: '__Host-moot_session=not-a-real-session-ana',
        content_type: 'application/json', body: JSON.stringify({ address }) };
      const [status, body] = JSON.parse(await this.withActions(db => db.approved_delete(JSON.stringify(message), this.send)));
      return [status, JSON.parse(body)];
    });
  }
  age(address, days, jumped) {
    const sql = this.ctx.storage.sql, now = Date.now();
    sql.exec('UPDATE workspaces SET deleted_at = ? WHERE address = ?', now - days * day, address);
    sql.exec('UPDATE cleanup_clock SET soonest = ?, seen = ?', now - day, jumped ? now - 2 * day : now);
  }
  async repairAt(offsets) {
    return this.ctx.blockConcurrencyWhile(async () => {
      const original = Date.now, start = Date.now(), active = [];
      const observe = () => active.push(JSON.parse(this.logState()).levels != null);
      let now = start;
      try {
        Date.now = () => now;
        this.fault = null;
        await this.withActions(view => view.repair(async (id, message) => {
          const [, command] = JSON.parse(message);
          if (command === 'Probe') observe(); // The previous creation has finished its local writes.
          const reply = await this.repairSend(id, message);
          if (command.Reconcile) now = start + offsets.shift();
          return reply;
        }));
        observe();
        return active;
      } finally { Date.now = original; }
    });
  }
  async runRepair() {
    return this.ctx.blockConcurrencyWhile(async () => {
      try { await this.withActions(db => db.repair(this.repairSend)); return true; } catch { return false; }
    });
  }
  async cleanupState() {
    const storage = this.ctx.storage;
    const state = storage.sql.exec(`SELECT
      (SELECT count(*) FROM address_buckets) AS addresses,
      (SELECT count(*) FROM address_buckets INDEXED BY address_buckets_charged WHERE charged_at > ?) AS future,
      (SELECT min(charged_at) FROM address_buckets) AS firstCharge,
      (SELECT min(full_at - charged_at) FROM address_buckets) AS leastDebt,
      (SELECT max(full_at - charged_at) FROM address_buckets) AS mostDebt,
      (SELECT count(*) FROM rate_buckets) AS requests,
      (SELECT count(*) FROM report_windows) AS reports,
      (SELECT count(*) FROM actions) AS actions,
      (SELECT seen - elapsed FROM report_clock) AS baseline`, Date.now()).one();
    return JSON.stringify({ ...state, wake: await storage.getAlarm() });
  }
  seedCleanup() {
    const sql = this.ctx.storage.sql, now = Date.now();
    // One more expired row than fits in a pass, plus live debt in each index.
    const rows = 'WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i < 65) ';
    sql.exec(rows + `INSERT INTO address_buckets SELECT 'site', CAST(printf('%032d', i) AS BLOB), 1, 0 FROM n`);
    sql.exec(rows + `INSERT INTO rate_buckets SELECT 'token', i, 1, NULL FROM n`);
    sql.exec(rows + `INSERT INTO report_windows SELECT i, '[1000]', 1000 FROM n`);
    sql.exec(rows + `INSERT INTO actions (time, key, op, "on") SELECT 0, 'command', 'setup-link', 'server' FROM n`);
    // More than one correction batch, all with ten seconds of debt before a day-long jump.
    sql.exec(rows + `INSERT INTO address_buckets SELECT 'token', CAST(printf('%032d', i) AS BLOB), ?, ? FROM n`,
      now + day + 10_000, now + day);
    sql.exec(`INSERT INTO rate_buckets VALUES ('creator', 66, ?, ?)`, now + 600_000, now);
    sql.exec('INSERT INTO report_clock VALUES (1, ?, 1000)', now + day);
    sql.exec(`INSERT INTO report_windows VALUES (66, '[3601000]', 3601000)`);
    sql.exec(`INSERT INTO actions (time, key, op, "on") VALUES (?, 'command', 'setup-link', 'server')`, now);
    return now;
  }
  shortAddressDebt() {
    const charged = Date.now() + day;
    this.ctx.storage.sql.exec('UPDATE address_buckets SET charged_at = ?, full_at = ?', charged, charged + 50);
  }
  seedCorrections() {
    const now = Date.now();
    this.ctx.storage.sql.exec(`WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i < 65)
      INSERT INTO rate_buckets SELECT 'token_destroys', 1000+i, ?, ? FROM n`, now + day + 100_000, now + day);
    return now;
  }
  async corrections() {
    const future = this.ctx.storage.sql.exec(`SELECT count(*) AS n FROM rate_buckets
      WHERE kind = 'token_destroys' AND owner > 1000 AND charged_at > ?`, Date.now()).one().n;
    return [future, this.probeWake, await this.ctx.storage.getAlarm()];
  }
  seedExpiredAddress() {
    this.ctx.storage.sql.exec(`INSERT INTO address_buckets VALUES ('site', zeroblob(32), 1, 0)`);
  }
  hasExpiredAddress() {
    return this.ctx.storage.sql.exec(`SELECT 1 FROM address_buckets WHERE kind = 'site' AND address = zeroblob(32)`).toArray().length === 1;
  }
  expireRequests() { this.ctx.storage.sql.exec('UPDATE rate_buckets SET full_at = 1, charged_at = 0'); }
  expireReports() { this.ctx.storage.sql.exec('UPDATE report_clock SET seen = seen - ?', day); }
  expireActions() { this.ctx.storage.sql.exec('UPDATE actions SET time = 0'); }
  async armNow() { await this.ctx.storage.setAlarm(Date.now()); }
  async armed() { return await this.ctx.storage.getAlarm() !== null; }
  forget(id) { this.ctx.storage.sql.exec('DELETE FROM sessions WHERE account_id = ?', id); }
}

export class CheckWorkspace extends Workspace {
  // Inject faults at the actual alarm write, including the fallback after a failed deadline write.
  alarmWrites = 0;
  watchAlarms(fail, jump = 0) { this.watch = { fail, jump }; }
  timingClock(received, admitted) { this.admission = [received, admitted]; }
  async receive(message) {
    if (this.admission) {
      // Only replace the two calls at JS receipt and entry to the turn, not the admission clock.
      const original = Date.now;
      Date.now = () => this.admission.shift() ?? original();
      try { return await super.receive(message); }
      finally { this.admission = null; Date.now = original; }
    }
    if (!this.watch) return super.receive(message);
    const storage = this.ctx.storage;
    const original = Date.now, setAlarm = storage.setAlarm;
    // Simulate reversal by coming back to wall time. A deadline set in the real past
    // would let the host immediately collect the just-charged bucket.
    if (this.watch.jump < 0) Date.now = () => original() - this.watch.jump;
    storage.setAlarm = async at => {
      this.alarmWrites++;
      if (this.watch.fail) throw Error('not-a-real-secret');
      await setAlarm.call(storage, at);
      if (this.watch.jump) {
        const finish = original() + Math.max(0, this.watch.jump);
        Date.now = () => finish;
      }
    };
    try { return await super.receive(message); }
    finally {
      storage.setAlarm = setAlarm;
      Date.now = original;
    }
  }
  databaseSize() { return this.ctx.storage.sql.databaseSize; }
  writes() { return this.alarmWrites; }
  debt(kind, owner) {
    return this.ctx.storage.sql.exec('SELECT full_at - charged_at AS debt FROM rate_buckets WHERE kind = ? AND owner = ?',
      kind, owner).toArray()[0]?.debt;
  }
  actionDue(ms) {
    const at = Date.now() + ms;
    this.ctx.storage.sql.exec('UPDATE actions SET time = ?', at - 365 * day - 1);
    return at;
  }
  async specialLimits(resumed) {
    // The Rust refill test stops its clock at 120,000 ms and reopens at zero. Don't let a
    // real wall-clock alarm collect its 1970 rows between the two halves of that test.
    return this.ctx.blockConcurrencyWhile(async () => {
      const storage = this.ctx.storage;
      if (!resumed) await storage.deleteAlarm();
      this.db ??= open(storage, 'workspace');
      const result = this.db.special_limits(resumed);
      if (resumed) {
        const next = this.db.workspace_expiry(false);
        if (next != null) await storage.setAlarm(next);
      }
      return result;
    });
  }
  deliveries = 0;
  async alarm() {
    await super.alarm();
    this.deliveries++;
  }
  async armNow() { await this.ctx.storage.setAlarm(Date.now()); }
  async wake() { return this.ctx.storage.getAlarm(); }
  async clearWake() { await this.ctx.storage.deleteAlarm(); }
  async expiryState() {
    const storage = this.ctx.storage;
    const [row] = this.state() == null ? [] : storage.sql.exec(`SELECT closed,
      (SELECT count(*) FROM actions) AS actions,
      (SELECT min(time) FROM actions INDEXED BY actions_time) AS oldest,
      (SELECT count(*) FROM rate_buckets) AS buckets,
      (SELECT min(full_at) FROM rate_buckets INDEXED BY rate_buckets_full) AS full,
      (SELECT count(*) FROM rate_buckets WHERE charged_at IS NULL) AS legacy
      FROM workspace`).toArray();
    return JSON.stringify({ ...row, wake: await this.wake(), deliveries: this.deliveries });
  }
  seedExpiry(backlog) {
    const sql = this.ctx.storage.sql, now = Date.now();
    sql.exec('DELETE FROM rate_buckets');
    sql.exec('DELETE FROM actions');
    sql.exec(`INSERT INTO rate_buckets VALUES ('token', 100, ?, NULL), ('makes', 101, ?, ?)`,
      now + 600_000, now + day + 1_200_000, now + day);
    sql.exec(`INSERT INTO actions (time, key, op, "on") VALUES (?, 'session', 'channel.archive', 'channel')`, now);
    if (backlog) {
      const rows = 'WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i < 65) ';
      sql.exec(rows + `INSERT INTO rate_buckets SELECT json_extract(?, '$[' || (i % 7) || ']'), i, 1, 0 FROM n`,
        JSON.stringify(['token', 'messages', 'searches', 'uploads', 'makes', 'webhook', 'token_destroys']));
      sql.exec(rows + `INSERT INTO actions (time, key, op, "on") SELECT 0, 'session', 'channel.archive', 'channel' FROM n`);
    }
    return now;
  }
  refill() { this.ctx.storage.sql.exec('UPDATE rate_buckets SET full_at = 1, charged_at = 0'); }
  afterYear() { this.ctx.storage.sql.exec('UPDATE actions SET time = 0'); }
  expiryFault(fault) {
    const storage = this.ctx.storage;
    let cleaning;
    const db = open({
      transactionSync: work => storage.transactionSync(() => {
        cleaning = false;
        const result = work();
        if (cleaning && fault === 'commit') throw Error('not-a-real-secret');
        return result;
      }),
      sql: { exec(statement, ...values) {
        if (fault === 'touch' && statement.includes('UPDATE tokens SET last_used_at')) throw Error('not-a-real-secret');
        if (fault === 'handler' && statement.includes('FROM channels c')) throw Error('not-a-real-secret');
        if (statement.includes('DELETE FROM actions')) cleaning = true;
        if ((cleaning && fault === 'cleanup') || (fault === 'deadline' && statement.includes('SELECT min(full_at)'))) {
          throw Error('not-a-real-secret');
        }
        return storage.sql.exec(statement, ...values);
      } },
    }, 'workspace');
    this.db?.free();
    this.db = db;
  }
  bucket(owner, debt, kind = 'token') {
    // A real alarm can reclaim an already full bucket between the call and this synthetic clock jump.
    const sql = this.ctx.storage.sql;
    sql.exec('INSERT OR IGNORE INTO rate_buckets (kind, owner, full_at) VALUES (?, ?, 0)', kind, owner);
    return bucket(sql, kind, owner, debt);
  }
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
  async seedActions() {
    const sql = this.ctx.storage.sql, now = Date.now();
    sql.exec(`INSERT INTO tokens (user_id, hash, name, may, created_by, created_at, manage_until)
      VALUES (1, ?, 'moderator', 'manage', 1, ?, ?)`, await hash('moot_not-a-real-manager'), now, now + day);
    // The workspace writers are not ported yet. Same millisecond, different sequence numbers.
    sql.exec(`INSERT INTO actions (time, by_id, key, token_id, op, "on", target_id, owner_id, channel_id) VALUES
      (?, 1, 'token', 2, 'message.delete', 'message', 47, 2, 2),
      (?, 1, 'session', NULL, 'channel.remove_member', 'user', 2, 2, 2),
      (?, 1, 'session', NULL, 'channel.archive', 'channel', 2, NULL, 2)`, now, now, now - 366 * day);
    sql.exec("UPDATE users SET name = 'Ben Today' WHERE id = 2");
  }
  promote() { this.ctx.storage.sql.exec("UPDATE users SET role = 'admin' WHERE id = 2"); }
  leavePrivateChannel() {
    this.ctx.storage.sql.exec('DELETE FROM members WHERE user_id = 1 AND channel_id = 2');
  }
  state() {
    const sql = this.ctx.storage.sql;
    if (!sql.exec("SELECT name FROM sqlite_schema WHERE name = 'workspace'").toArray().length) return null;
    return JSON.stringify(sql.exec(`SELECT length(push_key) AS bytes, (SELECT count(*) FROM users) AS users,
      (SELECT count(*) FROM members WHERE channel_id = 1) AS members, (SELECT count(*) FROM events) AS events,
      (SELECT sum(uses) FROM invites) AS used FROM workspace`).one());
  }
  newerSchema() {
    this.ctx.storage.sql.exec('UPDATE moot_schema SET version = 9999');
    this.db?.free();
    this.db = undefined;
  }
  async erase() {
    await this.ctx.storage.deleteAll();
    this.db?.free();
    this.db = undefined;
  }
  deactivate() { this.ctx.storage.sql.exec('UPDATE users SET deactivated_at = ? WHERE id = 2', Date.now()); }
  replaceStamp(stamp) { this.ctx.storage.sql.exec('UPDATE workspace SET incarnation = ?', stamp); }
}
