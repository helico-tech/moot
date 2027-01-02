// Local subclasses only. Neither fixture accounts nor failure switches exist in worker.mjs.
import { Server, Workspace, turn } from './worker.mjs';
import { TestProvider } from './check-provider.mjs';
import { open } from './storage.mjs';
import { read, withBuffers as withUploadBuffers, checkReads, uploadSizes } from './r2.mjs';

const hash = text => crypto.subtle.digest('SHA-256', new TextEncoder().encode(text));
const day = 86_400_000;

// A bucket charged before a backwards clock jump, or one that is full again.
function bucket(sql, kind, owner, debt) {
  const charged = Date.now() + (debt ? 120_000 : 0);
  sql.exec('UPDATE rate_buckets SET charged_at = ?, full_at = ? WHERE kind = ? AND owner = ?',
    charged, charged + debt, kind, owner);
  return sql.exec('SELECT full_at FROM rate_buckets WHERE kind = ? AND owner = ?', kind, owner).toArray()[0]?.full_at;
}

// The two ways in which SQLite itself stops taking writes. 'full' is the real page limit of SQLite, which
// only workerd's experimental flag can lower. 'quota' refuses like the platform after the last daily row
// written: rows, keys and alarms all count as one. A key holds the limit across eviction, until it is lifted.
const gib = 1024 ** 3 / 4096, lifted = new WeakMap();
function limit(storage, what, keep = true) {
  lifted.get(storage)?.();
  lifted.delete(storage);
  if (keep) {
    if (what) storage.kv.put('check-limit', what);
    else storage.kv.delete('check-limit');
  }
  if (what === 'full') {
    const { sql } = storage;
    if (keep) sql.exec('CREATE TABLE IF NOT EXISTS check_fill (bytes BLOB NOT NULL)');
    sql.setMaxPageCountForTest(1); // Never below the pages in use. Then take the free ones.
    // INSERT with a SELECT gets a journal of its own. Without one SQLite undoes the whole transaction when
    // it is full, and the platform starts the object again.
    const fill = 'INSERT INTO check_fill SELECT zeroblob(3500) FROM (SELECT 1)';
    while (keep) try { sql.exec(fill); } catch { break; }
    lifted.set(storage, () => sql.setMaxPageCountForTest(gib));
  }
  if (what === 'quota') {
    const refuse = () => { throw Error('Exceeded allowed rows written in Durable Objects free tier.'); };
    const later = async () => refuse();
    const swap = (object, methods) => {
      const before = Object.keys(methods).map(name => [name, Object.getOwnPropertyDescriptor(object, name)]);
      for (const [name, value] of Object.entries(methods)) Object.defineProperty(object, name, { value, configurable: true, writable: true });
      return () => { for (const [name, old] of before) { delete object[name]; if (old) Object.defineProperty(object, name, old); } };
    };
    const { sql, kv } = storage;
    const exec = sql.exec.bind(sql), transaction = storage.transaction.bind(storage);
    const writes = { put: later, delete: later, setAlarm: later, deleteAlarm: later };
    const undo = [
      swap(sql, { exec: (text, ...values) => /^\s*(?:INSERT|UPDATE|DELETE|REPLACE|CREATE|ALTER|DROP|WITH\b[^]*\b(?:INSERT|UPDATE|DELETE)\b)/i.test(text)
        ? refuse() : exec(text, ...values) }),
      swap(kv, { put: refuse, delete: refuse }),
      swap(storage, { ...writes, deleteAll: later, transaction: work => transaction(tx => { swap(tx, writes); return work(tx); }) }),
    ];
    lifted.set(storage, () => undo.forEach(one => one()));
  }
}

export class CheckServer extends Server {
  // Never inherit production Fetch. Only enablePush installs a synthetic receiver.
  sendPush;
  born = Date.now();
  fileMemory() { return { born: this.born, until: this.memory.until }; }

  limit(what) {
    limit(this.ctx.storage, what);
    // The last space in the history too, so that the next action has none.
    while (what === 'full') try {
      this.ctx.storage.sql.exec(`INSERT INTO actions (time, key, op, "on")
        SELECT ?, 'command', 'setup-link', 'server' FROM (SELECT 1)`, Date.now());
    } catch { break; }
  }
  // Like a platform that refuses every call to another object. Count what we still try.
  handoffs = 0;
  refuseCalls(message) {
    this.refused ??= this.handoff;
    this.handoffs = 0;
    this.handoff = message ? async () => {
      this.handoffs++;
      throw Object.assign(Error(message), { overloaded: true });
    } : this.refused;
  }
  refusedCalls() { return this.handoffs; }
  // The last write of the day is the marker of a departure. Nothing takes it away any more.
  limitAtDeparture() {
    const finish = this.finishDeparture;
    this.finishDeparture = (...args) => {
      this.finishDeparture = finish;
      this.limit('quota');
      return finish.apply(this, args);
    };
  }
  marker() { return this.ctx.storage.kv.get('departure') ?? null; }
  // A push cleanup that still has to find its alarm when the object starts.
  async unarmedPushes() {
    this.ctx.storage.sql.exec('INSERT INTO push_cleanup (workspace, due) VALUES (1, ?)', Date.now() + 3_600_000);
    await this.ctx.storage.delete('pushAt');
  }
  staleDirectory(address) { this.ctx.storage.sql.exec('UPDATE workspaces SET dirty = 1 WHERE address = ?', address); }
  // No request comes between the storage calls, so the alarm finds the limit already there.
  async failAlarms() {
    await this.ctx.storage.put('repairAt', Date.now());
    await this.ctx.storage.setAlarm(Date.now());
    this.tries = 0;
    this.limit('quota');
  }
  holdNextAlarm() { this.holdAlarm = true; }
  alarmTries() { return this.tries; }
  giveUpAlarm() { this.tries = 0; return this.ctx.storage.deleteAlarm(); }

