import { type Input, type Op, type Output, pathOf as pathOfOp, type Schema } from "../src/api/client";
import type { callerOf } from "./person";
import type { Server } from "./server";

/* A program with an access token, and what it asks a person for: contract.md, section 1, "A person says yes". */

/** What it gets until somebody has answered. */
export type Question = Schema<"ApiError"> & { open_url: string; question: string };

/** The path of the link, for a page of the test. */
export const pathOf = ({ open_url }: Question) => { const { pathname, hash } = new URL(open_url); return pathname + hash; };

/** One with a token of whoever `api` calls as, or with `account.create_token` one for the whole server. It calls from another computer, as far as moot can tell. */
export async function programOf(server: Server, api: ReturnType<typeof callerOf>, name = "laptop", make: "token.create" | "account.create_token" = "token.create") {
  const { secret } = await api(make, { name, may: "manage", manage_days: 7 });
  const post = async (path: string, input: unknown) => {
    const headers = { "content-type": "application/json", accept: "application/json, text/event-stream", authorization: `Bearer ${secret}`, [server.worker ? "cf-connecting-ip" : "x-forwarded-for"]: "203.0.113.9" };
    const answer = await fetch(server.url + path, { method: "POST", headers, body: JSON.stringify(input) });
    return { status: answer.status, body: await answer.json() as unknown };
  };
  const call = <O extends Op>(op: O, input: Input<O>) => post(pathOfOp(op, server.workspace), input);
  const question = (body: unknown) => {
    const { error } = body as { error?: Question };
    if (!error?.open_url) throw new Error(`that is no question: ${JSON.stringify(body)}`);
    return error;
  };
  return {
    secret,
    /** The answer, or why not. */
    call: async <O extends Op>(op: O, input: Input<O>) => (await call(op, input)).body as Output<O> & { error?: Schema<"ApiError"> },
    /** What it asks for, over HTTP. */
    asks: async <O extends Op>(op: O, input: Input<O>) => question((await call(op, input)).body),
    /** The same as an agent: a tool of MCP. */
    tool: async <O extends Op>(op: O, input: Input<O>) => {
      const { body } = await post(`${server.workspace}/mcp`, { jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: op.replace(".", "_"), arguments: input } });
      return question((body as { result: { structuredContent: unknown } }).result.structuredContent);
    },
  };
}
export type Program = Awaited<ReturnType<typeof programOf>>;
