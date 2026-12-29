import { base } from "@/lib/address";
import type { components, operations, paths } from "./schema.gen";

export type Op = keyof operations;
export type Input<O extends Op> = operations[O]["requestBody"]["content"]["application/json"];
export type Output<O extends Op> = operations[O]["responses"][200]["content"]["application/json"];
export type Schema<K extends keyof components["schemas"]> = components["schemas"][K];

/** Those that belong to the server. All others belong to a workspace, and are asked for there. */
type ServerOp = { [P in keyof paths]: P extends `/api/v1/${infer O extends Op}` ? O : never }[keyof paths];
const OF_SERVER: Record<ServerOp, true> = {
  "server.info": true, "server.check": true, "server.list_problems": true, "server.set_log": true, "server.list_actions": true, "client.report": true,
  "setup.start": true, "setup.finish": true,
  "auth.start": true, "auth.finish": true, "auth.use_link": true, "auth.use_provider": true, "auth.demo": true, "auth.logout": true,
  "auth.list_sessions": true, "auth.revoke_session": true,
  "account.show": true, "account.update": true, "account.sign_in_link": true, "account.list": true, "account.set_admin": true, "account.list_tokens": true, "account.create_token": true, "account.revoke_token": true,
  "passkey.start": true, "passkey.finish": true, "passkey.create": true, "passkey.list": true, "passkey.update": true, "passkey.delete": true,
  "provider.connect": true, "provider.start": true, "provider.again": true, "provider.disconnect": true,
  "workspace.list": true, "workspace.create": true, "workspace.delete": true, "workspace.restore": true,
  "invite.show": true, "invite.join": true,
  "allow.show": true, "allow.answer": true,
};

export class ApiError extends Error {
  readonly status: number;
  /** The server's code, or "network" when no answer of the server came back. */
  readonly code: Schema<"ApiError">["code"] | "network";
  readonly field: string | null;
  /** What the server wants to have seen just before it does this. */
  readonly prove: Schema<"ApiError">["prove"] | null;
  readonly retryAfter: number | null;
  /** What it would do, when it is asked for without `sure`. */
  readonly about: Schema<"ApiError">["about"] | null;
  /** The number of the request, for whoever runs the server. */
  readonly request: string | null;
  constructor(status: number, error?: Schema<"ApiError">) {
    super(error?.message ?? "The server did not answer.");
    this.status = status;
    this.code = error?.code ?? "network";
    this.field = error?.field ?? null;
    this.prove = error?.prove ?? null;
    this.retryAfter = error?.retry_after ?? null;
    this.about = error?.about ?? null;
    this.request = error?.request ?? null;
  }
}

/** The browser gave no passkey. Its message is for the person. */
export class NoPasskey extends Error {}

/** What to say about a failure that has no words of its own. */
export const words = (error: unknown) => (error instanceof NoPasskey || (error instanceof ApiError && error.code !== "network") ? error.message : "That didn’t work. Try again.");

/** This sentence says why already: `DISK_FULL` in `moot-api`. */
const DISK_FULL = "The server’s disk is full. Ask the person who runs it to make room.";
/** The number to show under a failure: only when the server did something wrong, and nobody can tell from the words what it was. A refusal says why, and without an answer there is none. */
export function numberOf(error: unknown) {
  const isUnclear = error instanceof ApiError && (error.code === "internal" || error.code === "unavailable") && error.message !== DISK_FULL;
  return (isUnclear && error.request) || undefined;
}

/** How long to wait before the same call goes out again, in ms. Undefined when the server refused it: what it refuses it refuses again, but for "too often". */
export const againIn = (error: unknown) => {
  if (!(error instanceof ApiError) || (error.status >= 400 && error.status < 500 && error.status !== 429)) return;
  return Math.max(3000, (error.retryAfter ?? 0) * 1000);
};

const signedOut = new Set<() => void>();
/** Hears it when any call says that nobody is signed in here any more, until what it returns is called. */
export function onSignedOut(heard: () => void) {
  signedOut.add(heard);
  return () => { signedOut.delete(heard); };
}