  constructor(ctx, env) {
    if (env.TEST_LIMITS) limit(ctx.storage, ctx.storage.kv.get('check-limit'), false);
    const bucket = env.FILES;
    const files = {
      head: (...args) => bucket.head(...args),
      createMultipartUpload: async key => {
        const upload = await bucket.createMultipartUpload(key);
        return {
          uploadPart: async (...args) => {
            if (this.fault === 'hold part') await this.hold();
            return upload.uploadPart(...args);
          },
          complete: async parts => {
            const object = await upload.complete(parts);
            if (this.fault === 'lost complete') throw new Error('Private lost reply');
            return object;
          },
          abort: () => upload.abort(),
        };
      },
      list: async options => {
        if (this.fault === 'hold list') await this.hold();
        if (this.fault === 'before list') throw new Error('Storage unavailable');
        const page = await bucket.list(options);
        if (this.fault === 'after list') throw new Error('Lost list reply');
        return page;
      },
      delete: async keys => {
        if (this.fault === 'hold delete' && keys[0].endsWith('/held')) await this.hold();
        if (this.fault === 'hold discard') await this.hold();
        if (this.fault === 'before delete') throw new Error('Storage unavailable');
        await bucket.delete(keys);
        if (this.fault === 'after delete') throw new Error('Lost delete reply');
      },
      get: async (...args) => {
        if (this.holdGets > 0) {
          this.holdGets--;
          await this.hold();
        } else if (this.fault === 'hold get') await this.hold();
        if (this.fault === 'get') throw new Error('private storage failure');
        if (this.fault === 'missing reply') return undefined;
        const object = await bucket.get(...args);
        if (this.holdBodies > 0) {
          this.holdBodies--;
          const bytes = new Uint8Array(await object.arrayBuffer());
          const body = new ReadableStream({ start: async controller => {
            await this.hold();
            controller.enqueue(bytes);
            controller.close();
          } });
          return { size: object.size, range: object.range, checksums: object.checksums, body };
        }
        return object;
      },
      put: async (...args) => {
        if (this.fault === 'put') throw new Error('private storage failure');
        const object = await bucket.put(...args);
        if (this.fault === 'hold put') await this.hold();
        if (this.fault === 'lost put') throw new Error('private lost reply');
        return object;
      },
    };
    env = { ...env, FILES: files };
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
    // A missing fixture must never fall back to global Fetch. keyMode installs the isolated transport sink.
    super(ctx, env, provider?.fetch ?? null, null);
    this.provider = provider;
    const before = this.beforeSend;
    this.beforeSend = async address => {
      if (this.fault === 'push alarm') throw Error('private push failure');
      return before(address);
    };
    const storage = ctx.storage;
    const transaction = storage.transactionSync.bind(storage);
    storage.transactionSync = work => {
      if (this.failRead) {
        this.failRead = false;
        throw new Error('Private Server read failure');
      }
      return transaction(work);
    };
    // Keep heartbeat alarms out of the per-commit fanout count, including after eviction.
    if (env.TEST_STREAM_TIME) this.streams.now = () => Number(env.TEST_STREAM_TIME);
    const handoff = this.handoff;
    this.handoff = async (id, message, deadline, order, startup) => {
      if (this.observedAccount && JSON.parse(message)[1].Mine) {
        this.observedAccount.mine++;
        if (startup) this.observedAccount.cold++;
      }
      if (this.fault === 'defer refresh commit' && JSON.parse(message)[1].Refresh?.commit) {
        this.fault = null;
        this.deferredRefresh = () => handoff(id, message, deadline, order);
        throw new Error('Unanswered refresh');
      }
      if (this.fault?.startsWith('defer ') && JSON.parse(message)[1][this.fault.slice(6)]) {
        this.fault = null;
        storage.kv.put('deferred', [id, message, deadline, order]);
        throw new Error('Unanswered handoff');
      }
      if (this.fault === 'older probe' && JSON.parse(message)[1].Initialize) {
        const [key] = JSON.parse(message);
        const late = await handoff(id, JSON.stringify([key, 'Probe']), deadline, order - 2).catch(() => null);
        if (late) throw new Error('Older probe replaced a reservation');
      }
      if ((this.fault === 'delay join' || this.fault === 'delay receipt') && JSON.parse(message)[1].Join) {
        const before = this.fault === 'delay join';
        const gate = this.hold();
        const dispatch = () => handoff(id, message, deadline, order, startup);
        const pending = before ? gate.then(dispatch) : dispatch().then(async answer => { await gate; return answer; });
        this.join = pending.then(() => true, () => false);
        this.ctx.waitUntil(this.join);
        return pending;
      }
      const answer = await handoff(id, message, deadline, order, startup);
      const hold = storage.kv.get('delay-reply');
      if (!hold && !this.fault) return answer;
      const command = JSON.parse(message)[1];
      if (command.Send && this.fault === 'lost send receipt') throw Error('Lost send receipt');
      if (this.fault === 'slow create') this.now += command === 'Probe' ? 1200 : 900;
      if (this.fault === 'slow publication' && command.Call?.stream?.Publish) this.now += 2100;
      if (hold && command[hold]) {
        storage.kv.delete('delay-reply');
        const reader = this.streams.readers().find(reader => reader.state.next.key.address === 'bikes');
        reader.socket.serializeAttachment({ ...reader.state, due: 0 });
        await storage.setAlarm(Date.now() + 100);
        const gate = Promise.withResolvers();
        this.delayed = gate;
        const timer = setTimeout(() => { this.overran = true; gate.resolve(); }, 6000);
        try { await gate.promise; } finally { clearTimeout(timer); }
      }
      return answer;
    };
    const counts = this.warningCounts;
    this.warningCounts = what => {
      if (what === 'pushes' && this.diagnosticFailure === 'push counts') throw Error('not-a-real-secret');
      if (what === 'pushes' && this.diagnosticFailure === 'unknown service') {
        const totals = JSON.parse(counts(what));
        totals.services = { unknown: totals.services['fcm.googleapis.com'] };
        return JSON.stringify(totals);
      }
      return counts(what);
    };
    const sequence = this.sequence;
    this.sequence = deadline => {
      const send = sequence(deadline);
      return (id, message) => {
        const command = JSON.parse(message)[1];
        const op = command.Create ? 'Create' + Object.keys(command.Create.creation)[0] :
          typeof command === 'string' ? command : Object.keys(command)[0];
        if (command.Listen) this.readers.push(command.Listen.length);
        else if (deadline === undefined) this.lookup = `${id}:${op}`;
        else this.repairLookup = `${id}:${op}`;
        return send(id, message);
      };
    };
    const send = this.send;
    this.send = async (id, message, deadline) => {
      const [key, command] = JSON.parse(message);
      const op = command.Create ? 'Create' + Object.keys(command.Create.creation)[0] :
        typeof command === 'string' ? command : Object.keys(command)[0];
      if (this.provider && ['MayJoin', 'Join'].includes(op) && /not-a-real-|id\.example|private-subject|__Host-/.test(message)) {
        throw Error('Private provider data in workspace RPC');
      }
      if (['CheckScope', 'PrepareApproval', 'CheckApproval', 'CreateInvite', 'CreateToken', 'CreateRole', 'CreateWebhook', 'Refresh', 'CheckRoleLoss', 'ConfirmToken', 'UndoToken'].includes(op) &&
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
      if (command.Push?.Expire) {
        this.checked = id;
        if (this.fault === `before expiry ${id}`) throw Error('Interrupted');
      }
      if (command.Push?.Take) this.takes++;
      if (command.Push?.Take && this.fault === 'before take') throw Error('Interrupted');
      if (command.Call?.op === 'file.upload') {
        const { stream, initial, staged, oversized, body } = command.Call;
        if (oversized && body !== null) throw new Error('Retained oversized body');
        if (initial !== (!staged && (!stream || 'Start' in stream))) throw new Error('Repeated admission');
      }
      if (this.fault === 'before inspection' && command.Call?.stream?.Inspect) throw new Error('Interrupted');
      if (this.fault === `before ${op}` ||
          (this.fault === 'stop departure' && ['Directory', 'SameMember'].includes(op)) ||
          (this.fault === 'stop both' && ['Commit', 'TokenWorks'].includes(op))) {
        throw new Error('Interrupted');
      }
      const move = command.Directory?.pending.change.Member;
      const leaving = command.Commit?.checked.revoking ?? (move?.account && !move.returning && move.active);
      if (leaving) {
        const source = this.ctx.storage.kv.get('departure');
        if (source !== JSON.stringify([key, leaving])) throw new Error('Missing departure marker');
      }
      if (move?.account || command.Directory?.pending.change.Rename) {
        const { storage } = this.ctx;
        if (!this.info(key.address).dirty || !(await storage.get('repairAt')) || !(await storage.getAlarm())) {
          throw new Error('Unprotected directory write');
        }
      }
      if (op === 'Commit' || op === 'Directory') {
        const team = this.env.WORKSPACES.getByName(id);
        if (this.fault === 'change member') await team.renameMember();
        if (this.fault === 'use token') await team.useHelperToken();
        if (this.fault === 'expire token') await team.expireToken();
        if (this.fault === 'expire manage') await team.expireManage();
        if (this.fault === 'use before commit') await team.useInvite();
        if (this.fault === 'change invite expiry') await team.changeInviteExpiry(command.Commit.checked.input.invite_id);
        if (this.fault === 'rename before commit') await team.renameBoats();
        if (this.fault === 'deactivate before commit') await team.deactivate();
        if (this.fault === 'replace before commit') await team.replaceStamp('replaced');
      }
      if (op === 'Probe' && this.fault === 'after Probe') {
        this.probeWake = { cleanup: await storage.get('cleanupAt'), other: await this.deliveryWake(), alarm: await storage.getAlarm() };
      }
      // Approval fixtures advance only the Server's application clock. A later receipt
      // or undo still runs under the original, real two-second handoff deadline.
      const simulated = Date.now;
      if (this.approvalClock) Date.now = this.approvalClock;
      let reply;
      try { reply = await send(id, message, deadline); }
      finally { Date.now = simulated; }
      // This operation now has a handler. Simulate a failure after admission, retaining its context.
      if (this.fault === 'unavailable list' && command.Call?.op === 'webhook.list') {
        const result = JSON.parse(reply);
        if (result.Ok?.answer?.Ok) {
          result.Ok.answer = { Err: { code: 'unavailable', message: 'That didn’t work. Try again.' } };
          return JSON.stringify(result);
        }
      }
      // The first check in allow.answer is authority only. Lose the second, after proof and claim.
      if (this.fault === 'lost final preview' && command.CheckApproval?.input) {
        if (this.faultTime) Date.now = () => this.faultTime;
        throw Error('Lost preview');
      }
      if (this.fault === 'unknown role' && op === 'CreateRole') throw Error('Lost reply');
      if (this.fault === 'late role' && op === 'CheckApproval') Date.now = () => this.faultTime;
      if (op === 'CheckApproval' && this.fault === 'expire approver') {
        this.ctx.storage.sql.exec('UPDATE sessions SET last_used_at = ? WHERE account_id = 1', Date.now() - 90 * day);
      }
      if (this.fault === 'expire server token' && op === 'Mine') this.ageUnusedToken(6);
      if (command.Create && this.fault === `malformed ${op}`) return JSON.stringify({ Ok: {} });
      if (op === 'CreateToken' && this.fault) {
        const team = this.env.WORKSPACES.getByName(id);
        if (this.fault === 'clock after create' || (this.fault === 'rename at commit' && this.faultTime)) Date.now = () => this.faultTime;
        if (['manage deadline', 'idle deadline', 'no deadline'].includes(this.fault)) {
          await team.grantDeadline(command.Create.authority.grant.Token[0], this.fault, this.faultTime);
        }
        if (this.fault === 'end session after create') this.forget(1);
        if (this.fault === 'replace before undo') await team.changeGrant(JSON.parse(reply).Ok.id, 'replace');
        if (['before UndoToken', 'after UndoToken', 'expire after create'].includes(this.fault)) {
          await team.changeGrant(command.Create.authority.grant.Token[0], 'expire');
        }
      }
      if (op === 'ConfirmToken' && ['manage deadline', 'idle deadline'].includes(this.fault)) Date.now = () => this.faultTime;
      if (this.fault === 'lost confirmation and undo' && ['ConfirmToken', 'UndoToken'].includes(op)) throw Error('Lost reply');
      if (command.Incoming && this.fault === 'stale hook') await this.env.WORKSPACES.getByName(id).replaceStamp('stale');
      if (command.Incoming && this.fault === 'revoke hook') {
        await this.env.WORKSPACES.getByName(id).changeIncoming('deactivate');
      }
      if ((command.McpBearer && this.fault === 'revoke after lookup') ||
          (command.Call?.op === 'message.send' && this.fault === 'revoke before send')) {
        await this.env.WORKSPACES.getByName(id).changeHook('revoke token');
      }
      if (command.Push?.Expire && this.fault === 'lost expiry') throw Error('Lost expiry');
      if (command.Refresh && this.fault === 'expire refresh') {
        this.ctx.storage.sql.exec('UPDATE sessions SET last_used_at = ? WHERE id = ?', Date.now() - 90 * day,
          command.Refresh.principal.Session.id);
      }
      if (command.Refresh?.commit && this.fault === 'late refresh receipt') Date.now = () => this.faultTime;
      if (command.Refresh?.commit && this.fault === 'lost refresh') throw Error('Lost refresh');
      if (command.Push?.Gone && this.fault === 'after gone') throw Error('Lost removal');
      if (command.Push?.Take && this.fault === 'after take') throw Error('Lost post');
      if (op === 'Call') {
        this.calls++;
        if (this.clock) Date.now = () => this.clock[3] ?? this.clock[2];
        if (this.fault === 'stale timing') this.ctx.storage.sql.exec('UPDATE temporary_log SET generation = generation + 1');
      }
      if (op === 'PrepareApproval') this.approvals++;
      if (this.clock && command.Refresh) Date.now = () => command.Refresh.commit ? this.clock[2] : this.clock[3] ?? this.clock[2];
      if (this.clock && (op === 'PrepareApproval' || op === 'CheckApproval')) Date.now = () => this.clock[3] ?? this.clock[2];
      if (this.clock && (op === 'Directory' || op === 'Commit' || op === 'Send' || command.Create)) Date.now = () => this.clock[2];
      if (op === 'Call' && this.hopClock != null) {
        this.completed = true;
        const finish = Date.now() + this.hopClock;
        Date.now = () => finish;
      }

      if (op === 'Call' && this.fault === 'revoke after preview') {
        this.ctx.storage.sql.exec('DELETE FROM sessions WHERE id = ?', this.extra);
      }
      if (op === 'Call' && this.fault === 'expire after preview') {
        this.ctx.storage.sql.exec('UPDATE sessions SET last_used_at = ? WHERE id = ?', Date.now() - 90 * day, this.extra);
      }
      if (['file.delete', 'message.delete', 'user.update'].includes(command.Call?.op)) {
        if (this.fault === 'renew session') await this.renewTemporary();
        if (this.fault === 'change route') this.changeGeneration('harbour', 1);
      }
      if (this.fault === 'name copy' && command.Directory) this.failRead = true;
      if (this.fault === 'handle check' && command.Call?.op === 'user.update') this.failRead = true;
      // The next Server read after inspection belongs to final admission, before publication RPC.
      if (this.fault === 'final admission' && command.Call?.stream?.Inspect) this.failRead = true;
      if (this.fault === `after ${op}` || (this.fault === 'after publication' && command.Call?.staged) ||
          (this.fault === 'after confirmation' && command.Call?.op === 'file.download' && !command.Call.initial) ||
          (this.fault === 'lost MCP touch' && command.McpBearer?.touch)) {
        throw new Error('Lost reply');
      }
      return reply;
    };
  }
  // Keep the synthetic run, clock and captured output separate from the deployment bindings.
  reports = [];
  counts = [];
  deliveries = 0;
  drain() {
    // A manual delivery alarm must clean up at the same instant, not move the
    // synthetic address buckets back to wall time or trigger a second real alarm.
    const clock = Date.now;
    let expiry;
    try {
      if (this.pushTime != null) Date.now = () => this.pushTime;
      expiry = this.db.server_expiry(true);
    } finally { Date.now = clock; }
    const due = this.db.due_diagnostics(this.logEnv(), line => {
      if (this.fault === 'count sink') throw Error('not-a-real-secret');
      this.counts.push(JSON.parse(line));
    });
    return due == null ? expiry : Math.min(expiry ?? Infinity, due);
  }
  repairDirectory(deadline) {
    return this.withActions(view => view.repair(this.sequence(deadline), deadline));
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
  legacyLostHold() {
    // Prior builds also grouped unkeyed rows, including hook.lost.
    this.ctx.storage.sql.exec(`INSERT INTO diagnostic_repeats
      SELECT 'hook.lost', zeroblob(32), seen, 60000, elapsed, 2, ? FROM diagnostic_clock`,
      JSON.stringify({ workspace: 4, webhook: 2, events: 1 }));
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
  async guesses(group) {
    const sql = this.ctx.storage.sql;
    return sql.exec(`SELECT (SELECT count(*) FROM diagnostic_guesses) AS windows,
      (SELECT tries FROM diagnostic_guesses WHERE digest = ?) AS tries,
      (SELECT min(ends) FROM diagnostic_guesses INDEXED BY diagnostic_guesses_end) AS next`, await hash(group)).one();
  }
  fillGuesses() {
    this.ctx.storage.sql.exec(`WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i < 999)
      INSERT INTO diagnostic_guesses SELECT CAST(printf('%032d', i) AS BLOB), elapsed + 600000, 19 FROM n, diagnostic_clock`);
  }
  async emptyLinks(group) {
    const now = Date.now() + 120_000;
    this.ctx.storage.sql.exec(`UPDATE link_limits SET charged_at = ?, full_at = ? WHERE address = ?`,
      now, now + 120_000, await hash(group));
  }
  // Exercise actual SQLite statement failures, including the audit insert after writing the override.
  rejectLogWrite(which) {
    const sql = this.ctx.storage.sql;
    sql.exec('DROP TRIGGER IF EXISTS stop_log');
    const statement = {
      allowance: 'BEFORE INSERT ON rate_buckets',
      override: 'BEFORE UPDATE OF by_id ON temporary_log',
      resume: 'BEFORE UPDATE OF seen ON temporary_log',
      audit: 'BEFORE INSERT ON actions',
      problem: 'BEFORE INSERT ON diagnostic_problems',
    }[which];
    if (statement) sql.exec(`CREATE TRIGGER stop_log ${statement} BEGIN SELECT RAISE(ABORT, 'not-a-real-secret'); END`);
  }
  diagnosticFault(fault) {
    const storage = this.ctx.storage;
    const server = this;
    // Inject only at the storage seam; keep the configured Access and address book alive.
    this.diagnosticFailure = fault;
    if (this.intercepted) return;
    this.intercepted = true;
    const transaction = storage.transactionSync.bind(storage);
    const exec = storage.sql.exec.bind(storage.sql);
    let changed, inside;
    storage.transactionSync = work => transaction(() => {
        changed = false;
        inside = true;
        try {
          const result = work();
          if (changed && server.diagnosticFailure === 'commit') throw Error('not-a-real-secret');
          return result;
        } finally { inside = false; }
    });
    storage.sql.exec = (statement, ...values) => {
        if (!inside) return exec(statement, ...values);
        const fault = server.diagnosticFailure;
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
        return exec(statement, ...values);
    };
  }
  takeCounts() { return JSON.stringify(this.counts.splice(0)); }
  version = '00000000-0000-4000-8000-000000000001';
  serverVersion(id) { this.version = id; }
  producerMode(level) {
    this.producers = true;
    this.reportMode(level, 'off');
    this.keyMode();
  }
  // Observe only transport admission, leaving ordinary HTTP dispatch and its clocks alone.
  keyMode(level) {
    this.db.observe_keys(() => ({ ...this.logEnv(), MOOT_LOG: level ?? this.reportLevel }), this.inspect);
  }
  inspect = record => {
    if (this.fault === 'individual sink') throw Error('not-a-real-secret');
    const line = JSON.parse(record);
    if (this.fault === 'reenter' && line.event === 'action.done') {
      this.rejected = false;
      try { this.db.due_diagnostics(this.logEnv(), () => {}); } catch { this.rejected = true; }
    }
    this.reports.push(line);
  };
  reentryRejected() { return this.rejected; }
  recordLost(key, rows) {
    return turn(this.ctx, async () => {
      await this.armCleanup();
      this.db.record_lost(key, rows, this.logEnv(), this.inspect);
    });
  }
  async withActions(work) {
    if (!this.producers) return work(this.db);
    const view = this.db.with_actions(this.logEnv(), this.inspect);
    try { return await work(view); } finally { view.free(); }
  }
  reportMode(level, slow, http = false) { this.reportLevel = level; this.slow = slow; this.http = http; }
  httpProblem(observation, at) {
    return this.ctx.blockConcurrencyWhile(async () => {
      if (!this.http) return true;
      try { await this.armCleanup(); } catch { return true; }
      const original = Date.now;
      try {
        if (at != null) Date.now = () => at;
        return this.db.record_http(observation, this.logEnv()) ?? true;
      } finally { Date.now = original; }
    });
  }
  almostExpired() {
    this.expiresAt = Date.now() + 60_000;
    const used = this.expiresAt - 90 * day, sql = this.ctx.storage.sql;
    sql.exec('UPDATE sessions SET last_used_at = ? WHERE account_id = 11', used);
    sql.exec("UPDATE tokens SET created_at = ?, last_used_at = NULL WHERE name = 'operator'", used);
    return used;
  }
  credentialsUsed() {
    const sql = this.ctx.storage.sql;
    return [sql.exec('SELECT last_used_at FROM sessions WHERE account_id = 11').one().last_used_at,
      sql.exec("SELECT last_used_at FROM tokens WHERE name = 'operator'").one().last_used_at];
  }
  calls = 0;
  timingWrites = 0;
  approvals = 0;
  timingClock(received, admitted, finished, preview) { this.clock = [received, admitted, finished, preview]; }
  timingState() {
    const slots = this.ctx.storage.sql.exec('SELECT * FROM workspace_timings ORDER BY workspace_id, slot').toArray();
    return JSON.stringify({ slots, calls: this.calls, approvals: this.approvals, writes: this.timingWrites });
  }
  corruptTiming(op) { this.ctx.storage.sql.exec('UPDATE workspace_timings SET op = ?', op); }
  #healthSample;
  healthMode(upload, delay) { this.#healthSample = { upload, delay }; }
  watchAccountReads() { this.observedAccount = { cold: 0, mine: 0 }; }
  accountReads() { return this.observedAccount; }
  exhaustSession() {
    // The full bucket can have been collected while the other sessions were admitted.
    const sql = this.ctx.storage.sql;
    sql.exec("INSERT OR IGNORE INTO rate_buckets (kind, owner, full_at) VALUES ('session', 1, 0)");
    bucket(sql, 'session', 1, 15_000);
  }
  healthState() { return JSON.stringify(this.#healthSample); }
  databaseSize() { return this.ctx.storage.sql.databaseSize; }
  releaseFiles() {
    this.resumeList();
    this.resumeList = null;
  }
  expireManager() {
    this.ctx.storage.sql.exec("UPDATE tokens SET manage_until = ? WHERE name = 'operator'", Date.now() - 1);
  }
  rotate() { this.ctx.storage.sql.exec('UPDATE sessions SET hash = zeroblob(32) WHERE account_id = 11'); }
  async checkList(health, options) {
    const { prefix } = options;
    const page = ++health.pages;
    if (health.delay) await new Promise(resolve => setTimeout(resolve, health.delay));
    const object = { key: prefix + 'not-a-real-name', size: 5 };
    const more = { objects: [object], truncated: true, cursor: 'not-a-real-cursor' };
    switch (this.fault) {
      case 'pause list':
        if (page === 1) await new Promise(resolve => { this.resumeList = resolve; });
        break;
      case 'late list':
        await new Promise(resolve => { this.resumeList = resolve; });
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
    if (health.delay) await new Promise(resolve => setTimeout(resolve, health.delay));
    if (this.fault === 'stall' || (this.fault === 'stall recheck' && health.pages)) return new Promise(() => {});
    const reply = await this.sequence()(id, message);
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
  diagnosticBindings = () => this.reportLevel || this.#healthSample ? { env: this.logEnv(), sink: this.inspect } : undefined;
  logEnv() {
    return { MOOT_URL: this.env.MOOT_URL, MOOT_LOG: this.reportLevel, MOOT_LOG_SLOW: this.slow,
      MOOT_MAX_UPLOAD: this.#healthSample?.upload, MOOT_DATA: 'not-a-real-secret', MOOT_RESCUE_KEY: 'not-a-real-secret',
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
  instance = crypto.randomUUID();
  readers = [];
  async socketFixture(step) {
    const team = this.env.WORKSPACES.getByName('1');
    if (step === 'seed') await this.seed();
    if (step === 'team') await team.seed();
    if (step === 'lose join') await team.loseJoin();
    if (step === 'readers') return this.readers.splice(0).join(',');
    if (step === 'long history') await team.history(1510);
    if (step === 'remove token') await team.revokeToken();
    if (step.startsWith('queued:')) {
      // Override only the transport reading. Keep the actual socket, cursor and access checks.
      const bytes = Number(step.split(':')[1]);
      for (const { socket, state } of this.streams.readers()) {
        if (state.next.user !== 1) continue;
        let first = true;
        Object.defineProperty(socket, 'bufferedAmount', { configurable: true, get() {
          if (step !== 'queued:burst') return bytes;
          if (!first) return 2_000_000;
          first = false;
          return 1;
        } });
      }
    }
    if (step === 'pressure') {
      const { state } = this.streams.readers().find(reader => reader.state.next.user === 1);
      return JSON.stringify([state.next.seq, state.lag ?? 0, state.drain?.delay ?? 0]);
    }
    if (step.startsWith('tick:') || step.startsWith('published:')) {
      const [action, amount] = step.split(':');
      if (action === 'tick') this.streams.now = () => Number(this.env.TEST_STREAM_TIME) + Number(amount);
      else this.streams.publish(this.streams.readers()[0].state.next.key, Number(amount));
      return String((await this.streams.flush(true)) - this.streams.now());
    }
    if (step === 'eligible') return String(this.streams.readers().length);
    if (step === 'looking') {
      const { key } = this.streams.readers()[0].state.next;
      return JSON.stringify(this.looking(key, Date.now()).sort());
    }
    if (step === 'members') return String(await team.seedMembers());
    if (step === 'member state') return JSON.stringify({ ...await team.memberState(), ...this.info('harbour') });
    if (step === 'rollback member') await team.failNextAction();
    if (step === 'member bucket') return JSON.stringify(await team.memberBucket(true));
    if (step === 'member debt') return JSON.stringify(await team.memberBucket(false));
    if (step === 'session bucket') return JSON.stringify(this.allowances(true));
    if (step === 'session debt') return JSON.stringify(this.allowances(false));
    if (step === 'reset requests') this.expireRequests();
    if (step === 'member repair') return String(await this.runRepair());
    if (step === 'member invite') await team.memberInvite(1);
    if (step === 'lose member') await team.loseDirectory();
    if (step === 'fail member copy') this.failCopy(() => this.info('harbour').memberships);
    if (step === 'pending member handle') {
      this.ctx.storage.sql.exec("UPDATE accounts SET handle = 'ben-new' WHERE id = 12");
      this.ctx.storage.sql.exec("UPDATE workspaces SET dirty = 1 WHERE address = 'harbour'");
    }
    if (step.startsWith('fault:')) this.fault = step.slice(6);
    if (step === 'defer members') {
      const read = this.streams.read.bind(this.streams);
      const wake = this.streams.wakeAt.bind(this.streams);
      this.streams.read = async subs => subs.map(() => null);
      this.streams.wakeAt = (when, plan) => wake(plan ? when : Math.max(when, Date.now() + 15_000), plan);
      this.resumeMembers = () => {
        this.streams.read = read;
        this.streams.wakeAt = wake;
        return this.streams.flush(true);
      };
    }
    if (step === 'resume members') await this.resumeMembers();
    if (/^interrupt (before )?(departure|revoke)$/.test(step)) {
      // Leave both the durable marker and the attachments exactly as at dispatch.
      this.finishDeparture = () => { this.departure = undefined; };
      this.streams.flush = async () => {};
      const op = step.endsWith('revoke') ? 'Commit' : 'Directory';
      this.fault = `${step.includes('before') ? 'before' : 'after'} ${op}`;
    }
    if (step === 'interrupted') return String(Boolean(this.ctx.storage.kv.get('departure')));
    if (step === 'close member') {
      const reader = this.streams.readers().find(reader => reader.state.next.user === 2);
      reader.socket.close(1000, 'leaving');
      await this.streams.leave(reader.socket);
    }
    if (step === 'give writer') return String(await team.writer(true));
    if (step === 'member writer') return String(await team.writer(true, 2));
    if (step === 'age writer') await team.ageWriter();
    if (step === 'lose revoke') await team.loseCommit();
    if (step === 'stop revoke') this.fault = 'before Commit';
    if (step === 'stop both') this.fault = step;
    if (step === 'reset fault') this.fault = null;
    if (step === 'end writer') {
      await team.writer(false);
      this.streams.changed.add('1');
      await this.streams.flush();
    }
    if (step === 'extra session' || step === 'idle session') {
      const now = Date.now() - (step === 'idle session' ? 89 * day : 0);
      this.extra = this.ctx.storage.sql.exec(`INSERT INTO sessions
        (account_id, hash, created_at, verified_at, last_used_at) VALUES (11, ?, ?, ?, ?) RETURNING id`,
        await hash('not-a-real-session-extra'), now, now, now).one().id;
    }
    if (step === 'bot') await team.presenceBot();
    if (step === 'grace') {
      const readers = this.streams.readers();
      const { key } = readers[0].state.next;
      const spare = readers.flatMap(({ state }) => JSON.parse(state.spare ?? '[]'));
      const left = spare.find(word => word[0] === 2)[4];
      return JSON.stringify([9999, 10000].map(elapsed =>
        this.streams.presence.snapshot(readers, null, left + elapsed, false).active(key)));
    }
    if (step === 'age presence') {
      for (const room of this.streams.presence.rooms.values()) {
        for (const word of room.values()) word.at -= 600_000;
      }
      await this.streams.flush(true);
    }
    if (step === 'defer typing') {
      await team.addToPlans(2);
      const read = this.streams.read.bind(this.streams);
      this.streams.read = async (...args) => {
        this.streams.read = read;
        const pages = await read(...args);
        this.deferred = pages.length;
        await team.removeFromPlans();
        return pages.map(() => null); // the batch budget ran out before these two
      };
    }
    if (step === 'resume typing') {
      await this.streams.flush(true);
      await team.addToPlans(1);
      return String(this.deferred);
    }
    if (step === 'history') {
      await team.history();
      // Hold just the immediate continuation until the test has evicted this instance.
      const wake = this.streams.wakeAt.bind(this.streams);
      this.streams.wakeAt = (when, plan) => wake(plan ? when : Math.max(when, Date.now() + 15_000), plan);
    }
    if (step === 'interrupt') {
      await team.removeFromPlans();
      await this.ctx.storage.put('repairAt', null);
      const clock = () => this.ctx.storage.sql.exec('SELECT seen FROM cleanup_clock').toArray()[0]?.seen;
      const before = clock();
      const read = this.streams.read;
      let interrupted = false;
      this.streams.read = () => { interrupted = true; throw new Error('Interrupted flush'); };
      try { await this.alarm(); } catch { /* the next instance must recover */ }
      finally { this.streams.read = read; }
      const wake = await this.ctx.storage.getAlarm();
      if (!interrupted || !wake || wake > Date.now() + 5000 || before !== clock()) throw new Error('Lost alarm');
    }
    if (step === 'pending restore') {
      this.ctx.storage.sql.exec("UPDATE workspaces SET dirty = 1, opening = (address = 'boats')");
    }
    if (step === 'partial repair') {
      const { storage } = this.ctx;
      await storage.put('repairAt', 0);
      // Advance the clock shared by the JS deadline and Wasm only after real replies.
      // Bikes fails after 1800 ms. Boats needs 400 ms and can finish on a fresh turn.
      const cursor = () => storage.sql.exec('SELECT after_id FROM cleanup_clock').one().after_id;
      const clock = Date.now, handoff = this.handoff, attempts = [];
      let now = clock();
      Date.now = () => now;
      this.handoff = async (id, message, deadline, order) => {
        if (cursor() !== Number(id)) throw new Error('Missing crash rotation before dispatch');
        const result = await handoff(id, message, deadline, order);
        if (JSON.parse(message)[1].Advance) {
          attempts.push(id);
          if (id === '2') { now += 1800; throw new Error('Lost reply'); }
          if (id === '3') now += 400;
        }
        return result;
      };
      try { await this.alarm(); } finally { this.handoff = handoff; Date.now = clock; }
      if (!(await storage.get('repairAt') > now)) throw new Error('No retry delay');
      return JSON.stringify([attempts, cursor(), this.info('bikes').dirty, this.info('boats').dirty]);
    }
    if (step.startsWith('delay reply:')) this.ctx.storage.kv.put('delay-reply', step.split(':')[1]);
    if (step === 'release reply') {
      if (!this.delayed || this.overran) throw new Error('Unbounded handoff');
      const before = this.streams.changed.size;
      this.delayed.resolve();
      await new Promise(resolve => setTimeout(resolve, 0));
      if (this.streams.changed.size !== before || this.streams.publications.size || this.streams.said || this.streams.typing) {
        throw new Error('Late reply changed Server');
      }
    }
    if (step === 'delay repair') {
      const { storage } = this.ctx;
      storage.sql.exec("UPDATE workspaces SET dirty = 1 WHERE address IN ('bikes', 'boats')");
      const [reader] = this.streams.readers();
      reader.socket.serializeAttachment({ ...reader.state, due: 0 });
      const earlier = Date.now() + 4000;
      await storage.put('liveAt', earlier);
      await storage.setAlarm(earlier);
      await storage.put('repairAt', 0);
      // Hold the real reply after commit. Release only after the gate has returned.
      const handoff = this.handoff, calls = [];
      let release, timer, overran = false;
      this.handoff = async (id, message, deadline, order) => {
        const result = await handoff(id, message, deadline, order);
        if (id === '1') return result;
        if (await storage.getAlarm() !== earlier) throw new Error('Prearm displaced an earlier alarm');
        calls.push(id);
        if (release) return result;
        return new Promise(resolve => {
          release = () => resolve(result);
          timer = setTimeout(() => { overran = true; release(); }, 8000);
        });
      };
      try {
        await this.alarm();
        if (overran || !release || reader.socket.deserializeAttachment().due <= Date.now()) {
          throw new Error('Healthy reader waited for repair');
        }
        if (await storage.getAlarm() !== earlier || !(await storage.get('repairAt') > Date.now())) {
          throw new Error('Lost alarm or retry');
        }
      } finally {
        this.handoff = handoff;
        clearTimeout(timer);
        release?.();
      }
      await new Promise(resolve => setTimeout(resolve, 0));
      if (this.streams.changed.size || this.streams.publications.size) throw new Error('Late handoff');
      const cursor = storage.sql.exec('SELECT after_id FROM cleanup_clock').one().after_id;
      return JSON.stringify([calls, cursor, this.info('bikes').dirty, this.info('boats').dirty]);
    }
    if (step === 'retry repair') {
      await this.ctx.storage.put('repairAt', 0);
      await this.alarm();
      return JSON.stringify([this.info('bikes').dirty, this.info('boats').dirty, await this.ctx.storage.get('repairAt')]);
    }
    if (step === 'repair failure') {
      const { storage } = this.ctx;
      storage.sql.exec("UPDATE workspaces SET dirty = 1 WHERE address = 'broken'");
      const live = () => this.ctx.getWebSockets().filter(socket => socket.readyState === WebSocket.OPEN);
      // Make the oldest waiter a reader from before a delete and restore.
      for (const [i, socket] of live().entries()) {
        const state = socket.deserializeAttachment();
        if (i === 0) state.next.key.generation--;
        socket.serializeAttachment({ ...state, pending: i, due: 0 });
      }
      let failed = 0;
      const send = this.send;
      this.send = async (id, message, deadline) => {
        if (id === '2') { failed++; throw new Error('Second object unavailable'); }
        return send(id, message, deadline);
      };
      try {
        for (let i = 0; i < 2; i++) {
          await storage.put('repairAt', 0);
          await this.alarm();
          if (!(await storage.get('repairAt') > Date.now())) throw new Error('No retry delay');
        }
      } finally { this.send = send; }
      const generation = this.info('harbour').generation;
      const remaining = live();
      for (const socket of remaining) {
        const state = socket.deserializeAttachment();
        if (state.next.key.generation !== generation || state.due <= Date.now()) throw new Error('Stale reader');
      }
      return `${failed}:${remaining.length}`;
    }
    if (step === 'rotate') {
      this.ctx.storage.sql.exec('UPDATE sessions SET hash = ? WHERE account_id = 11', await hash('not-a-real-rotation'));
      const { id } = this.ctx.storage.sql.exec('SELECT id FROM sessions WHERE account_id = 12').one();
      if (!this.db.end_test_session(BigInt(id), 12n)) throw new Error('No logout');
      await team.revokeToken();
      await this.streams.flush();
      return String(this.ctx.getWebSockets().filter(socket => socket.readyState === WebSocket.OPEN).length);
    }
    if (step === 'buffer') return typeof this.ctx.getWebSockets()[0].bufferedAmount;
    if (step === 'inspect') {
      const states = this.ctx.getWebSockets().map(socket => socket.deserializeAttachment());
      if (/not-a-real|"hash"|"cookie"|"Bearer"/.test(JSON.stringify(states))) throw new Error('Stored a credential');
      return String(states.filter(state => state?.ready).length);
    }
    return this.instance;
  }
  // Advance only the test Server, for one request at a time.
  at(now) { this.now = now; }
  async #atClock(work) {
    const now = Date.now;
    if (this.faultTime) this.approvalClock = now;
    if (this.now) Date.now = () => this.now;
    try { return await work(); }
    finally { this.approvalClock = undefined; if (Date.now !== now) Date.now = now; }
  }
  async request(message, body, number, cli) {
    this.lookup = undefined;
    if (number && (this.reportLevel || this.#healthSample)) return this.diagnostic(message, number, cli);
    const reply = await this.#atClock(() => super.request(message, body));
    if (this.fault === 'after role request' && JSON.parse(message).op === 'user.set_role') throw Error('Lost reply');
    if (this.fault === 'after webhook request' && JSON.parse(message).op === 'webhook.create') throw Error('Lost reply');
    if (this.fault === 'after token request' && JSON.parse(message).op === 'token.create') throw Error('Lost reply');
    if (this.fault === 'after invite request' && JSON.parse(message).op === 'invite.create') throw Error('Lost reply');
    if (this.fault !== 'previous server.info' || JSON.parse(message).op !== 'server.info') return reply;
    return JSON.stringify([...JSON.parse(reply).slice(0, 3), 'previous-deployment']);
  }
  savedProviderCounts() { return this.ctx.storage.kv.get('providerCounts'); }
  providerCounts = (what, value) => {
    if (this.diagnosticFailure === 'provider counts') throw Error('not-a-real-secret');
    if (value === undefined) return this.ctx.storage.kv.get('providerCounts');
    this.ctx.storage.kv.put('providerCounts', value);
  };
  async redirect(message) {
    if (this.fault === 'before redirect') throw Error('Interrupted');
    const reply = await super.redirect(message);
    if (this.fault === 'after redirect') throw Error('Lost reply');
    return reply;
  }
  memoryUntil() { return this.memory.until; }
  async diagnostic(message, number, cli) {
    const received = this.clock?.[0] ?? Date.now();
    const health = this.#healthSample && JSON.parse(message).op === 'server.check'
      ? { upload: this.#healthSample.upload, delay: this.#healthSample.delay, visited: [], measured: 0, pages: 0 } : null;
    // A preview and a commit use the same handoff deadline, starting at admission.
    const at = health || this.clock?.[3] != null ? this.clock?.[1] : undefined;
    // Leave one millisecond only for the read that will stall. Slow setup or a
    // real R2 list must not spend that millisecond before the recheck begins.
    const wall = Date.now;
    const clock = () => {
      if (this.fault === 'shared deadline') return 1100 * (health.visited.length + health.pages);
      if (this.fault === 'late list') return health.visited.length === 2 ? 4999 : 0;
      if (this.fault === 'stall recheck') return health.pages === 2 ? 4999 : 0;
      return wall();
    };
    const read = health && checkReads(this.fault === 'stall' ? 1 : undefined, clock);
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
    let uploadCookie;
    const result = await gated(async () => {
      const admitted = this.clock?.[1] ?? Date.now();
      return this.requestTurn(message, (send, active, withdraw, arm) => {
        let measure = JSON.parse(message).op === 'account.show' ? this.warningCounts : undefined;
        if (health) {
          this.#healthSample = health;
          measure = what => {
            if (what === 'connected') return this.streams.readers().length;
            if (what === 'pushes' || what === 'provider') return this.warningCounts(what);
            health.measured++;
            if (this.fault === 'size') throw Error('not-a-real-secret');
            if (this.fault === 'fraction') return 1.5;
            return this.databaseSize();
          };
          send = (id, message) => read(() => this.checkDatabase(health, id, message));
        }
        const admission = this.#healthSample && Number.isSafeInteger(received) && Number.isSafeInteger(admitted)
          ? [received, admitted] : undefined;
        const metadata = JSON.stringify({ number, cli: !!cli, http: !!this.http, admission, producers: !!this.producers });
        return this.db.numbered_request(message, send, metadata, this.logEnv(), this.inspect,
          [measure, arm, active, withdraw, cookie => { uploadCookie = cookie; }, this.pushes.enabled ? this.beforeSend : undefined, this.inspect]);
      });
    });
    if (!health) return this.finishRequest(message, undefined, result, uploadCookie);
    if (typeof result === 'string') return result;
    let sizes;
    try {
      sizes = await uploadSizes(JSON.parse(result.prefixes()), options => read(() => this.checkList(health, options)));
    } catch { /* No partial results or provider error text. */ }
    return await gated(() => result.finish(sizes ? JSON.stringify(sizes) : '', this.logEnv()));
  }
  keepHandle(handle, until) {
    this.ctx.storage.sql.exec('INSERT INTO old_handles (handle, account_id, until) VALUES (?, 13, ?)', handle, until);
  }
  async temporarySession() {
    const now = Date.now();
    this.ctx.storage.sql.exec('INSERT INTO sessions (account_id, hash, created_at, verified_at, last_used_at) VALUES (11, ?, ?, ?, ?)',
      await hash('not-a-real-session-temporary'), now, now, now);
  }
  async renewTemporary() {
    this.ctx.storage.sql.exec('UPDATE sessions SET hash = ? WHERE hash = ?',
      await hash('not-a-real-session-renewed'), await hash('not-a-real-session-temporary'));
  }
  async closeTemporary() {
    this.ctx.storage.sql.exec('DELETE FROM sessions WHERE hash = ?', await hash('not-a-real-session-renewed'));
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
    for (const [id, suffix, may, until] of [[11, '', 'read'], [11, '-write', 'write'],
      [11, '-manage', 'manage', now + day], [11, '-expired', 'manage', now], [12, '-member', 'manage', now + day],
      [11, '-idle', 'read']]) {
      sql.exec(`INSERT INTO tokens (account_id, hash, name, may, manage_until, created_at) VALUES (?, ?, 'check', ?, ?, ?)`,
        id, await hash(`moot_server_not-a-real-token${suffix}`), may, until ?? null, now);
    }
    sql.exec(`INSERT INTO tokens (account_id, hash, name, may, created_at, manage_until)
      VALUES (11, ?, 'operator', 'manage', ?, ?)`, await hash('moot_server_not-a-real-manager'), now, now + day);
    sql.exec(`INSERT INTO actions (time, key, op, "on") VALUES (?, 'command', 'setup-link', 'server')`, now - 366 * day);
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
    const exec = storage.sql.exec.bind(storage.sql);
    let admission;
    storage.sql.exec = (statement, ...args) => {
      if (statement.includes('INSERT INTO rate_buckets')) admission = true;
      return exec(statement, ...args);
    };
    storage.transactionSync = work => {
      admission = false;
      const skipped = transact(() => {
        work();
        if (admission) return true;
        // Skip the heartbeat before workspace.delete, not the deletion itself.
        if (deleting && !storage.sql.exec('SELECT deleted_at FROM workspaces WHERE address = ?', deleting).one().deleted_at) return true;
        delete storage.sql.exec;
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
  faultAt(fault, at) {
    this.fault = fault;
    this.faultTime = at;
    if (fault === 'expire deletion requester') {
      this.ctx.storage.sql.exec('UPDATE tokens SET manage_until = ? WHERE account_id = 11 AND manage_until > ?', at, Date.now());
    }
  }
  swapApprovalTargets() {
    const sql = this.ctx.storage.sql;
    // Swap only the public names; keep both original identities intact.
    for (const [table, column, a, b] of [['accounts', 'handle', 'ana', 'cal'], ['workspaces', 'address', 'first', 'spare']]) {
      for (const [from, to] of [[a, 'temporary'], [b, a], ['temporary', b]]) {
        sql.exec(`UPDATE ${table} SET ${column} = ? WHERE ${column} = ?`, to, from);
      }
    }
  }
  async seedMcp() {
    const now = Date.now();
    this.ctx.storage.sql.exec(`INSERT INTO tokens (account_id, hash, name, may, manage_until, created_at)
      VALUES (11, ?, 'manage', 'manage', ?, ?)`, await hash('moot_server_not-a-real-manage'), now + day, now);
  }
  // The trusted network group and clock are fixture inputs, never HTTP headers.
  peer = '2001:db8::1';
  setPeer(address) { this.peer = address; }
  incoming(head, bytes) {
    if (this.fault === 'Server RPC') throw Error('private Server failure');
    return super.incoming(JSON.stringify({ ...JSON.parse(head), address: this.peer }), bytes);
  }
  addresses() {
    return JSON.stringify(this.ctx.storage.sql.exec('SELECT kind, hex(address) AS digest, full_at, charged_at FROM address_buckets ORDER BY address').toArray());
  }
  mcpSite(site, address, number) { return this.#atClock(() => super.mcpSite(site, this.peer, number)); }
  mcp(head, bytes, number) {
    if (this.fault === 'Server RPC') throw Error('private Server failure');
    return this.#atClock(() => super.mcp(JSON.stringify({ ...JSON.parse(head), address: this.peer }), bytes, number));
  }
  usedToken(name) { return this.ctx.storage.sql.exec('SELECT last_used_at FROM tokens WHERE name = ? ORDER BY id LIMIT 1', name).one().last_used_at; }
  setClock(now) {
    this.pushTime = now;
    this.pushNow = () => this.pushTime;
  }
  async interruptExpiry(now) {
    this.pushTime = now;
    const schedule = this.pushes.schedule;
    this.pushes.schedule = async () => { throw Error('Interrupted after cleanup'); };
    try { await super.alarm(); return false; } catch { return true; } finally { this.pushes.schedule = schedule; }
  }
  // Check the physical alarm separately from the deadlines under test. Address and action
  // cleanup can win even when no session or delivery work remains.
  async deliveryWake(verifyAlarm = true) {
    const { storage } = this.ctx;
    const at = name => storage.kv.get(name) ?? Infinity;
    const next = Math.min(at('repairAt'), at('accessAt'), at('liveAt'), at('pushAt'));
    if (verifyAlarm) {
      const alarm = await storage.getAlarm();
      if ((alarm ?? Infinity) !== Math.min(next, at('cleanupAt'))) throw Error('Wrong combined Server wake');
    }
    return Number.isFinite(next) ? next : null;
  }
  async expiryState() {
    const storage = this.ctx.storage;
    return JSON.stringify({ alarm: await this.deliveryWake(), checked: this.checked, next: Number(this.db.push_expiry() ?? -1n),
      work: storage.sql.exec('SELECT * FROM push_cleanup ORDER BY workspace').toArray(),
      watches: storage.sql.exec('SELECT count(*) AS n FROM push_watch').one().n });
  }
  usedSession(id) {
    return this.ctx.storage.sql.exec('SELECT last_used_at FROM sessions WHERE id = ?', id).one().last_used_at;
  }
  async renew(session, name, used) {
    this.ctx.storage.sql.exec('UPDATE sessions SET hash = ?, last_used_at = ? WHERE id = ?',
      await hash(`not-a-real-session-${name}`), used, session);
  }
  async signIn(account, name, used) {
    return this.ctx.storage.sql.exec('INSERT INTO sessions(account_id,hash,created_at,verified_at,last_used_at) VALUES (?,?,?,?,?) RETURNING id',
      account, await hash(`not-a-real-session-${name}`), used, used, used).one().id;
  }
  retire(session, rollback = false) {
    return turn(this.ctx, async () => {
      const storage = this.ctx.storage;
      const pending = await this.pushes.arm(this.pushNow() + 60_000);
      const stop = {};
      let read;
      try {
        storage.transactionSync(() => {
          read = storage.sql.exec('DELETE FROM sessions WHERE id = ?', session).rowsRead;
          if (rollback) throw stop;
        });
      } catch (error) { if (error !== stop) throw error; }
      await this.pushes.finishExpiry(pending);
      return read;
    });
  }
  // Restore the populated Server to step 20, before push expiry and guessing.
  async beforeWatch() {
    const storage = this.ctx.storage;
    await storage.deleteAlarm();
    storage.transactionSync(() => storage.sql.exec(`DROP TABLE diagnostic_guesses;
      DROP TRIGGER push_retire; DROP TRIGGER push_restore; DROP INDEX push_open;
      DROP TABLE push_watch; DROP TABLE push_cleanup;
      UPDATE moot_schema SET version = 20;`));
  }
  largeDirectory(size) {
    this.ctx.storage.sql.exec(`WITH RECURSIVE n(i) AS (VALUES(100) UNION ALL SELECT i+1 FROM n WHERE i < ?)
      INSERT INTO workspaces(id, address, name, created_at, deleted_at, incarnation, ready)
      SELECT i, 'old-'||i, 'Closed', 1, ?, 'old', 1 FROM n`, 99 + size, Date.now());
  }
  measureExpiry() {
    const sql = this.ctx.storage.sql;
    delete sql.exec;
    const exec = sql.exec.bind(sql);
    this.read = [];
    sql.exec = (...args) => {
      const cursor = exec(...args);
      this.read.push(cursor);
      return cursor;
    };
  }
  pushExpiryReads() {
    delete this.ctx.storage.sql.exec;
    return this.read.reduce((n, cursor) => n + cursor.rowsRead, 0);
  }
  deliveryRun() {
    try { return this.db.delivery_run(this.logEnv()); } catch { return undefined; }
  }
  enablePush(now, live = false) {
    this.pushTime = now;
    this.pushNow = () => this.pushTime ?? Date.now();
    this.words = new Map();
    this.takes = 0;
    this.targets = [];
    if (!live) this.looking = (key, at, only) => {
      if (only != null) this.targets.push(only);
      const words = only == null ? [...this.words.values()] : [this.words.get(`${key.id}:${only}`)];
      return words.filter(word => word?.id === key.id && word.generation === key.generation && word.stamp === key.stamp &&
        at >= word.at && at - word.at < 120_000).map(word => word.user);
    };
    this.sent = [];
    this.sendPush = async request => {
      const bytes = new Uint8Array(await request.arrayBuffer());
      this.sent.push({ path: new URL(request.url).pathname, redirect: request.redirect,
        ttl: request.headers.get('ttl'), encrypted: bytes.length > 100 && !new TextDecoder().decode(bytes).includes('synthetic') });
      if (this.answer === 'hold') {
        return new Promise(resolve => {
          this.pushRelease.push(resolve);
          request.signal.addEventListener('abort', () => { this.aborted = true; resolve(undefined); });
        });
      }
      if (this.answer === 'throw') throw Error('private service error');
      if (this.answer === 'timeout') return null;
      return this.answer ?? 204;
    };
    this.pushRelease = [];
    if (live || now != null) this.trackPushes = attempts => Promise.all(attempts);
  }
  sayPush(address, user, at) {
    const { id, generation, incarnation: stamp } = this.info(address);
    const name = `${id}:${user}`;
    if (at == null) this.words.delete(name);
    else this.words.set(name, { id, stamp, generation, user, at });
  }
  pushMessage(address, nonce) {
    return this.ctx.blockConcurrencyWhile(async () => {
      try {
        const { key, looking } = await this.pushes.before(address);
        return await this.pushes.call(key, { Message: { nonce, looking } });
      } catch { return false; }
    });
  }
  // Stop after reserving the batch. No Take or transport starts before the simulated eviction.
  async reservePush(now) {
    this.pushTime = now;
    await this.repair(false);
  }
  async pushRun(now, answer) {
    this.pushTime = now;
    this.answer = answer;
    await super.alarm();
  }
  resumePush(answer, count = this.pushRelease.length, offset = 0) {
    for (const resolve of this.pushRelease.splice(offset, count)) resolve(answer);
  }
  pushHealth() {
    const kv = this.ctx.storage.kv;
    return { wake: kv.get('pushAt') ?? null, saved: kv.get('push-totals') };
  }
  async pushState(verifyAlarm) {
    return JSON.stringify({ sent: this.sent, takes: this.takes, targets: this.targets,
      running: this.pushes.running.size, due: Number(this.db.push_wake() ?? 0n),
      alarm: await this.deliveryWake(verifyAlarm), aborted: !!this.aborted });
  }
  syntheticClock(on) { this.synthetic = on; }
  async publicLimits(resumed) {
    // The Rust test uses 1970. Do not mix in real wall-clock collection between its halves.
    if (!resumed) await this.ctx.storage.deleteAlarm();
    return this.db.public_limits(resumed);
  }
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
  // A workspace stub held by the Node test prevents workerd from evicting it. Use one per turn.
  async seedReplay() { await this.env.WORKSPACES.getByName('1').seedReplay(); }
  async changeReplayAccess() { await this.env.WORKSPACES.getByName('1').changeReplayAccess(); }
  async trimEvents() { await this.env.WORKSPACES.getByName('1').trimEvents(); }
  async revokeToken() { await this.env.WORKSPACES.getByName('1').revokeToken(); }
  held = [];
  // Drive the real Server transfer with a pull-controlled body, without HTTP read-ahead.
  pacedReads() { return this.pulls; }
  async paced(workspace, who, count, size, tick, pause) {
    this.pulls = 0;
    const message = JSON.stringify({ site: this.env.MOOT_URL, max_upload: 50_000_000, workspace,
      op: 'file.upload', raw: { name: 'phone', length: who.cookie ? String(size) : null }, ...who });
    const send = async i => {
      let left = size;
      const body = new ReadableStream({ pull: async controller => {
        if (left === size && (!tick || pause)) await this.hold();
        this.pulls++;
        if (tick) this.now += tick;
        const chunk = new Uint8Array(Math.min(left, tick === 29_000 ? 1 : tick ? 32 * tick : 65_536));
        chunk[0] = i;
        controller.enqueue(chunk);
        left -= chunk.length;
        if (!left) controller.close();
      } }, { highWaterMark: 0 });
      const reply = await this.request(message, body);
      return JSON.parse(reply)[0];
    };
    return Promise.all(Array.from({ length: count }, (_, i) => send(i)));
  }
  // All twenty slots are busy. Advance only the queue timers after admission.
  async downloadQueue(message) {
    const timers = [], replies = [], timer = globalThis.setTimeout;
    let entered;
    try {
      globalThis.setTimeout = (fn, ms, ...args) => {
        if (ms !== 30_000) return timer(fn, ms, ...args);
        timers.push(fn);
        entered.resolve();
      };
      for (let i = 0; i < 178; i++) {
        entered = Promise.withResolvers();
        const reply = this.request(message);
        replies.push(reply);
        await Promise.race([entered.promise, reply]);
      }
    } finally {
      globalThis.setTimeout = timer;
      for (const expire of timers) expire();
    }
    const statuses = (await Promise.all(replies)).map(reply => JSON.parse(reply)[0]);
    return [timers.length, statuses.filter(status => status === 429).length];
  }
  stallBodies(count) { this.holdBodies = count; }
  stallGets(count) { this.holdGets = count; }
  hold() {
    this.fault = null;
    const gate = Promise.withResolvers();
    this.held.push(gate);
    return gate.promise;
  }
  isHeld() { return this.held.length; }
  release(fail = false) {
    for (const gate of this.held.splice(0)) {
      if (fail) gate.reject(new Error('interrupted'));
      else gate.resolve();
    }
  }
  order(value) {
    if (value !== undefined) this.ctx.storage.kv.put('handoffOrder', value);
    return this.ctx.storage.kv.get('handoffOrder') ?? 0;
  }
  async releaseRefresh() {
    const apply = this.deferredRefresh;
    delete this.deferredRefresh;
    return apply().then(() => true, () => false);
  }
  async releaseDeferred() {
    const { kv } = this.ctx.storage;
    const args = kv.get('deferred');
    if (!args) throw new Error('No deferred handoff');
    kv.delete('deferred');
    return this.handoff(...args).then(() => true, () => false);
  }
  releaseJoin() {
    this.release();
    return this.join;
  }
  watchRefreshBudget(size) {
    const sql = this.ctx.storage.sql, exec = sql.exec.bind(sql);
    sql.exec = (statement, ...args) => {
      if (statement.startsWith('UPDATE sessions SET last_used_at')) {
        delete sql.exec;
        // Probe while the session update is executing, not after returning the answer.
        this.refreshReserved = this.fits(50 * 1024 * 1024 - size + 1).then(fits => !fits);
      }
      return exec(statement, ...args);
    };
  }
  refreshInBudget() { return this.refreshReserved; }
  holdBuffers(size) { return withUploadBuffers(size, () => this.hold()); }
  async fits(size) {
    try { return await withUploadBuffers(size, () => true); } catch { return false; }
  }
  lastLookup() { return this.lookup; }
  lastRepair() { return this.repairLookup; }
  info(address) {
    const sql = this.ctx.storage.sql;
    const [row] = sql.exec(`SELECT id, ready, dirty, purging, files_gone, incarnation, generation,
      (SELECT count(*) FROM actions WHERE op = 'workspace.create' AND target_id = w.id) AS actions,
      (SELECT count(*) FROM actions WHERE op = 'workspace.delete' AND target_id = w.id) AS deletions,
      (SELECT count(*) FROM memberships WHERE workspace_id = w.id) AS memberships
      FROM workspaces w WHERE address = ?`, address).toArray();
    return row;
  }
  // The standalone webhook fixtures also use real directory lookups.
  hookDirectory(id, stamp = 'test', generation = 0) {
    this.ctx.storage.sql.exec(`INSERT INTO workspaces(id, address, name, created_at, incarnation, generation, ready)
      VALUES (?, ?, 'Team', 1, ?, ?, 1) ON CONFLICT(id) DO UPDATE SET
      incarnation = excluded.incarnation, generation = excluded.generation`, id, `team-${id}`, stamp, generation);
  }
  missingDirectory(id) { this.ctx.storage.sql.exec('DELETE FROM workspaces WHERE id = ?', id); }
  opening(id, opening) { this.ctx.storage.sql.exec('UPDATE workspaces SET opening = ? WHERE id = ?', +opening, id); }
  checks = 0;
  directoryChecks() { return this.checks; }
  async webhookActive(key) {
    this.checks++;
    if (this.fault === 'failed check') throw Error('private directory failure');
    if (this.fault === 'delay check') await new Promise(resolve => { this.releaseCheck = resolve; });
    return super.webhookActive(key);
  }
  checking() { return !!this.releaseCheck; }
  resumeCheck() { this.releaseCheck(); this.releaseCheck = undefined; }
  pendingHandle() {
    const { sql } = this.ctx.storage;
    sql.exec("UPDATE accounts SET handle = 'cal-new' WHERE id = 13");
    sql.exec("INSERT INTO old_handles VALUES ('cal', 13, ?), ('retained', 12, ?)", Date.now() + day, Date.now() + day);
    sql.exec("UPDATE workspaces SET dirty = 1 WHERE address = 'bikes'");
  }
  arms = 0;
  armAttempts() { return this.arms; }
  async arm(access) {
    if (!access && this.fault === 'repair alarm') throw Error('private storage failure');
    if (this.fault === 'refresh alarm') throw Error('private storage failure');
    if (this.fault === 'before arm') throw Error('Interrupted');
    if (this.fault === 'repair arm' || (!access && this.fault === 'fail deletion arm')) {
      this.arms++;
      throw new Error('Alarm unavailable');
    }
    const wake = await super.arm(access);
    if (this.fault === 'rotate') await this.renew(2, 'new', this.pushNow());
    if (this.fault === 'deactivate') await this.env.WORKSPACES.getByName('1').deactivate();
    if (this.fault === 'opt-out during refresh') await this.env.WORKSPACES.getByName('1').changePush('off');
    if (this.fault === 'move opt-out') await this.env.WORKSPACES.getByName('1').changePush('move opt-out');
    if (this.fault === 'replan refresh') {
      const expiry = this.db.push_expiry.bind(this.db);
      this.db.push_expiry = () => { this.db.push_expiry = expiry; throw Error('Interrupted'); };
    }
    if (!access && this.fault === 'expire deletion requester') Date.now = () => this.faultTime;
    if (this.fault === 'expire on arm') {
      this.ctx.storage.sql.exec('UPDATE sessions SET last_used_at = ? WHERE id = ?', Date.now() - 90 * day, this.extra);
    }
    return wake;
  }
  async disarm() {
    await this.ctx.storage.put('repairAt', null);
    await this.ctx.storage.deleteAlarm();
  }
  failNameCopy() {
    this.failCopy(() => this.ctx.storage.sql.exec("SELECT name FROM workspaces WHERE address = 'bikes'").one().name);
  }
  failCopy(read) {
    const { storage } = this.ctx;
    const before = read();
    const transact = storage.transactionSync;
    storage.transactionSync = work => transact.call(storage, () => {
      const result = work();
      if (read() !== before) {
        storage.transactionSync = transact;
        throw new Error('Interrupted directory copy');
      }
      return result;
    });
  }
  async lateOpen(address) {
    const { id, incarnation: stamp, generation } = this.info(address);
    const key = { id, address, stamp, generation: generation + 1 };
    const message = JSON.stringify([key, { Advance: { closed: false } }]);
    const result = await this.ctx.blockConcurrencyWhile(() => this.sequence()(String(id), message));
    return Object.hasOwn(JSON.parse(result), 'Ok');
  }
  async remove(address) {
    const site = this.env.MOOT_URL;
    const message = { site, origin: site, op: 'workspace.delete', cookie: '__Host-moot_session=not-a-real-session-ana',
      content_type: 'application/json', body: JSON.stringify({ address }) };
    const [status, body] = JSON.parse(await this.request(JSON.stringify(message)));
    return [status, JSON.parse(body)];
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
          const reply = await this.sequence()(id, message);
          if (command.Reconcile) now = start + offsets.shift();
          return reply;
        }, start + 1_000_000));
        observe();
        return active;
      } finally { Date.now = original; }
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
    // Leave only the correction batch earlier than the directory fallback.
    this.expireRequests();
    this.ctx.storage.sql.exec('UPDATE address_buckets SET full_at = 1, charged_at = 0');
    this.ctx.storage.sql.exec(`WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i < 65)
      INSERT INTO rate_buckets SELECT 'token_destroys', 1000+i, ?, ? FROM n`, now + day + 100_000, now + day);
    return now;
  }
  async corrections() {
    const future = this.ctx.storage.sql.exec(`SELECT count(*) AS n FROM rate_buckets
      WHERE kind = 'token_destroys' AND owner > 1000 AND charged_at > ?`, Date.now()).one().n;
    return [future, this.probeWake, await this.ctx.storage.getAlarm(), await this.deliveryWake()];
  }
  seedExpiredAddress() {
    this.ctx.storage.sql.exec(`INSERT INTO address_buckets VALUES ('site', zeroblob(32), 1, 0)`);
  }
  async armExpiredAddress() {
    this.seedExpiredAddress();
    await this.armNow();
  }
  hasExpiredAddress() {
    return this.ctx.storage.sql.exec(`SELECT 1 FROM address_buckets WHERE kind = 'site' AND address = zeroblob(32)`).toArray().length === 1;
  }
  expireReports() { this.ctx.storage.sql.exec('UPDATE report_clock SET seen = seen - ?', day); }
  expireActions() { this.ctx.storage.sql.exec('UPDATE actions SET time = 0'); }
  async runRepair() {
    try {
      const { failed, purges } = await this.repair();
      return (await Promise.all(purges)).every(Boolean) && !failed;
    } catch { return false; }
  }
  allowances(prime) {
    const sql = this.ctx.storage.sql;
    const { id } = sql.exec('SELECT id FROM sessions WHERE account_id = 11').one();
    if (prime) {
      const now = Date.now();
      for (const [kind, debt] of [['session', 5000], ['session_destroys', 290000]]) {
        sql.exec('INSERT OR REPLACE INTO rate_buckets (kind, owner, full_at, charged_at) VALUES (?, ?, ?, ?)',
          kind, id, now + debt, now);
      }
    }
    return Object.fromEntries(sql.exec('SELECT kind, full_at FROM rate_buckets WHERE owner = ?', id).raw());
  }
  expireRequests() { this.ctx.storage.sql.exec('UPDATE rate_buckets SET full_at = 1, charged_at = 0'); }
  changeGeneration(address, step) {
    this.ctx.storage.sql.exec('UPDATE workspaces SET generation = generation + ? WHERE address = ?', step, address);
  }
  tries = 0;
  // Manual repair steps keep the production planner and durable alarms, but only the
  // dedicated alarm checks deliver a turn. Default back to manual even across a restart.
  async alarm() {
    this.tries++;
    if (this.synthetic) return;
    if (this.env.MANUAL_REPAIR && !this.ctx.storage.kv.get('deliver-repair')) {
      // Rearm due work after consuming the physical alarm. Unlike a real repair,
      // this turn does not drain cleanup, so keep its pending deadline.
      return turn(this.ctx, () => {
        const alarm = Date.now(), cleanup = this.ctx.storage.kv.get('cleanupAt');
        return this.streams.wakeAt(Infinity, { alarm, cleaned: cleanup > alarm ? cleanup : undefined });
      });
    }
    if (this.ctx.storage.kv.get('deliver-repair')) this.ctx.storage.kv.delete('deliver-repair');
    if (this.holdAlarm) {
      this.holdAlarm = false;
      await this.hold();
    }
    await super.alarm();
    this.deliveries++;
  }
  async repairBeforeCleanup() {
    const now = Date.now(), cleanup = now + 5000;
    await this.streams.wakeAt(Infinity, { arm: now, cleanup });
    return cleanup;
  }
  cleanupWake() { return this.ctx.storage.kv.get('cleanupAt'); }
  async legacyAlarm() {
    const { storage } = this.ctx;
    await storage.delete('repairAt');
    const earlier = Date.now() + 10_000;
    await storage.setAlarm(earlier);
    await this.arm();
    const kept = await storage.getAlarm() === earlier && await storage.get('repairAt') === earlier;
    const clock = Date.now;
    // A heartbeat, then an access deadline, both before the old directory repair.
    const expires = earlier - 2000, heartbeat = expires - 2000;
    this.keepHandle('old', expires);
    await this.streams.wakeAt(heartbeat, { access: expires });
    const deliver = async at => {
      if (await storage.getAlarm() !== at) throw new Error('Lost earlier alarm');
      await storage.deleteAlarm();
      Date.now = () => at;
      try { await super.alarm(); } finally { Date.now = clock; }
    };
    for (const at of [heartbeat, expires]) {
      await deliver(at);
      if (this.info('harbour').ready || await storage.get('repairAt') !== earlier) throw new Error('Early repair');
      const kept = storage.sql.exec("SELECT 1 FROM old_handles WHERE handle = 'old'").toArray().length;
      if (kept !== Number(at < expires)) throw new Error('Wrong access deadline');
    }
    await deliver(earlier);
    const repaired = this.info('harbour').ready === 1;
    await storage.delete('repairAt');
    await storage.deleteAlarm();
    await this.streams.wakeAt(earlier);
    await this.arm();
    return [kept, repaired, await storage.getAlarm() === earlier && await storage.get('repairAt') > earlier];
  }
  async wakeAt() { return this.ctx.storage.getAlarm(); }
  async accessTurn(at, action, fault) {
    const storage = this.ctx.storage;
    const now = Date.now;
    try {
      Date.now = () => at;
      if (action === 'alarm' || action === 'delivery') {
        // Delivery consumes the old wake before the handler runs.
        await storage.deleteAlarm();
        if (fault) this.failCommit(fault);
        if (action === 'delivery') return await super.alarm();
        return await this.runRepair();
      }
      const site = this.env.MOOT_URL;
      const message = { site, origin: site, op: action, address: '192.0.2.9',
        content_type: 'application/json', body: action === 'auth.use_link' ? '{"token":"wrong"}' : '{}' };
      if (action === 'account.list_tokens') message.authorization = 'Bearer moot_server_not-a-real-token';
      const [status, reply] = JSON.parse(await this.request(JSON.stringify(message)));
      return [status, JSON.parse(reply).error?.retry_after ?? null];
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
  linkDebt() { return this.ctx.storage.sql.exec('SELECT full_at, charged_at FROM link_limits').raw().toArray(); }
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
  async armNow() {
    await this.ctx.storage.put('repairAt', 0);
    this.ctx.storage.kv.put('deliver-repair', true);
    await this.ctx.storage.setAlarm(Date.now());
  }
  async armAt(at) { await this.ctx.storage.setAlarm(at); }
  async alarmTime() { return this.ctx.storage.getAlarm(); }
  async accessWake() { return await this.ctx.storage.get('accessAt') ?? null; }
  async repairWake() { return await this.ctx.storage.get('repairAt') ?? null; }
  async armed() { return await this.ctx.storage.getAlarm() !== null; }
  forget(id) { this.ctx.storage.sql.exec('DELETE FROM sessions WHERE account_id = ?', id); }
}

export class CheckWorkspace extends Workspace {
  async hookCommand(message) {
    return (await this.receive(message, Date.now() + 2000, this.order() + 1)).reply;
  }
  lastWebhookInput() { return this.webhookInput; }
  usedToken(name) { return this.ctx.storage.sql.exec('SELECT last_used_at FROM tokens WHERE name = ?', name).one().last_used_at; }
  async seedMcpMember() {
    const now = Date.now();
    this.ctx.storage.sql.exec(`INSERT INTO tokens (user_id, hash, name, may, manage_until, created_by, created_at)
      VALUES (2, ?, 'member', 'manage', ?, 2, ?)`, await hash('moot_not-a-real-member'), now + day, now);
  }
  // Replace Fetch with an in-process receiver for the alarm and fault checks.
  posts = [];
  sendWebhook = async (post, signal) => {
    this.posts.push(post);
    if (this.answer === 'hold all' || (this.answer === 'hold' && this.posts.length === 1)) {
      signal.addEventListener('abort', () => { this.aborted = true; });
      return this.held ??= new Promise(resolve => { this.releaseHook = resolve; });
    }
    if (this.answer === 'throw') throw Error('private receiver details');
    return typeof this.answer === 'number' ? this.answer : 204;
  };
  async seedHooks(id, now, count = 1, latest = now) {
    const storage = this.ctx.storage;
    this.db ??= open(storage, 'workspace');
    if (!this.db.webhook_step('create')) throw Error('Fixture failed');
    const sql = storage.sql;
    sql.exec("UPDATE workspace SET incarnation = 'test', server_id = ?, address = ?", id, `team-${id}`);
    // A private tail must not keep an otherwise caught-up object awake.
    sql.exec(`INSERT INTO events (seq, at, type, user_id, payload)
              SELECT 7, at, type, user_id, payload FROM events WHERE seq = 2`);
    sql.exec('UPDATE events SET at = CASE WHEN seq < 6 THEN ? ELSE ? END', now, latest);
    for (let n = 1; n < count; n++) {
      sql.exec(`INSERT INTO webhooks (kind, name, url, secret, cursor_seq, created_by, created_at)
                SELECT kind, name, url, secret, cursor_seq, created_by, created_at FROM webhooks WHERE id = 2`);
    }
    await this.env.SERVER.getByName('server').hookDirectory(id);
  }
  lost = [];
  eventsLost = (key, rows) => {
    this.lost.push(...rows);
    // Never await Server under the Workspace gate. Failed diagnostics cannot replay expiry.
    const record = async () => this.env.SERVER.getByName('server').recordLost(JSON.stringify(key), JSON.stringify(rows));
    this.ctx.waitUntil(record().catch(() => {}));
  };
  async eventState() {
    const storage = this.ctx.storage;
    const { first, last, count } = storage.sql.exec('SELECT min(seq) AS first, max(seq) AS last, count(*) AS count FROM events').one();
    return { first, last, count, lost: this.lost, alarm: await storage.getAlarm(), read: this.read };
  }
  expiryCase(change, at, size = 300, publicAt = null) {
    const storage = this.ctx.storage, sql = storage.sql;
    switch (change) {
      case 'private tail':
        // 128 expired private events followed by a retained stream in the same private channel.
        sql.exec(`WITH RECURSIVE n(i) AS (VALUES(8) UNION ALL SELECT i+1 FROM n WHERE i < ?)
          INSERT INTO events (seq, at, type, channel_id, payload)
          SELECT i, CASE WHEN i <= 128 THEN e.at ELSE ? END, e.type, e.channel_id, e.payload
          FROM n JOIN events e ON e.seq = CASE WHEN i = ? THEN 6 ELSE 3 END`, size, at, publicAt);
        sql.exec(`UPDATE events SET (type, channel_id, user_id, payload) =
          (SELECT type, channel_id, user_id, payload FROM events WHERE seq = 3) WHERE seq <= 7`);
        sql.exec("DELETE FROM webhooks WHERE kind = 'incoming'");
        sql.exec('UPDATE webhooks SET cursor_seq = 0');
        break;
      case 'later retry': return void sql.exec(`UPDATE webhooks SET missed = 1, tries = 1, retry_stage = 1,
        retry_seq = 513, failed_at = ? WHERE id = 2`, at);
      case 'earlier retry': return void sql.exec(`UPDATE webhooks SET cursor_seq = 512, tries = 1, retry_stage = 1,
        retry_seq = 513, failed_at = ? WHERE id = 3`, at);
      case 'hole': return void sql.exec('DELETE FROM events WHERE seq = ?', at);
      case 'interrupt scan': {
        const plan = this.db.webhook_plan.bind(this.db);
        this.db.webhook_plan = (...args) => {
          this.db.webhook_plan = plan;
          plan(...args);
          throw Error('interrupted after scanning');
        };
        break;
      }
      case 'backlog':
        // Every fourth event is public. The others are private, direct or for one user.
        sql.exec(`WITH RECURSIVE n(i) AS (VALUES(8) UNION ALL SELECT i+1 FROM n WHERE i < ?)
          INSERT INTO events (seq, at, type, channel_id, user_id, payload)
          SELECT i, e.at, e.type, e.channel_id, e.user_id, e.payload FROM n JOIN events e ON e.seq = 5 - i % 4`, size);
        sql.exec(`UPDATE webhooks SET cursor_seq = CASE id WHEN 2 THEN 1 WHEN 3 THEN 5 WHEN 4 THEN 128 ELSE 299 END
          WHERE kind = 'outgoing'`);
        sql.exec(`UPDATE webhooks SET tries = 2, retry_stage = 2, retry_seq = CASE id WHEN 2 THEN 5 ELSE 132 END,
          failed_at = ? WHERE id IN (2,4)`, at);
        break;
      case 'measure': {
        this.db?.free();
        const exec = (...args) => {
          const cursor = sql.exec(...args);
          const rows = Array.from(cursor.raw());
          this.read += cursor.rowsRead;
          return { raw: () => rows };
        };
        this.db = open({ transactionSync: work => storage.transactionSync(work), sql: { exec } }, 'workspace');
        this.read = 0;
        break;
      }
      case 'younger': return void sql.exec('UPDATE events SET at = ? WHERE seq = 5', at);
      case 'gap': return void sql.exec('DELETE FROM events WHERE seq < 5');
      case 'no hooks': return void sql.exec('DELETE FROM webhooks');
      case 'rollback': return void sql.exec(`CREATE TRIGGER refuse BEFORE DELETE ON events
        WHEN OLD.seq = 4 BEGIN SELECT RAISE(ABORT, 'interrupted expiry'); END`);
      case 'interrupt': {
        const expiry = this.db.event_expiry.bind(this.db);
        this.db.event_expiry = () => {
          if (at-- > 0) return expiry();
          this.db.event_expiry = expiry;
          throw Error('interrupted scheduling');
        };
        break;
      }
      case 'old key': {
        const key = { id: at, address: `team-${at}`, generation: 0, stamp: 'test' };
        try { this.db.expire_events(JSON.stringify(key), BigInt(this.testTime)); } catch { return false; }
        return true;
      }
      case 'reset': {
        try { this.db.replay(at); } catch (error) { return error.message === 'Reset'; }
        return false;
      }
    }
  }
  browsers({ users, count, host, p256dh, auth }) {
    const sql = this.ctx.storage.sql;
    const workspace = sql.exec('SELECT server_id FROM workspace').one().server_id;
    for (let user = 2; user <= users + 1; user++) {
      sql.exec(`INSERT OR IGNORE INTO users (id, kind, account, handle, name, created_at)
                VALUES (?, 'human', ?, ?, 'Reader', 1)`, user, new Uint8Array(16).fill(10 + user).buffer, `reader${user}`);
      sql.exec('INSERT OR IGNORE INTO members (user_id, channel_id, joined_at) VALUES (?, 1, 1)', user);
      for (let browser = 1; browser <= count; browser++) {
        sql.exec(`INSERT INTO push_subscriptions(user_id, session_id, endpoint, p256dh, auth, created_at)
                  VALUES (?, ?, ?, ?, ?, 1)`, user, user, `https://${host}/${workspace}/${user}/${browser}`, p256dh, auth);
      }
    }
  }
  // Measure only the SQL values passed to Wasm, not the contents of any browser's row.
  measurePushReads() {
    const storage = this.ctx.storage;
    const exec = (...args) => {
      const rows = Array.from(storage.sql.exec(...args).raw());
      if (/^SELECT (?:p\.)?id, [\s\S]*endpoint[\s\S]*FROM push_subscriptions/i.test(args[0])) this.diagnosticRows += rows.length;
      this.maxRows = Math.max(this.maxRows, rows.length);
      for (const row of rows) for (const value of row) {
        if (typeof value === 'string') this.maxText = Math.max(this.maxText, value.length);
      }
      return { raw: () => rows };
    };
    this.db?.free();
    this.db = open({ transactionSync: work => storage.transactionSync(work), sql: { exec } }, 'workspace');
    this.diagnosticRows = this.maxRows = this.maxText = 0;
  }
  pushDiagnosticRows() { return this.diagnosticRows; }
  pushReadSizes() { return [this.maxRows, this.maxText]; }
  pushRows() {
    const sql = this.ctx.storage.sql;
    const rows = sql.exec('SELECT * FROM push_queue ORDER BY id').toArray();
    return JSON.stringify({ rows, messages: sql.exec('SELECT count(*) AS n FROM messages').one().n,
      events: sql.exec("SELECT count(*) AS n FROM events WHERE type = 'message.created'").one().n,
      browsers: sql.exec('SELECT count(*) AS n FROM push_subscriptions').one().n });
  }
  // Reopen a populated Workspace at the original identity stamp, without any alarm hints.
  async beforeExpiry(at) {
    const storage = this.ctx.storage;
    await storage.deleteAlarm();
    storage.kv.delete('webhooks');
    storage.kv.delete('deadlines');
    storage.transactionSync(() => {
      storage.sql.exec('UPDATE events SET at = ?', at);
      storage.sql.exec(`
        DROP TRIGGER push_insert; DROP TRIGGER push_change; DROP TRIGGER push_remove; DROP TRIGGER push_cancel;
        DROP TABLE push_queue; DROP TABLE push_browsers; DROP TRIGGER webhook_retry_reset;
        ALTER TABLE webhooks DROP COLUMN retry_seq; ALTER TABLE webhooks DROP COLUMN retry_stage;
        UPDATE moot_schema SET version = version - 2;`);
    });
    await storage.sync();
  }
  oldSubscriptions(size) {
    this.ctx.storage.sql.exec(`INSERT INTO users (id,kind,account,handle,name,created_at) VALUES (2,'human',zeroblob(16),'reader','Reader',1)`);
    this.ctx.storage.sql.exec(`WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i < ?)
      INSERT INTO push_subscriptions(user_id, session_id, endpoint, p256dh, auth, created_at, off)
      SELECT 2, CASE WHEN i <= 65 THEN 100 ELSE i + 100 END, 'https://fcm.googleapis.com/'||i,
             'not-a-key', 'not-an-auth-secret', 1, i % 2 FROM n`, size);
  }
  subscriptions() {
    return Array.from(this.ctx.storage.sql.exec('SELECT user_id, session_id, off, endpoint FROM push_subscriptions ORDER BY id').raw());
  }
  changePush(what) {
    const sql = this.ctx.storage.sql;
    switch (what) {
      case 'move opt-out': return void sql.exec(`UPDATE push_subscriptions SET session_id =
        (SELECT session_id FROM push_subscriptions WHERE NOT off LIMIT 1) WHERE off`);
      case 'rollback refresh': return void sql.exec(`CREATE TRIGGER refuse AFTER INSERT ON push_subscriptions
        BEGIN SELECT RAISE(ABORT, 'after subscription insert'); END`);
      case 'rollback expiry': return void sql.exec(`CREATE TRIGGER refuse AFTER DELETE ON push_subscriptions
        BEGIN SELECT RAISE(ABORT, 'after subscription delete'); END`);
      case 'rollback': return void sql.exec(`CREATE TRIGGER refuse BEFORE INSERT ON events
        BEGIN SELECT RAISE(ABORT, 'after notification insert'); END`);
      case 'allow': return void sql.exec('DROP TRIGGER refuse');
      case 'mute': return void sql.exec("UPDATE members SET notify = 'none' WHERE user_id = 2");
      case 'unmute': return void sql.exec('UPDATE members SET notify = NULL WHERE user_id = 2');
      case 'same endpoint': return void sql.exec("UPDATE push_subscriptions SET endpoint = 'https://fcm.googleapis.com/1/2/1'");
      case 'replace': return void sql.exec("UPDATE push_subscriptions SET endpoint = endpoint || '/fresh'");
      case 'off': return void sql.exec('UPDATE push_subscriptions SET off = TRUE');
      case 'renew': return void sql.exec('UPDATE push_subscriptions SET off = FALSE');
      case 'other session': return void sql.exec('UPDATE push_subscriptions SET session_id = 1');
      case 'delete': return void sql.exec("UPDATE messages SET deleted_at = 1, text = ''");
      case 'broken': return void sql.exec("UPDATE push_subscriptions SET auth = 'broken'");
    }
  }
  async seedPushes() {
    const sql = this.ctx.storage.sql;
    sql.exec(`INSERT INTO tokens (user_id, hash, name, may, created_by, created_at) VALUES (1, ?, 'push', 'write', 1, ?)`,
      await hash('moot_not-a-real-writer'), Date.now());
    for (const [user, device] of [[1, 'phone'], [1, 'desk'], [2, 'tablet'], [2, 'laptop']]) {
      sql.exec(`INSERT INTO push_subscriptions (user_id, session_id, endpoint, p256dh, auth, created_at)
                VALUES (?, ?, ?, 'not-a-key', 'not-an-auth-secret', ?)`, user, user, `https://push.example/${device}`, Date.now());
    }
  }
  pushes() {
    return Array.from(this.ctx.storage.sql.exec('SELECT id, user_id, off FROM push_subscriptions ORDER BY id').raw());
  }
  breakPushKey() { this.ctx.storage.sql.exec('UPDATE workspace SET push_key = zeroblob(32)'); }

  // Use an initialized Workspace with an owner, a member and the owner's private channel.
  async seedWebhookOperations(now) {
    this.testTime = now;
    const sql = this.ctx.storage.sql;
    const at = Date.now();
    for (const name of ['temporary', 'manage', 'unused']) {
      sql.exec(`INSERT INTO tokens (user_id, hash, name, may, manage_until, created_by, created_at)
                VALUES (1, ?, ?, 'manage', ?, 1, ?)`, await hash(`moot_not-a-real-${name}`), name, at + day, at);
    }
    sql.exec(`INSERT INTO users (kind, handle, name, created_at) VALUES ('bot', 'alerts', 'Alerts', ?)`, at);
    sql.exec(`INSERT INTO channels (kind, dm_key, created_by, created_at) VALUES ('dm', '1-3', 1, ?)`, at);
    sql.exec('INSERT INTO members (user_id, channel_id, joined_at) VALUES (3, 2, ?), (3, 3, ?), (1, 3, ?)', at, at, at);
    sql.exec(`INSERT INTO messages (channel_id, user_id, text, created_at) VALUES (2, 3, 'Earlier post', ?)`, at);
    sql.exec(`INSERT INTO webhooks (kind, name, channel_id, user_id, hash, created_by, created_at)
              VALUES ('incoming', 'Alerts', 2, 3, ?, 1, ?)`, await hash('not-a-real-incoming-secret'), at);
    // The last two events are the public join and a private read update.
    this.seedReader(1, sql.exec('SELECT max(seq) - 2 AS cursor FROM events').one().cursor);
  }
  async seedIncoming(now) {
    await this.seed();
    await this.seedWebhookOperations(now);
    const sql = this.ctx.storage.sql;
    sql.exec('INSERT INTO members (user_id, channel_id, joined_at) VALUES (3, 1, ?)', now);
    sql.exec('UPDATE webhooks SET channel_id = 1 WHERE id = 1');
    sql.exec('UPDATE webhooks SET cursor_seq = (SELECT max(seq) FROM events) WHERE id = 2');
    sql.exec("INSERT INTO users (kind, handle, name, created_at) VALUES ('bot', 'builder', 'Builder', ?)", now);
    sql.exec('INSERT INTO members (user_id, channel_id, joined_at) VALUES (4, 2, ?)', now);
    sql.exec(`INSERT INTO webhooks (kind, name, channel_id, user_id, hash, created_by, created_at)
              VALUES ('incoming', 'Builder', 2, 4, ?, 1, ?)`, await hash('not-a-real-second-secret'), now);
  }
  incomingState() {
    const sql = this.ctx.storage.sql;
    const rows = statement => sql.exec(statement).toArray();
    return JSON.stringify({
      hooks: rows("SELECT id, arrived_at, failed_at, reason, tries FROM webhooks WHERE kind = 'incoming' ORDER BY id"),
      charges: rows('SELECT kind, owner, full_at, charged_at FROM rate_buckets ORDER BY kind, owner'),
      messages: rows('SELECT id, user_id, channel_id, text, nonce FROM messages WHERE id > 1 ORDER BY id'),
      mentions: rows('SELECT * FROM mentions ORDER BY user_id, message_id'),
      events: rows("SELECT channel_id, message_id, payload FROM events WHERE type = 'message.created' ORDER BY seq"),
      queued: rows('SELECT * FROM push_queue ORDER BY id'),
    });
  }
  changeIncoming(change) {
    const sql = this.ctx.storage.sql;
    switch (change) {
      case 'deactivate': return void sql.exec('UPDATE users SET deactivated_at = 1 WHERE id = 3');
      case 'owner out': return void sql.exec('UPDATE users SET deactivated_at = 1 WHERE id = 1');
      case 'restore': return void sql.exec("UPDATE users SET deactivated_at = NULL, role = CASE id WHEN 1 THEN 'owner' ELSE role END");
      case 'archive': return void sql.exec('UPDATE channels SET archived_at = 1 WHERE id = 2');
      case 'leave': return void sql.exec('DELETE FROM members WHERE user_id = 4 AND channel_id = 2');
      case 'delete': return void sql.exec('DELETE FROM webhooks WHERE id = 3');
      case 'refuse note': return void sql.exec(`CREATE TRIGGER refuse BEFORE UPDATE OF arrived_at ON webhooks
        BEGIN SELECT RAISE(ABORT, 'private statistics failure'); END`);
      case 'replan': {
        const plan = this.db.webhook_plan.bind(this.db);
        this.db.webhook_plan = () => { this.db.webhook_plan = plan; throw Error('private replan failure'); };
        break;
      }
    }
  }
  seedReader(creator, cursor = 0) {
    this.ctx.storage.sql.exec(`INSERT INTO webhooks (kind, name, url, secret, cursor_seq, created_by, created_at)
      VALUES ('outgoing', 'Reader', 'https://hooks.example:8443/not-a-real-path?key=not-a-real-query',
        'whsec_not/a/real/key/not/a/real/key/not/a/real/00=', ?, ?, ?)`, cursor, creator, Date.now());
  }
  async webhookWarning(tries, arrivals) {
    const sql = this.ctx.storage.sql;
    sql.exec('UPDATE webhooks SET tries = ? WHERE id = 1', tries);
    if (arrivals == null) return this.webhookCounts('not-a-real-count');
    const owner = [...new Uint8Array(await hash(sql.exec('SELECT incarnation FROM workspace').one().incarnation))];
    const newest = Math.floor(Date.now() / 60_000), each = Array(60).fill(0);
    each[newest % 60] = arrivals;
    this.webhookCounts(JSON.stringify({ owner, hooks: { 1: { newest, each } } }));
  }
  savedCounts() { return this.ctx.storage.kv.get('webhook-counts'); }
  hookTotals() { return this.ctx.storage.kv.get('webhook-totals'); }
  holdHookReport() { this.reportWebhook = report => { this.heldReport = report; }; }
  heldHookReport() { return this.heldReport; }
  primeHookArrivals(id, total) {
    const saved = JSON.parse(this.savedCounts());
    const bin = saved.hooks[id];
    bin.each.fill(0);
    bin.each[bin.newest % 60] = total;
    this.webhookCounts(JSON.stringify(saved));
  }
  staleCounts(preserve = false) {
    // Missed removals filled the allotted space. None belongs to the current reader.
    const { owner, hooks } = JSON.parse(this.savedCounts());
    const [old] = Object.values(hooks);
    const stale = preserve ? hooks : {};
    for (let i = Object.keys(stale).length; i < 50; i++) stale[100 + i] = old;
    this.webhookCounts(JSON.stringify({ owner, hooks: stale }));
  }
  webhookEffects() {
    const sql = this.ctx.storage.sql;
    const actions = sql.exec(`SELECT by_id, key, token_id, asked_by, "on", target_id, channel_id
      FROM actions WHERE op = 'webhook.delete' ORDER BY seq`).toArray();
    const events = sql.exec(`SELECT channel_id, user_id, payload FROM events WHERE type = 'user.deactivated'`).toArray();
    const bot = sql.exec(`SELECT deactivated_at, (SELECT count(*) FROM messages WHERE user_id = 3 AND deleted_at IS NULL) AS posts
      FROM users WHERE id = 3`).one();
    const channels = sql.exec('SELECT channel_id FROM members WHERE user_id = 3 ORDER BY channel_id').toArray();
    return JSON.stringify({ actions, events, bot, channels });
  }
  async runHooks(now, answer, interrupt) {
    this.testTime = now;
    this.answer = answer;
    this.held = undefined;
    this.posts = [];
    const counts = this.webhookCounts;
    if (interrupt === 'counts') {
      this.webhookCounts = value => {
        if (value !== undefined) throw Error('private counters failure');
        return counts();
      };
    } else if (interrupt) {
      const finish = this.db.finish_webhook.bind(this.db);
      this.db.finish_webhook = (...args) => {
        if (interrupt === 'after') finish(...args);
        throw Error('lost outcome');
      };
    }
    // Manual clock turns wait for their own batch. Real alarms use the production follow-up path.
    this.trackAttempts = attempts => Promise.all(attempts);
    try { await this.alarm(); } catch { return false; } finally { this.webhookCounts = counts; }
    return this.posts;
  }
  async hookState() {
    const storage = this.ctx.storage;
    const hooks = storage.sql.exec(`SELECT id, cursor_seq, tries, failed_at, arrived_at, reason, missed, retry_seq, retry_stage
      FROM webhooks WHERE kind = 'outgoing' ORDER BY id`).toArray();
    const { expiry } = storage.sql.exec(`SELECT (SELECT at FROM events WHERE seq < (SELECT max(seq) FROM events)
      ORDER BY seq LIMIT 1) + ? AS expiry`, 30 * day).one();
    return { hooks, expiry, alarm: await this.transferWake(), hints: storage.kv.get('webhooks'), deadlines: storage.kv.get('deadlines'),
      posted: this.posts.length, aborted: this.aborted };
  }
  storedHookDestination(url) {
    this.ctx.storage.sql.exec('UPDATE webhooks SET url = ? WHERE id = 2', url);
  }
  changeHook(change) {
    const sql = this.ctx.storage.sql;
    switch (change) {
      case 'url': return void sql.exec("UPDATE webhooks SET url = 'https://other.example/' WHERE id = 2");
      case 'key': return void sql.exec("UPDATE webhooks SET secret = 'broken' WHERE id = 2");
      case 'delete': return void sql.exec('DELETE FROM webhooks WHERE id = 2');
      case 'cursor': return void sql.exec('UPDATE webhooks SET cursor_seq = 5, missed = 1 WHERE id = 2');
      case 'one event': return void sql.exec(`DELETE FROM events WHERE seq <> 6;
        UPDATE webhooks SET cursor_seq = 5 WHERE kind = 'outgoing'`);
      case 'reset': return void sql.exec('UPDATE webhooks SET cursor_seq = 99 WHERE id = 2');
      case 'append': return void sql.exec(`INSERT INTO events(seq, at, type, payload)
        SELECT 8, at, type, payload FROM events WHERE seq = 6`);
      case 'demote': return void sql.exec("UPDATE users SET role = 'member' WHERE id = 1");
      case 'purge': return void sql.exec('UPDATE workspace SET purging = 1');
      case 'promote member': return void sql.exec("UPDATE users SET role = 'admin' WHERE id = 2");
      case 'demote member': return void sql.exec("UPDATE users SET role = 'member' WHERE id = 2");
      case 'expire token': return void sql.exec("UPDATE tokens SET manage_until = 0 WHERE name = 'temporary'");
      case 'revoke token': return void sql.exec("DELETE FROM tokens WHERE name = 'temporary'");
      case 'refuse action':
        return void sql.exec(`CREATE TRIGGER refuse BEFORE INSERT ON actions
          BEGIN SELECT RAISE(ABORT, 'private action failure'); END`);
      case 'allow write': return void sql.exec('DROP TRIGGER refuse');
      case 'refuse pass-over':
        return void sql.exec(`CREATE TRIGGER refuse BEFORE UPDATE OF cursor_seq ON webhooks
          BEGIN SELECT RAISE(ABORT, 'interrupted pass-over'); END`);
      case 'forget hints': return this.ctx.storage.kv.delete('webhooks');
      case 'disable': this.sendWebhook = undefined; break;
    }
  }
  alarmFault(change) {
    this.guardWrites = 0;
    this.alarmChange = change;
  }
  renewInvite() { this.ctx.storage.sql.exec('UPDATE invites SET expires_at = ?', Date.now() + day); }
  alarmWriteCount() { return this.guardWrites; }
  heldHooks() { return Array.from(this.sending, ([id, controller]) => [id, controller.signal.aborted]); }
  holdFirst() { this.answer = 'hold'; }
  setNow(now) { this.testTime = now; }
  repeatAlarm() { return this.alarm(); }
  resumeHook(now, answer) { this.testTime = now; this.releaseHook(answer); }
  armHooks(at) { return this.ctx.storage.setAlarm(at ?? Date.now()); }

  watchAlarms(fail, jump = 0) {
    if (!this.watch) this.alarmWrites = 0;
    this.watch = { fail, jump };
  }
  timingClock(received, admitted, terminalWait) {
    this.times = [received, admitted];
    this.terminalWait = terminalWait;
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
        const next = this.db.workspace_expiry(BigInt(Date.now()), false);
        if (next != null) await storage.setAlarm(next);
      }
      return result;
    });
  }
  deliveries = 0;
  async alarm() {
    this.tries++;
    try { await super.alarm(); }
    catch (error) { if (!this.cleanupFault) throw error; }
    this.deliveries++;
  }
  async armNow() {
    const storage = this.ctx.storage;
    if (this.state() != null) storage.kv.put('deadlines', { ...storage.kv.get('deadlines'), expiry: 0 });
    await storage.setAlarm(Date.now());
  }
  async clearWake() { await this.forgetWake(); }
  async cleanupState() {
    const storage = this.ctx.storage;
    const [row] = this.state() == null ? [] : storage.sql.exec(`SELECT closed,
      (SELECT count(*) FROM actions) AS actions,
      (SELECT min(time) FROM actions INDEXED BY actions_time) AS oldest,
      (SELECT count(*) FROM rate_buckets) AS buckets,
      (SELECT min(full_at) FROM rate_buckets INDEXED BY rate_buckets_full) AS full,
      (SELECT count(*) FROM rate_buckets WHERE charged_at IS NULL) AS legacy
      FROM workspace`).toArray();
    return JSON.stringify({ ...row, wake: await this.expiryWake(), deliveries: this.deliveries });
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
    this.cleanupFault = fault;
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
  async seedActions() {
    const sql = this.ctx.storage.sql, now = Date.now();
    sql.exec(`INSERT INTO tokens (user_id, hash, name, may, created_by, created_at, manage_until)
      VALUES (1, ?, 'moderator', 'manage', 1, ?, ?)`, await hash('moot_not-a-real-manager'), now, now + day);
    // Same millisecond, different sequence numbers.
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
  async expirySeed(at) {
    const { sql } = this.ctx.storage;
    await this.seed();
    const end = at - 30 * day, used = at - 90 * day;
    sql.exec('UPDATE invites SET expires_at = ?', end);
    sql.exec(`INSERT INTO invites (hash, created_by, created_at, expires_at, uses, revoked_at) VALUES
      (x'01', 1, 0, ?, 0, ?), (x'02', 1, 0, ?, 1, NULL), (x'03', 1, 0, ?, 0, ?)`,
      at, end, end + 1, at, end + 1);
    sql.exec('UPDATE tokens SET created_at = ?', used);
    sql.exec(`INSERT INTO tokens (user_id, name, hash, may, created_by, created_at, last_used_at) VALUES
      (1, 'used', x'01', 'read', 1, 0, ?), (1, 'recent', x'02', 'read', 1, 0, ?)`, used, used + 1);
    sql.exec("INSERT INTO users (kind, handle, name, created_at) VALUES ('bot', 'helper', 'Helper', 0)");
    sql.exec(`INSERT INTO tokens (user_id, hash, name, may, created_by, created_at)
      WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<3000)
      SELECT 2, CAST('bot-' || i AS BLOB), 'bot', 'write', 1, 0 FROM n`);
    return sql.exec('SELECT count(*) AS n FROM tokens WHERE human = 1').one().n;
  }
  expiryBacklog(at, count = 130) {
    const { sql } = this.ctx.storage;
    sql.exec(`INSERT INTO tokens (user_id, hash, name, may, created_by, created_at)
      WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<?)
      SELECT 1, CAST('person-' || i AS BLOB), 'old', 'read', 1, ? FROM n`, count, at - 90 * day);
    sql.exec(`INSERT INTO invites (hash, created_by, created_at, expires_at)
      WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<?)
      SELECT CAST('link-' || i AS BLOB), 1, 0, ? FROM n`, count, at - 30 * day);
  }
  async expiryState() {
    const { sql } = this.ctx.storage;
    return { ...sql.exec(`SELECT (SELECT count(*) FROM invites) AS links,
      (SELECT count(*) FROM tokens WHERE user_id = 1) AS people,
      (SELECT count(*) FROM tokens WHERE user_id = 2) AS bots,
      (SELECT count(*) FROM tokens WHERE user_id = 2 AND human = 1) AS damaged`).one(),
      alarm: await this.transferWake(), reads: this.reads };
  }
  measureExpiry() {
    const storage = this.ctx.storage;
    this.db?.free();
    const exec = (...args) => {
      const cursor = storage.sql.exec(...args);
      const rows = Array.from(cursor.raw());
      this.reads += cursor.rowsRead;
      return { raw: () => rows };
    };
    this.db = open({ transactionSync: work => storage.transactionSync(work), sql: { exec } }, 'workspace');
    this.reads = 0;
  }
  failExpiry(fail) {
    const { sql } = this.ctx.storage;
    if (fail) {
      sql.exec('UPDATE tokens SET created_at = 0 WHERE id = 1');
      sql.exec('UPDATE tokens SET human = 1 WHERE id = 4'); // a damaged hint must not retire a bot
      sql.exec("CREATE TRIGGER stop_expiry BEFORE DELETE ON tokens BEGIN SELECT RAISE(ABORT, 'interrupted'); END");
    } else sql.exec('DROP TRIGGER stop_expiry');
  }
  async lateExpiry() { await this.alarm(); }
  failAlarm(fail) {
    const storage = this.ctx.storage;
    if (fail) {
      this.transaction = storage.transaction.bind(storage);
      this.attempts = 0;
      storage.transaction = work => this.transaction(tx => {
        const set = tx.setAlarm.bind(tx);
        tx.setAlarm = async at => {
          this.attempts++;
          if (fail === 'after') await set(at);
          throw new Error('Alarm unavailable');
        };
        return work(tx);
      });
    } else storage.transaction = this.transaction;
    return this.attempts;
  }
  expiryOf(id) {
    return this.ctx.storage.sql.exec('SELECT coalesce(revoked_at, expires_at) AS ended FROM invites WHERE id = ?', id).one().ended + 30 * day;
  }
  alarmWrites = 0;
  limit(what) { limit(this.ctx.storage, what); }
  // No request comes between the storage calls, so the alarm finds the limit already there.
  async failAlarms() {
    this.ctx.storage.kv.put('deadlines', { ...this.ctx.storage.kv.get('deadlines'), expiry: Date.now() });
    await this.ctx.storage.setAlarm(Date.now());
    this.tries = 0;
    this.limit('quota');
  }
  alarmTries() { return this.tries; }
  alarmTime() { return this.ctx.storage.getAlarm(); }
  giveUpAlarm() { this.tries = 0; return this.ctx.storage.deleteAlarm(); }
  constructor(ctx, env) {
    if (env.TEST_LIMITS) limit(ctx.storage, ctx.storage.kv.get('check-limit'), false);
    const bucket = env.FILES;
    super(ctx, { ...env, FILES: {
      get: (...args) => bucket.get(...args), list: (...args) => bucket.list(...args),
      delete: async keys => {
        if (this.fault === 'hold delete') {
          this.fault = null;
          this.waiting = Promise.withResolvers();
          await this.waiting.promise;
        }
        if (this.fault === 'delete') throw new Error('Storage unavailable');
        await bucket.delete(keys);
        if (this.fault === 'lost delete') throw new Error('Lost reply');
      },
    } });
    this.now = () => this.testTime ?? Date.now();
    const storage = ctx.storage;
    const transaction = storage.transactionSync.bind(storage);
    const alarmTransaction = storage.transaction.bind(storage);
    storage.transaction = work => alarmTransaction(async tx => {
      if (this.fault === 'first guard') {
        this.fault = null;
        await new Promise(resolve => setTimeout(resolve, 2100));
      }
      const set = tx.setAlarm.bind(tx), put = tx.put.bind(tx);
      let changed = false;
      tx.put = async (name, value) => {
        if (name === 'deadlines' && !changed && this.fileTurn) this.fileAlarm();
        if (name === 'deadlines' && (value.guard != null || this.bootstrap) && this.alarmChange) {
          this.guardWrites++;
          if (this.alarmChange === 'fail') throw Error('Alarm unavailable');
          const change = this.alarmChange;
          if (change === 'stale hook') this.generation(100);
          if (change === 'end hook') this.changeIncoming('deactivate');
          if (change === 'end invite') storage.sql.exec('UPDATE invites SET expires_at = 1');
          if (change === 'expire') this.changeHook('expire token');
          if (change === 'unused') storage.sql.exec("UPDATE tokens SET created_at = 1 WHERE name = 'unused'");
        }
        await put(name, value);
      };
      tx.setAlarm = async at => {
        changed = true;
        this.alarmWrites++;
        if (this.watch?.fail) throw new Error('Alarm unavailable');
        if (this.fileTurn) this.fileAlarm();
        await set(at);
        if (this.watch?.jump && this.wall) {
          const finish = this.wall() + Math.max(0, this.watch.jump);
          Date.now = () => finish;
        }
        if (this.fault === 'slow alarm') this.admission += 2000;
      };
      return work(tx);
    }).then(result => {
      if (this.fault === 'late prearm') this.admission += 2000;
      return result;
    });
    storage.transactionSync = work => transaction(() => {
      const changes = () => storage.sql.exec("SELECT count(*) AS n FROM actions WHERE op = 'user.update'").one().n;
      const before = this.fault === 'rollback profile' && changes();
      const result = work();
      if (this.fault === 'rollback profile' && changes() !== before) throw new Error('Interrupted after profile action');
      if (this.fault === 'rollback action' && storage.sql.exec("SELECT 1 FROM actions WHERE op IN ('file.delete','message.delete')").toArray().length) {
        throw new Error('Interrupted after action insert');
      }
      return result;
    });
  }
  fileAlarm() {
    this.fileWrites++;
    if (this.fault === 'alarm' || (this.fault === 'replan' && this.fileWrites > 1)) throw new Error('Alarm unavailable');
  }
  faultAt(fault) { this.fault = fault; this.alarmWrites = this.fileWrites = 0; }
  order() { return this.ctx.storage.kv.get('handoffOrder') ?? 0; }
  alarmAttempts() { return this.fileWrites; }
  async forgetWake() {
    await this.ctx.storage.deleteAlarm();
    this.ctx.storage.kv.delete('deadlines');
  }
  isHeld() { return !!this.waiting; }
  release() { this.waiting.resolve(); this.waiting = null; }
  at(now) { this.testTime = now; }
  async sweep(now) {
    this.reads = 0;
    const prior = this.testTime;
    this.testTime = now;
    try { await this.alarm(); } finally { this.testTime = prior; }
    return this.expiryState();
  }
  interruptPlan(command = 'Stage') {
    // Lose the turn after the SQL commit, before the normal replan can set a wake.
    const receive = this.db.receive.bind(this.db);
    this.db.receive = async (...args) => {
      const result = await receive(...args);
      if (JSON.parse(args[0])[1][command]) {
        this.db.receive = receive;
        throw new Error('Interrupted after commit');
      }
      return result;
    };
  }
  loseDirectory() { this.lose = 'Directory'; }
  async seedMembers() {
    const { sql } = this.ctx.storage, now = Date.now();
    sql.exec("UPDATE users SET role = 'admin' WHERE id = 2");
    await this.writer(true, 2);
    await this.presenceBot();
    sql.exec("UPDATE tokens SET created_by = 2 WHERE user_id = 3");
    sql.exec(`INSERT INTO tokens (user_id, hash, name, may, created_by, created_at)
      VALUES (3, ?, 'other', 'write', 1, ?)`, await hash('moot_not-a-real-other-bot'), now);
    for (const id of [1, 2]) {
      sql.exec(`INSERT INTO push_subscriptions (user_id, session_id, endpoint, p256dh, auth, created_at)
        VALUES (?, ?, ?, 'test', 'test', ?)`, id, id, `https://push.example/${id}`, now);
      await this.memberInvite(id);
    }
    return sql.exec(`INSERT INTO tokens (user_id, hash, name, may, manage_until, created_by, created_at)
      VALUES (1, ?, 'manager', 'manage', ?, 1, ?) RETURNING id`,
      await hash('moot_not-a-real-manager-token'), now + day, now).one().id;
  }
  async memberInvite(id, label) {
    const now = Date.now();
    const { sql } = this.ctx.storage;
    const n = label ?? sql.exec('SELECT count(*) AS n FROM invites').one().n;
    return sql.exec('INSERT INTO invites (hash, created_by, created_at, expires_at) VALUES (?, ?, ?, ?) RETURNING id',
      await hash(`not-a-real-member-invite-${n}`), id, now, now + day).one().id;
  }
  changeInviteExpiry(id) {
    // Change the instant without changing the displayed UTC day.
    this.ctx.storage.sql.exec(`UPDATE invites SET expires_at = expires_at +
      CASE WHEN expires_at % ? = 0 THEN 1 ELSE -1 END WHERE id = ?`, day, id);
  }
  renameMember() { this.ctx.storage.sql.exec("UPDATE users SET name = 'Benjamin' WHERE id = 2"); }
  memberBucket(prime) {
    const { id } = this.ctx.storage.sql.exec("SELECT id FROM tokens WHERE name = 'manager'").one();
    return this.tokenAllowances(id, prime);
  }
  memberState() {
    const { sql } = this.ctx.storage;
    return {
      devices: sql.exec('SELECT user_id FROM push_subscriptions ORDER BY user_id').toArray().map(row => row.user_id),
      epoch: sql.exec('SELECT membership_epoch FROM users WHERE id = 2').one().membership_epoch,
      grants: sql.exec('SELECT name FROM tokens ORDER BY id').toArray().map(row => row.name),
      audit: sql.exec(`SELECT by_id, key, token_id, asked_by, op, "on", target_id, owner_id, role FROM actions
        WHERE op IN ('user.deactivate', 'user.reactivate') ORDER BY seq`).toArray(),
    };
  }
  loseJoin() { this.lose = 'Join'; }
  loseCommit() { this.lose = 'Commit'; }
  async writer(give, owner = 1) {
    const sql = this.ctx.storage.sql;
    if (give) {
      return sql.exec(`INSERT INTO tokens (user_id, hash, name, may, created_by, created_at)
        VALUES (?, ?, 'writer', 'write', ?, ?) RETURNING id`,
        owner, await hash('moot_not-a-real-presence-token'), owner, Date.now()).one().id;
    } else sql.exec("DELETE FROM tokens WHERE name = 'writer'");
  }
  ageWriter() {
    this.ctx.storage.sql.exec("UPDATE tokens SET last_used_at = ? WHERE name = 'writer'", Date.now() - 3 * day);
  }
  async presenceBot() {
    const sql = this.ctx.storage.sql, now = Date.now();
    sql.exec("INSERT INTO users (kind, handle, name, created_at) VALUES ('bot', 'helper', 'Helper', ?)", now);
    sql.exec(`INSERT INTO tokens (user_id, hash, name, may, created_by, created_at) VALUES (3, ?, 'bot', 'write', 1, ?)`,
      await hash('moot_not-a-real-bot-token'), now);
  }
  history(last = 510) {
    this.ctx.storage.sql.exec(`INSERT INTO events (seq, at, type, channel_id, payload)
      WITH RECURSIVE n(i) AS (SELECT 9 UNION ALL SELECT i + 1 FROM n WHERE i < ?)
      SELECT i, i, 'old.event', CASE WHEN i = 509 THEN 2 ELSE NULL END, '{}' FROM n`, last);
  }
  addToPlans(id) {
    this.ctx.storage.sql.exec('INSERT INTO members (user_id, channel_id, joined_at) VALUES (?, 2, ?)', id, Date.now());
  }
  removeFromPlans() { this.ctx.storage.sql.exec('DELETE FROM members WHERE user_id = 1 AND channel_id = 2'); }
  async wakeAt(at) { await this.ctx.storage.setAlarm(at); }
  async wake() { return this.ctx.storage.getAlarm(); }
  // The byte and membership fixtures also check the alarm selected across all contributors.
  async transferWake() {
    const { expiry, ...timers } = this.ctx.storage.kv.get('deadlines') ?? {};
    const next = Math.min(...Object.values(timers));
    const alarm = await this.wake();
    if ((alarm ?? Infinity) !== Math.min(next, expiry ?? Infinity)) throw Error('Wrong combined wake');
    return Number.isFinite(next) ? next : null;
  }
  async expiryWake() {
    const { expiry, guard } = this.ctx.storage.kv.get('deadlines') ?? {};
    await this.transferWake();
    return guard ?? expiry ?? null;
  }
  membershipWake() { return JSON.parse(this.db.membership_expiry() ?? '[]')[1] ?? null; }
  eventWake() { return JSON.parse(this.db.event_expiry() ?? '[]')[1] ?? null; }
  retentionWake() {
    const at = Math.min(this.membershipWake() ?? Infinity, this.eventWake() ?? Infinity);
    return at === Infinity ? null : at;
  }
  retired(name) {
    this.ctx.storage.sql.exec("INSERT INTO upload_cleanup(object_key, state, due) VALUES (?, 'retired', 0)", name);
  }
  cleanup() {
    return JSON.stringify(this.ctx.storage.sql.exec(`SELECT (SELECT count(*) FROM files) AS files,
      (SELECT count(*) FROM loose_uploads) AS loose, (SELECT count(*) FROM upload_objects) AS live,
      (SELECT count(*) FROM upload_cleanup WHERE state = 'staging') AS staged,
      (SELECT count(*) FROM upload_cleanup WHERE state != 'staging') AS pending`).one());
  }
  // Synthetic sizes only. No unbounded body or actual gigabyte of test data.
  fillBatch(at) {
    const sql = this.ctx.storage.sql;
    for (let i = 0; i < 51; i++) {
      const name = i.toString(16).padStart(64, '0');
      sql.exec('INSERT INTO upload_objects VALUES (?, ?)', name, name);
      sql.exec(`INSERT INTO files (user_id, name, type, size, sha256, created_at)
        VALUES (1, 'batch', 'text/plain', ?, ?, ?)`, i ? 1 : 999999950, name, at);
    }
  }
  async dueNow() {
    const now = Date.now();
    this.ctx.storage.sql.exec('UPDATE files SET created_at = ?', now - day);
    this.ctx.storage.sql.exec('UPDATE loose_uploads SET created_at = ?', now - day);
    await this.ctx.storage.setAlarm(now);
  }

  attachFiles(author, files, text = '', thread = null, channel = 1) {
    const original = Date.now;
    if (this.admission) Date.now = () => this.admission;
    try { return this.db.attach_files(channel, author, text, thread, Uint32Array.from(files)); }
    finally { Date.now = original; }
  }
  notesToSelf() {
    const sql = this.ctx.storage.sql;
    const { id } = sql.exec(`INSERT INTO channels (kind, dm_key, created_by, created_at)
      VALUES ('dm', '2', 2, ?) RETURNING id`, Date.now()).one();
    sql.exec('INSERT INTO members (user_id, channel_id, joined_at) VALUES (2, ?, ?)', id, Date.now());
    return id;
  }
  reactTo(id) {
    this.ctx.storage.sql.exec("INSERT INTO reactions VALUES (?, 1, '🙂', ?)", id, Date.now());
  }
  messageState(id, word) {
    return JSON.stringify(this.ctx.storage.sql.exec(`SELECT text, deleted_at, reply_count, last_reply_at,
      (SELECT count(*) FROM mentions WHERE message_id = ?1) AS mentions,
      (SELECT count(*) FROM reactions WHERE message_id = ?1) AS reactions,
      (SELECT count(*) FROM messages_fts WHERE messages_fts MATCH ?2 AND rowid = ?1) AS matches
      FROM messages WHERE id = ?1`, id, word).one());
  }
  #history(user) {
    const frames = [];
    let since = 0;
    for (;;) {
      const [seq, more, page] = this.db.replay(since, user);
      frames.push(...page.map(text => JSON.parse(text)));
      if (!more) break;
      since = seq;
    }
    return frames;
  }
  receipts() { return this.ctx.storage.sql.exec('SELECT count(*) AS n FROM bot_renames').one().n; }
  profileHistory(user) {
    const frames = this.#history(user).filter(event => ['user.updated', 'notify.updated'].includes(event.type));
    const actions = this.ctx.storage.sql.exec(`SELECT by_id, key, token_id, target_id, owner_id FROM actions
      WHERE op = 'user.update' AND "on" = 'user' ORDER BY seq`).toArray();
    return JSON.stringify({ frames, actions });
  }
  deletionHistory(what) {
    const frames = this.#history(1).filter(event => event.type.startsWith('message.'));
    const actions = this.ctx.storage.sql.exec(`SELECT by_id, key, token_id, target_id, owner_id, channel_id
      FROM actions WHERE op = ? AND "on" = ? ORDER BY seq`, `${what}.delete`, what).toArray();
    return JSON.stringify({ frames, actions });
  }
  async seedBot(handle) {
    const sql = this.ctx.storage.sql;
    const { id } = sql.exec(`INSERT INTO users (kind, handle, name, created_at)
      VALUES ('bot', ?, 'Build bot', ?) RETURNING id`, handle, Date.now()).one();
    sql.exec(`INSERT INTO tokens (user_id, hash, name, may, created_by, created_at) VALUES (?, ?, ?, 'write', 1, ?)`,
      id, await hash(`moot_not-a-real-bot-${handle}`), handle, Date.now());
    return id;
  }
  account(id) { this.ctx.storage.sql.exec('UPDATE users SET account = ? WHERE id = 1', new Uint8Array(16).fill(id).buffer); }
  owner(enabled) { this.ctx.storage.sql.exec('UPDATE users SET role = ? WHERE id = 1', enabled ? 'owner' : 'member'); }
  avatar(id) { this.ctx.storage.sql.exec('UPDATE users SET avatar_file_id = ? WHERE id = 1', id); }
  archiveGeneral(archived) { this.ctx.storage.sql.exec('UPDATE channels SET archived_at = ? WHERE id = 1', archived ? Date.now() : null); }
  manageWriter() {
    return this.ctx.storage.sql.exec("UPDATE tokens SET may = 'manage' WHERE name = 'writer' RETURNING id").one().id;
  }
  expireUploads() { this.ctx.storage.sql.exec("DELETE FROM rate_buckets WHERE kind = 'uploads'"); }
  freezeAdmission(at) { this.admission = at; }

  failedStarts() { return this.failures ?? 0; }
  delayAccountReads(ms) { this.ctx.storage.kv.put('testAccountDelay', ms); }
  async accountDelay() {
    const ms = this.ctx.storage.kv.get('testAccountDelay');
    if (ms) await new Promise(resolve => setTimeout(resolve, ms));
  }
  async start(...args) {
    await this.accountDelay();
    if (this.fault === 'offline') { this.failures = this.failedStarts() + 1; throw Error('Offline'); }
    if (this.fault === 'slow reopen') await new Promise(resolve => setTimeout(resolve, 2100));
    if (this.fault === 'stuck reopen') await new Promise(resolve => setTimeout(resolve, 8000));
    return super.start(...args);
  }

  // Read only what the real HTTP call could see. No fixture-supplied caller, file id or path.
  async receive(message, deadline, order) {
    if (this.fault === 'offline') throw Error('Offline');
    const call = JSON.parse(message)[1].Call;
    if (call?.op === 'webhook.delete') this.webhookInput = call.body;
    const cmd = JSON.parse(message)[1];
    if (cmd.Mine || cmd.DeliveryWarning) await this.accountDelay();
    this.bootstrap = cmd.Push?.Expire?.Scan?.after === 0;
    this.fileTurn = !!(cmd.Commit || cmd.Directory?.pending.change.Profile?.changes_avatar || cmd.Call?.op === 'file.show');
    if ((cmd.Commit || cmd.Directory || cmd.Send || cmd.Create || cmd.Refresh?.commit || call?.initial === false) && this.terminalWait != null) {
      this.times = [2000, 2000 + this.terminalWait];
      this.terminalWait = null;
    }
    if (this.times || this.watch) {
      const clock = this.wall = Date.now;
      if (this.times) Date.now = () => this.times.shift() ?? clock();
      if (this.watch?.jump < 0) Date.now = () => clock() - this.watch.jump;
      try { return await super.receive(message, deadline + Math.abs(this.watch?.jump ?? 0), order); }
      finally { this.times = null; Date.now = clock; }
    }
    if (this.fault) {
      const { Commit: commit, Directory: directory } = JSON.parse(message)[1];
      if (directory?.pending.change.Profile) {
        const { target, update } = directory.pending.change.Profile;
        const sql = this.ctx.storage.sql;
        if (this.fault === 'change notify') sql.exec("UPDATE users SET notify = 'all' WHERE id = ?", target.id);
        if (this.fault === 'reuse old handle') sql.exec("UPDATE users SET handle = ? WHERE handle = 'other'", update.user);
        if (this.fault === 'swap handle') {
          sql.exec("UPDATE users SET handle = 'renamed' WHERE id = ?", target.id);
          sql.exec("UPDATE users SET handle = ? WHERE handle = 'other'", target.handle);
        }
        if (this.fault === 'bot returns') {
          sql.exec('UPDATE users SET deactivated_at = 1 WHERE id = ?', target.id);
          sql.exec('UPDATE users SET deactivated_at = NULL WHERE id = ?', target.id);
        }
        if (this.fault === 'change uid') this.account(13);
        if (this.fault === 'lose admin') this.owner(false);
        if (this.fault === 'attach') this.attachFiles(1, [update.avatar_id]);
        if (this.fault === 'hold profile') {
          this.fault = null;
          this.waiting = Promise.withResolvers();
          await this.waiting.promise;
        }
      }
      if (commit?.op === 'message.delete') {
        if (this.fault === 'new year') this.admission++;
        if (this.fault === 'edit') this.ctx.storage.sql.exec(
          "UPDATE messages SET text = text || ' edited', edited_at = ? WHERE id = ?", Date.now(), commit.checked.input.message_id);
      }
      if (commit?.op === 'file.delete') {
        const id = commit.checked.input.file_id;
        if (this.fault === 'attach') this.attachFiles(1, [id]);
        if (this.fault === 'avatar') this.avatar(id);
      }
      if (commit || directory) {
        if (this.fault === 'downgrade') this.restrictWriter();
        if (this.fault === 'lose access') this.privateMember(false);
        if (this.fault === 'return') { this.deactivate(); this.reactivate(); }
      }
    }
    if (this.admission) {
      const original = Date.now;
      Date.now = () => this.admission;
      try { return await super.receive(message, deadline, order); }
      finally { Date.now = original; }
    }
    const result = await super.receive(message, deadline, order);
    if (this.lose && JSON.parse(message)[1][this.lose]) {
      this.lose = null;
      throw new Error('Lost reply after commit');
    }
    const [key, command] = JSON.parse(message);
    if (command.Call?.op === 'file.show') {
      this.inspected = null;
      const file = JSON.parse(result.reply).Ok?.answer?.Ok?.Answer;
      if (file && this.inspect) {
        const sql = this.ctx.storage.sql;
        const { object_key } = sql.exec(`SELECT object_key FROM files JOIN upload_objects USING (sha256)
          WHERE id = ?`, file.id).one();
        const body = await read(this.env.FILES, key, object_key, file.size);
        if (body) this.inspected = (await new Response(body).bytes()).toHex();
      }
    }
    return result;
  }
  sealed() {
    return this.ctx.storage.sql.exec('SELECT closed AND purging AS sealed FROM workspace').one().sealed === 1;
  }
  inspectShows(enabled) { this.inspect = enabled; }
  inspectedBytes() { return this.inspected; }
  fileCounts() {
    return JSON.stringify(this.ctx.storage.sql.exec(`SELECT count(*) AS files, (SELECT count(*) FROM upload_objects) AS objects
      FROM files`).one());
  }
  resetTokenUsage() { this.ctx.storage.sql.exec("UPDATE tokens SET last_used_at = NULL WHERE name = 'check'"); }
  tokenUsage() { return this.ctx.storage.sql.exec("SELECT last_used_at FROM tokens WHERE name = 'check'").one().last_used_at; }
  resetWriterUsage() { this.ctx.storage.sql.exec("UPDATE tokens SET last_used_at = NULL WHERE name = 'writer'"); }
  writerUsage() { return this.ctx.storage.sql.exec("SELECT last_used_at FROM tokens WHERE name = 'writer'").one().last_used_at; }
  restrictWriter() { this.ctx.storage.sql.exec("UPDATE tokens SET may = 'read' WHERE name = 'writer'"); }
  revokeWriter() { this.ctx.storage.sql.exec("DELETE FROM tokens WHERE name = 'writer'"); }
  async seedWriter(name = 'writer') {
    const sql = this.ctx.storage.sql;
    sql.exec(`INSERT INTO tokens (user_id, hash, name, may, created_by, created_at) VALUES (1, ?, ?, 'write', 1, ?)`,
      await hash(`moot_not-a-real-${name}`), name, Date.now());
  }
  changeObject(id, name) {
    this.ctx.storage.sql.exec('UPDATE upload_objects SET object_key = ? WHERE sha256 = (SELECT sha256 FROM files WHERE id = ?)', name, id);
  }
  changeSize(id, size) {
    this.ctx.storage.sql.exec('UPDATE files SET size = CAST(? AS INTEGER) WHERE id = ?', size, id);
  }
  privateMember(allowed) {
    const sql = this.ctx.storage.sql;
    if (allowed) sql.exec('INSERT INTO members (user_id, channel_id, joined_at) VALUES (1, 2, ?)', Date.now());
    else sql.exec('DELETE FROM members WHERE user_id = 1 AND channel_id = 2');
  }
  shareFixtures(privateFile, avatar) {
    const sql = this.ctx.storage.sql;
    const { id } = sql.exec(`INSERT INTO messages (channel_id, user_id, text, created_at) VALUES (2, 1, '', ?) RETURNING id`,
      Date.now()).one();
    sql.exec('UPDATE files SET message_id = ? WHERE id = ?', id, privateFile);
    sql.exec('UPDATE users SET avatar_file_id = ? WHERE id = 1', avatar);
  }
  removeAllowanceFixture() { this.ctx.storage.sql.exec("DELETE FROM files WHERE user_id = 2 AND sha256 = 'synthetic'"); }
  fillAllowance(size = 1000000000) {
    this.ctx.storage.sql.exec(`INSERT INTO files (user_id, name, type, size, sha256, created_at)
      VALUES (2, 'large', 'text/plain', ?, 'synthetic', ?)`, size, Date.now());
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
  async seedRevocations() {
    const sql = this.ctx.storage.sql, now = Date.now();
    await this.presenceBot();
    for (const [user, name] of [[2, 'cal'], [3, 'helper'], [3, 'spare']]) {
      sql.exec(`INSERT INTO tokens (user_id, hash, name, may, created_by, created_at)
        VALUES (?, ?, ?, 'read', ?, ?)`, user, await hash(`moot_not-a-real-${name}-token`), name, user === 3 ? 1 : user, name === 'spare' ? now - 100 * day : now);
    }
    return Object.fromEntries(sql.exec('SELECT name, id FROM tokens').raw());
  }
  useHelperToken(ago = 0) {
    this.ctx.storage.sql.exec("UPDATE tokens SET last_used_at = ? WHERE name = 'helper'", Date.now() - ago);
  }
  expireToken() {
    this.ctx.storage.sql.exec("UPDATE tokens SET last_used_at = ? WHERE name = 'cal'", Date.now() - 90 * day);
  }
  expireManage() {
    this.ctx.storage.sql.exec("UPDATE tokens SET manage_until = ? WHERE name = 'manager'", Date.now() - 1);
  }
  tokenAllowances(id, prime) {
    const sql = this.ctx.storage.sql;
    if (prime) {
      const now = Date.now();
      for (const [kind, debt] of [['token', 5000], ['token_destroys', 290000]]) {
        sql.exec('INSERT OR REPLACE INTO rate_buckets (kind, owner, full_at, charged_at) VALUES (?, ?, ?, ?)',
          kind, id, now + debt, now);
      }
    }
    return Object.fromEntries(sql.exec('SELECT kind, full_at FROM rate_buckets WHERE owner = ?', id).raw());
  }
  tokenActions() {
    return this.ctx.storage.sql.exec(`SELECT by_id, key, token_id, asked_by, "on", target_id, owner_id
      FROM actions WHERE op = 'token.revoke' ORDER BY seq`).toArray();
  }
  async seedDirectory() {
    const { sql } = this.ctx.storage;
    const now = Date.now();
    for (const [user, name, may, age] of [[1, 'reader', 'read', 0], [1, 'manager', 'manage', 0],
      [3, 'helper', 'read', 100], [1, 'idle', 'read', 100], [2, 'cal', 'write', 0]]) {
      sql.exec(`INSERT INTO tokens (user_id, hash, name, may, manage_until, created_by, created_at)
        VALUES (?, ?, ?, ?, ?, ?, ?)`, user, await hash(`moot_not-a-real-directory-${name}`), name, may,
        may === 'manage' ? now + day : null, user === 3 ? 1 : user, now - age * day);
    }
    return Object.fromEntries(sql.exec('SELECT name, id FROM tokens').raw());
  }
  primeAllowance(kind, owner, debt) {
    const now = Date.now();
    this.ctx.storage.sql.exec('INSERT OR REPLACE INTO rate_buckets (kind, owner, full_at, charged_at) VALUES (?, ?, ?, ?)',
      kind, owner, now + debt, now);
    return now + debt;
  }
  calls(user, step) {
    const saved = this.tokenCalls(user);
    if (!step) return saved;
    if (step === 'fail removal') {
      const calls = this.tokenCalls;
      const count = value => value ? Object.keys(JSON.parse(value).tokens).length : 0;
      this.tokenCalls = (...args) => {
        if (args.length === 1 || count(args[1]) >= count(saved)) return calls(...args);
        this.tokenCalls = calls;
        throw new Error('Statistics unavailable');
      };
      return;
    }
    const hour = JSON.parse(saved);
    const minutes = Object.values(hour.tokens)[0];
    if (step === 'old') minutes.newest -= 60;
    if (step === 'full') hour.tokens = Object.fromEntries(Array.from({ length: 50 }, (_, i) => [100 + i, minutes]));
    if (step === 'wrong owner') hour.owner[0] ^= 1;
    this.tokenCalls(user, JSON.stringify(hour));
  }
  async seedInvites() {
    const sql = this.ctx.storage.sql, now = Date.now();
    // The first invite was used up by Cal when joining.
    for (const id of [2, 3, 4, 5, 6, 7]) {
      sql.exec(`INSERT INTO invites (id, hash, created_by, created_at, expires_at, max_uses, uses, revoked_at)
        VALUES (?, ?, ?, ?, ?, 3, 1, ?)`, id, await hash(`not-a-real-invite-${id}`), id === 2 ? 1 : 2,
        now - day, id === 4 ? now - 1 : now + day, id === 5 ? now : null);
    }
    await this.writer(true);
    const token = sql.exec(`INSERT INTO tokens (user_id, hash, name, may, manage_until, created_by, created_at)
      VALUES (1, ?, 'manager', 'manage', ?, 1, ?) RETURNING id`,
      await hash('moot_not-a-real-invite-manager-token'), now + day, now).one().id;
    return { token, created_at: now - day, expires_at: now + day };
  }
  useInvite() { this.ctx.storage.sql.exec('UPDATE invites SET uses = uses + 1 WHERE id = 2'); }
  async seedReplay() {
    const sql = this.ctx.storage.sql;
    const now = Date.now();
    sql.exec("UPDATE users SET role = 'admin' WHERE id = 2");
    sql.exec("INSERT INTO users (kind, handle, name, created_at) VALUES ('bot', 'helper', 'Helper', ?)", now);
    sql.exec(`INSERT INTO tokens (user_id, hash, name, may, created_by, created_at) VALUES (3, ?, 'bot', 'read', 2, ?)`,
      await hash('moot_not-a-real-bot-token'), now);
    sql.exec(`INSERT INTO messages (id, channel_id, user_id, text, thread_id, created_at) VALUES
      (1, 1, 1, 'Harbour pilot', NULL, 90), (2, 2, 1, 'Harbour plans', NULL, 91),
      (3, 1, 2, 'Harbour pilot reply', 1, 92), (4, 1, 2, 'Harbour boats', NULL, 93)`);
    sql.exec('UPDATE messages SET reply_count = 1, last_reply_at = 92 WHERE id = 1');
    // After the five creation and three join events. An old public event between two private ones.
    sql.exec(`INSERT INTO events (seq, at, type, channel_id, payload) VALUES
      (9,  91, 'message.created', 2, '{"message":{"text":"Private plan"}}'),
      (10, 92, 'huddle.started', NULL, '{"huddle":{"old":null,"id":9007199254740993}}'),
      (11, 93, 'message.created', 2, '{"message":{"text":"Another private plan"}}')`);
  }
  changeReplayAccess() {
    const sql = this.ctx.storage.sql;
    sql.exec("UPDATE users SET role = 'member' WHERE id = 2");
    sql.exec('DELETE FROM members WHERE user_id = 1 AND channel_id = 2');
    sql.exec('INSERT INTO members (user_id, channel_id, joined_at) VALUES (2, 2, ?)', Date.now());
    sql.exec(`INSERT INTO events (seq, at, type, channel_id, user_id, payload) VALUES
      (12, 94, 'member.left', 2, 1, '{"channel":{"id":2},"user_id":1,"by_user_id":1}')`);
  }
  async seedChannels() {
    const sql = this.ctx.storage.sql, now = Date.now();
    sql.exec(`INSERT INTO channels (kind, name, dm_key, created_by, created_at, archived_at) VALUES
      ('public', 'boats', NULL, 1, 90, 92), ('dm', NULL, '2', 2, 90, NULL)`);
    sql.exec('INSERT INTO members (user_id, channel_id, joined_at) VALUES (1, 3, 90), (2, 4, 90)');
    sql.exec("INSERT INTO messages (channel_id, user_id, text, created_at) VALUES (3, 1, 'Before the archive', 91)");
    await this.writer(true);
    return sql.exec(`INSERT INTO tokens (user_id, hash, name, may, manage_until, created_by, created_at)
      VALUES (1, ?, 'manager', 'manage', ?, 1, ?) RETURNING id`,
      await hash('moot_not-a-real-manager-token'), now + day, now).one().id;
  }
  seedAttachments() {
    // These are fresh, unsent uploads. The real cleanup alarm can run before the send.
    this.ctx.storage.sql.exec(`INSERT INTO files (user_id, name, type, size, sha256, created_at) VALUES
      (1, 'one.txt', 'text/plain', 1, 'one', ?1), (1, 'two.txt', 'text/plain', 2, 'two', ?1),
      (2, 'three.txt', 'text/plain', 3, 'three', ?1)`, Date.now());
  }
  managerDeadline() {
    return this.ctx.storage.sql.exec(`SELECT full_at FROM rate_buckets JOIN tokens ON owner = tokens.id
      WHERE kind = 'token_destroys' AND name = 'manager'`).toArray()[0]?.full_at ?? null;
  }
  async boatsHook() {
    this.ctx.storage.sql.exec(`INSERT INTO webhooks (kind, name, channel_id, user_id, hash, created_by, created_at)
      VALUES ('incoming', 'boats', 3, 3, ?, 1, ?)`, await hash('not-a-real-hook'), Date.now());
  }
  renameBoats() { this.ctx.storage.sql.exec("UPDATE channels SET name = 'renamed-boats' WHERE id = 3"); }
  failNextAction() {
    const count = this.channelActions().length;
    const { storage } = this.ctx;
    let fail = true;
    this.db?.free();
    this.db = open({
      sql: storage.sql,
      transactionSync: work => storage.transactionSync(() => {
        const result = work();
        if (fail && this.channelActions().length > count) {
          fail = false;
          throw new Error('Interrupted after the action, before commit');
        }
        return result;
      }),
    }, 'workspace');
  }
  channelActions() {
    return this.ctx.storage.sql.exec(`SELECT time, by_id, key, token_id, asked_by, op, "on", target_id, channel_id
      FROM actions ORDER BY seq`).toArray();
  }
  trimEvents() { this.ctx.storage.sql.exec('DELETE FROM events WHERE seq < 9'); }
  revokeToken() { this.ctx.storage.sql.exec('DELETE FROM tokens WHERE user_id = 1'); }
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
  deactivate(id = 2) { this.ctx.storage.sql.exec('UPDATE users SET deactivated_at = ? WHERE id = ?', Date.now(), id); }
  handles(id) {
    const sql = this.ctx.storage.sql;
    const current = sql.exec('SELECT handle FROM users WHERE id = ?', id).one().handle;
    const updates = sql.exec("SELECT payload FROM events WHERE type = 'user.updated' ORDER BY seq").toArray()
      .map(row => JSON.parse(row.payload).user).filter(user => user.id === id).map(user => user.handle);
    return JSON.stringify([current, updates]);
  }
  generation(value) { this.ctx.storage.sql.exec('UPDATE workspace SET generation = ?', value); }
  failGate(nth) {
    const storage = this.ctx.storage;
    const exec = (statement, ...args) => {
      if (/\bFROM workspace\b/.test(statement) && --nth === 0) {
        return storage.sql.exec('SELECT missing_column FROM workspace');
      }
      return storage.sql.exec(statement, ...args);
    };
    this.db?.free();
    this.db = open({ transactionSync: work => storage.transactionSync(work), sql: { exec } }, 'workspace');
  }
  reactivate() { this.ctx.storage.sql.exec('UPDATE users SET deactivated_at = NULL WHERE id = 2'); }
  replaceStamp(stamp) { this.ctx.storage.sql.exec('UPDATE workspace SET incarnation = ?', stamp); }
}
