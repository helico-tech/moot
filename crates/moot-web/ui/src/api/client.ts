import { base } from "@/lib/address";
import type { components, operations, paths } from "./schema.gen";

export type Op = keyof operations;
export type Input<O extends Op> = operations[O]["requestBody"]["content"]["application/json"];
export type Output<O extends Op> = operations[O]["responses"][200]["content"]["application/json"];
export type Schema<K extends keyof components["schemas"]> = components["schemas"][K];

/** Those that belong to the server. All others belong to a workspace, and are asked for there. */
type ServerOp = { [P in keyof paths]: P extends `/api/v1/${infer O extends Op}` ? O : never }[keyof paths];
const OF_SERVER: Record<ServerOp, true> = {
  "server.info": true,
  "setup.start": true, "setup.finish": true,
  "auth.start": true, "auth.finish": true, "auth.use_link": true, "auth.use_provider": true, "auth.demo": true, "auth.logout": true,
  "auth.sessions": true, "auth.revoke_session": true,
  "account.show": true, "account.update": true, "account.sign_in_link": true, "account.list": true, "account.set_admin": true,
  "passkey.start": true, "passkey.finish": true, "passkey.list": true, "passkey.rename": true, "passkey.remove": true,
  "provider.connect": true, "provider.again": true, "provider.disconnect": true,
  "workspace.list": true, "workspace.create": true,
};

export class ApiError extends Error {
  readonly status: number;
  /** The server's code, or "network" when no answer of the server came back. */
  readonly code: Schema<"ApiError">["code"] | "network";
  readonly field: string | null;
  readonly retryAfter: number | null;
  constructor(status: number, error?: Schema<"ApiError">) {
    super(error?.message ?? "The server did not answer.");
    this.status = status;
    this.code = error?.code ?? "network";
    this.field = error?.field ?? null;
    this.retryAfter = error?.retry_after ?? null;
  }
}

/** The browser gave no passkey. Its message is for the person. */
export class NoPasskey extends Error {}

/** What to say about a failure that has no words of its own. */
export const words = (error: unknown) => (error instanceof NoPasskey || (error instanceof ApiError && error.code !== "network") ? error.message : "That didn’t work. Try again.");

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

export async function call<O extends Op>(op: O, input: Input<O>, signal?: AbortSignal): Promise<Output<O>> {
  const ask = () => fetch(pathOf(op, base()), {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(input),
    signal: signal ?? null,
  }).catch((e: unknown) => { throw signal?.aborted ? e : new ApiError(0); });
  let res = await ask();
  // To auth.finish it is a passkey that moot does not know. To all others the cookie is an old one: a passkey that was used in another tab
  // has just changed it, or nobody is signed in any more.
  const isOut = () => res.status === 401 && op !== "auth.finish";
  if (isOut()) {
    await new Promise((later) => setTimeout(later, COOKIE));
    res = await ask();
  }
  const body: unknown = await res.json().catch(() => null);
  if (isOut()) for (const heard of signedOut) heard();
  if (!res.ok || body === null) throw new ApiError(res.status, (body as Schema<"ErrorBody"> | null)?.error);
  return body as Output<O>;
}