/** Where an operation is asked for, from a page of the workspace at `base`. */
export const pathOf = (op: Op, base: string) => `${op in OF_SERVER ? "" : base}/api/v1/${op}`;

/** How long to wait before a call that was signed out goes out once more, in ms. By then the browser has the new cookie, if there is one. */
export const COOKIE = 200;

let unreadable: ((error: unknown, request: string | null) => void) | undefined;
/** A successful response that the page cannot read. A refusal or a connection that broke is not one. */
export function onUnreadable(heard: NonNullable<typeof unreadable>) { unreadable = heard; }

/** Asks for something, and once more when the answer is that nobody is signed in. */
async function answerTo<T>(ask: () => Promise<Response>, canBeOut = true) {
  let res = await ask();
  // The cookie is an old one: a passkey that was used in another tab has just changed it, or nobody is signed in any more.
  const isOut = () => res.status === 401 && canBeOut;
  if (isOut()) {
    await new Promise((later) => setTimeout(later, COOKIE));
    res = await ask();
  }
  let body: unknown;
  try {
    body = await res.json();
    if (res.ok && (!body || typeof body !== "object" || Array.isArray(body))) throw new SyntaxError();
  } catch (error) {
    if (res.ok && error instanceof SyntaxError) unreadable?.(error, res.headers.get("x-request-id"));
    body = null;
  }
  if (isOut()) for (const heard of signedOut) heard();
  if (!res.ok || body === null) throw new ApiError(res.status, (body as Schema<"ErrorBody"> | null)?.error);
  return { data: body as T, headers: res.headers };
}

/** `at`: the workspace that it is asked of, when that is not the one of this page. */
export const callWithHeaders = <O extends Op>(op: O, input: Input<O>, signal?: AbortSignal, at = base()) => answerTo<Output<O>>(() => fetch(pathOf(op, at), {
  method: "POST",
  headers: { "content-type": "application/json" },
  body: JSON.stringify(input),
  signal: signal ?? null,
  keepalive: op === "presence.set", // the last one goes out while the page closes
}).catch((e: unknown) => { throw signal?.aborted ? e : new ApiError(0); }), op !== "auth.finish" && op !== "allow.answer"); // to those it is a passkey that moot does not know

export const call = <O extends Op>(op: O, input: Input<O>, signal?: AbortSignal, at = base()) =>
  callWithHeaders(op, input, signal, at).then(({ data }) => data);

/** What a person has to know before this is done, in the words that a terminal and an agent get too. Without `sure` nothing happens. */
export async function warnings<O extends Op>(op: O, input: Input<O>) {
  try { await call(op, input); } catch (error) {
    if (!(error instanceof ApiError && error.about)) throw error;
    return error.about.lines.slice(1); // the first one says whom it hits, and so does the title
  }
  return []; // nothing would change
}

/** The width and the height of a picture as it is shown, turned the way the photo says. Nothing for what this browser cannot show. */
async function measured(file: Blob): Promise<Record<string, string>> {
  if (!file.type.startsWith("image/")) return {};
  try {
    const picture = await createImageBitmap(file), { width, height } = picture;
    picture.close();
    return { width: `${width}`, height: `${height}` };
  } catch { return {}; }
}

/** Uploads a file, for a message or a profile that is sent later. `told`: how much of it is on its way, from 0 to 1. `fetch` does not say that. */
export async function upload(file: File, told?: (part: number) => void, signal?: AbortSignal) {
  const url = `${base()}/api/v1/files?${new URLSearchParams({ name: file.name, ...(await measured(file)) })}`;
  return answerTo<Schema<"File">>(() => new Promise((done, fail) => {
    signal?.throwIfAborted();
    const ask = new XMLHttpRequest();
    ask.open("POST", url);
    ask.upload.onprogress = ({ loaded, total }) => told?.(total ? loaded / total : 1);
    ask.onload = () => done(new Response(ask.responseText, { status: ask.status, headers: { "x-request-id": ask.getResponseHeader("x-request-id") ?? "" } }));
    ask.onerror = () => fail(new ApiError(0));
    ask.onabort = () => fail(signal?.reason);
    signal?.addEventListener("abort", () => ask.abort());
    ask.send(file);
  })).then(({ data }) => data);
}
