import { execFile, spawn, type ChildProcess } from "node:child_process";
import { cp, mkdir, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { pathToFileURL } from "node:url";
import type { Passkey } from "./passkey";

const root = path.resolve(import.meta.dirname, "../../../..");
export const BINARY = path.resolve(root, process.env.MOOT_BIN ?? "target/debug/moot");
/** The one that `just _no-ui` builds: moot without the web app. */
const WITHOUT_UI = path.join(root, "target/debug/moot-no-ui");

/**
 * Where each server has its folder. On GitHub that is in memory: the disk there is busy for a while with what the build wrote, and
 * moot waits for each flush, also for the last one when it stops. One server took over 12 seconds for that.
 */
export const TEMP = process.env.CI && process.platform === "linux" ? "/dev/shm" : tmpdir();

type Env = Record<string, string>;

// The optional runtime lives in target/check-worker, never in the UI dependency tree.
interface BrowserWorker {
  readonly url: string;
  readonly setupKey: string;
  webhookPort?: number;
  cliUrl?: string;
  cli(): Promise<string>;
  start(settings: Env, log: (line: string) => void): Promise<void>;
  post(url: string, init: RequestInit): Promise<Response>;
  pause(): void;
  resume(): void;
  stop(): Promise<void>;
}

type PageSite = { url: string; close(): Promise<void> };
const runtime = () => import(pathToFileURL(path.join(root, process.env.MOOT_E2E_WORKER_DIR ?? "target/check-worker", "browser-worker.mjs")).href) as Promise<{
  BrowserWorker: new (dir: string) => BrowserWorker;
  httpsPage(port: number, path: string, host: string): Promise<PageSite>;
}>;

export async function httpsPage(port: number, path: string, host: string) {
  if (process.env.MOOT_E2E_WORKER) return (await runtime()).httpsPage(port, path, host);
}

export type Serve = {
  /** `team`: the demo team, in memory. `empty`: a folder with nothing in it. `no-ui`: a binary built without the web app. */
  kind?: "team" | "empty" | "no-ui";
  /** Variables for every start, such as `MOOT_TEST_NOW`. */
  env?: Env;
  /** Use this native binary instead of the default host, for upgrade tests. */
  binary?: string;
};

/** One native server or local Worker with a folder and a port of its own. */
export class Server {
  /** Its data folder. */
  readonly dir: string;
  #home: string;
  #binary: string;
  #demo: boolean;
  #env: Env;
  #port = "0";
  #worker?: BrowserWorker;
  readonly teamKeys = new Map<string, Passkey>();
  #bindings: Env;
  /** Where its workspace is, once there is one: `/test`, or `/harbour-bikes` of the demo team. */
  readonly workspace: string;
  #child?: ChildProcess;
  #ended?: Promise<string>;
  #link?: Promise<string>;
  #log = "";
  #follow: ChildProcess[] = [];

  private constructor(home: string, { kind = "empty", env = {}, binary }: Serve) {
    this.#home = home;
    this.#bindings = { MOOT_TEST_LIMITS: "off", ...env };
    this.dir = path.join(home, "data");
    this.#binary = binary ?? (kind === "no-ui" ? WITHOUT_UI : BINARY);
    this.#demo = kind === "team";
    this.workspace = this.#demo ? "/harbour-bikes" : "/test";
    // Nothing of the person at this machine: not the settings of their server, not their sign-in.
    const own = Object.entries(process.env).filter(([name]) => !name.startsWith("MOOT_"));
    this.#env = { ...(Object.fromEntries(own) as Env), HOME: home, XDG_CONFIG_HOME: home, MOOT_TEST_LIMITS: "off", ...env };
  }

  /** `data`: begins with a copy of this folder. */
  static async start(serve: Serve = {}, data?: string) {
    const server = new Server(await mkdtemp(path.join(TEMP, "moot-")), serve);
    await (data ? cp(data, server.dir, { recursive: true }) : mkdir(server.dir, { mode: 0o700 }));
    try {
      if (process.env.MOOT_E2E_WORKER && !serve.binary) {
        const { BrowserWorker } = await runtime();
        server.#worker = new BrowserWorker(server.dir);
        server.#env = { HOME: server.#home, XDG_CONFIG_HOME: server.#home, TMPDIR: server.#home };
      }
      await server.start();
      return server;
    } catch (error) {
      await server.remove();
      throw error;
    }
  }

  get worker() { return this.#worker; }
  get cliUrl() { return this.#worker?.cliUrl ?? this.url; }
  get url() { return this.#worker?.url ?? `http://localhost:${this.#port}`; }

  /** The whole address of a page, in the workspace unless it is one of the server's own: `/c/1` is `http://localhost:<port>/test/c/1`. What is whole already stays. */
  at(path: string) {
    if (!path.startsWith("/")) return path;
    const known = /^\/(login|setup|link|account|server|kit|healthz|oidc)\b/.test(path) || `${path}/`.startsWith(`${this.workspace}/`);
    return this.url + (known ? path : this.workspace + path.replace(/^\/$/, ""));
  }

  /** The same server as another machine on the network sees it. Only Chromium knows this name (playwright.config.ts). */
  get lanUrl() { return this.url.replace("localhost", "moot.test"); }

  /** The link to set it up with, on a server that is not. One for each start: a second one would end the first. */
  get setupLink() { return this.#link ??= this.#setup(); }

  /** A Worker operator key is never part of a URL, even while preparing data without a browser. */
  async setupToken() { return this.#worker?.setupKey ?? new URL(await this.setupLink).hash.slice(1); }

  async #setup() {
    if (this.#worker) throw new Error("Use the setup key field on the Worker.");
    const { code, stdout, stderr } = await this.#run(["setup-link", "--data", this.dir, "--url", this.url]);
    if (code !== 0) throw new Error(stderr);
    return stdout.trim();
  }

  /** A link that signs this person in once, as whoever runs the server makes it. */
  async link(handle: string) {
    const { code, stdout, stderr } = await this.#run(["sign-in-link", handle, "--data", this.dir, "--url", this.url]);
    if (code !== 0) throw new Error(stderr);
    return stdout.trim();
  }

  /** Everything the process printed, over all its starts. */
  log() { return this.#log; }

  /** The first time on a free port, after that on the same one. */
  async start(env: Env = {}, binary = this.#binary) {
    if (this.#worker) return this.#worker.start({ ...this.#bindings, ...env }, (line) => { this.#log += `${line}\n`; });
    if (this.#child) throw new Error("the server is running");
    this.#binary = binary;
    const where = this.#demo ? ["--demo"] : ["--data", this.dir];
    const child = spawn(this.#binary, ["serve", "--addr", `127.0.0.1:${this.#port}`, ...where], {
      env: { ...this.#env, ...env },
      stdio: ["ignore", "pipe", "pipe"],
    });
    this.#child = child;
    this.#link = undefined;
    this.#ended = new Promise((resolve) => {
      child.on("error", (e) => resolve(e.message));
      child.on("close", (code, signal) => resolve(code === 0 ? "" : `it ended with ${signal ?? `exit ${code}`}`));
    });
    const listening = new Promise<string>((resolve) => {
      for (const stream of [child.stdout!, child.stderr!]) createInterface({ input: stream }).on("line", (line) => {
        this.#log += `${line}\n`;
        const port = stream === child.stdout && /^Listening on http:\/\/localhost:(\d+)$/.exec(line)?.[1];
        if (port) resolve(port);
      });
    });
    const port = await Promise.race([listening, this.#ended.then((why) => { this.#child = undefined; return { why }; })]);
    if (typeof port !== "string") throw new Error(`moot did not start: ${port.why}\n${this.#log}`);
    this.#port = port;
  }

  /** It answers nobody until `resume`: a slow server, for a step where `page.route` would change what the browser does. */
  pause() { this.#worker?.pause(); this.#child?.kill("SIGSTOP"); }
  resume() { this.#worker?.resume(); this.#child?.kill("SIGCONT"); }

  /** It ends at once, as when the power goes: every connection breaks where it is. */
  async crash() {
    if (this.#worker) return this.stop();
    const child = this.#child;
    this.#child = undefined;
    child?.kill("SIGKILL");
    await this.#ended;
  }

  /** As a service manager stops it. Fails when the process did not end well, or had ended before. */
  async stop() {
    if (this.#worker) return this.#worker.stop();
    const child = this.#child;
    if (!child) return;
    this.#child = undefined;
    const alone = child.exitCode !== null || child.signalCode !== null;
    const before = this.#log.length;
    child.kill("SIGTERM");
    child.kill("SIGCONT"); // a test can fail while it is paused
    const late = setTimeout(() => child.kill("SIGKILL"), 12_000); // it promises 10 seconds
    const why = await this.#ended;
    clearTimeout(late);
    // It gives up in time and ends well, whatever held it up. In a test nothing may.
    const hung = this.#log.slice(before).includes(" server.cut_off ");
    if (hung) throw new Error(`moot could not stop in time\n${this.#log}`);
    if (alone || why) throw new Error(`moot ended ${alone ? "by itself" : "badly"}: ${why || "exit 0"}\n${this.#log}`);
  }

  async restart(env: Env = {}) {
    await this.stop();
    await this.start(env);
  }

  /** Runs the same binary as a client of this server: `server.cli(["server", "info", "--json"])`. With this on stdin. */
  async cli(args: string[], stdin = "", target = this.url + this.workspace) {
    if (this.#worker) target = target.replace(this.url, await this.#worker.cli());
    return this.#run(["--server", target, ...args], stdin);
  }

  /** The same for a command that goes on, `watch`: its lines on stdout and stderr so far, and its exit code when it ends. */
  follow(args: string[]) {
    const child = spawn(this.#binary, ["--server", this.cliUrl + this.workspace, ...args], { env: this.#env, stdio: ["ignore", "pipe", "pipe"] });
    this.#follow.push(child);
    const [out, err]: [string[], string[]] = [[], []];
    createInterface({ input: child.stdout }).on("line", (line) => out.push(line));
    createInterface({ input: child.stderr }).on("line", (line) => err.push(line));
    return { out, err, ended: new Promise<number | null>((resolve) => child.on("close", resolve)) };
  }

  #run(args: string[], stdin = "") {
    return new Promise<{ code: number; stdout: string; stderr: string }>((resolve) => {
      const child = execFile(this.#binary, args, { env: this.#env }, (error, stdout, stderr) => {
        resolve({ code: error ? Number(error.code ?? -1) : 0, stdout, stderr });
      });
      child.stdin?.on("error", () => {}); // it ended without reading
      child.stdin?.end(stdin);
    });
  }

  /** The end: also takes the folder away. */
  async remove() {
    for (const child of this.#follow) child.kill();
    try { await this.stop(); } finally { await rm(this.#home, { recursive: true, force: true }); }
  }
}
