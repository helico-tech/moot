import type { components, operations } from "./schema.gen";

export type Op = keyof operations;
export type Input<O extends Op> = operations[O]["requestBody"]["content"]["application/json"];
export type Output<O extends Op> = operations[O]["responses"][200]["content"]["application/json"];
export type Schema<K extends keyof components["schemas"]> = components["schemas"][K];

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

/** What to say about a failure that has no words of its own. */
export const words = (error: unknown) => (error instanceof ApiError && error.code !== "network" ? error.message : "That didn’t work. Try again.");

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

export async function call<O extends Op>(op: O, input: Input<O>, signal?: AbortSignal): Promise<Output<O>> {
  const res = await fetch(`/api/v1/${op}`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(input),
    signal: signal ?? null,
  }).catch((e: unknown) => { throw signal?.aborted ? e : new ApiError(0); });
  const body: unknown = await res.json().catch(() => null);
  // To auth.login it is a wrong password.
  if (res.status === 401 && op !== "auth.login") for (const heard of signedOut) heard();
  if (!res.ok || body === null) throw new ApiError(res.status, (body as Schema<"ErrorBody"> | null)?.error);
  return body as Output<O>;
}
