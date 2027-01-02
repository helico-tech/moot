import type { Browser } from "@playwright/test";
import { type Op, type Output, pathOf } from "../src/api/client";
import { Passkey } from "./passkey";
import { cookieOf, Person } from "./person";
import { Server, type Serve } from "./server";
import { teamOf } from "./worker-team";

export type TestServer = Server & {
  /** Makes the workspace "Test", at `/test`, and gives its owner, Sanne, in `#general`. */
  setup: () => Promise<Person>;
  /** Somebody new in `#general`, whom Sanne has invited: `join("ben", "Ben Okafor")`. After `setup`. Or in the `#general` of another workspace, `/other`. */
  join: (handle: string, name: string, workspace?: string) => Promise<Person>;
  /** Everybody so far, Sanne first. */
  people: Person[];
};

/** A server that runs, and the way to put people on it. Without a browser they only call operations. */
export async function hosted(serve: Serve, browser?: Browser): Promise<TestServer> {
  const team = teamOf(serve), server = await Server.start(serve, team?.data), people: Person[] = [];
  for (const [handle, passkey] of team?.keys ?? []) {
    server.teamKeys.set(handle, passkey);
    people.push(new Person(browser, server, { handle, passkey }));
  }
  /** Makes an account with a setup or invite token and a passkey, and keeps the session that comes with it. */
  const enter = async (noun: "setup" | "invite", token: string, you: { handle: string; name: string }, more: object = {}, workspace = server.workspace) => {
    const post = async (op: Op, input: object) => {
      const answer = await fetch(server.url + pathOf(op, workspace), { method: "POST", headers: { "content-type": "application/json", origin: server.url }, body: JSON.stringify(input) });
      if (!answer.ok) throw new Error(`${op}: ${await answer.text()}`);
      return answer;
    };
    const start = await post(`${noun}.start`, { token, ...you, ...more });
    const { key: passkey, input } = Passkey.make((await start.json()) as Output<"passkey.start">, server.url);
    const person = new Person(browser, server, { handle: you.handle, passkey }, cookieOf(await post(`${noun}.finish`, input)));
    if (serve.kind === "team") server.teamKeys.set(you.handle, passkey);
    people.push(person);
    return person;
  };
  const setup = async () => enter("setup", await server.setupToken(), { handle: "sanne", name: "Sanne de Vries" },
    { workspace_name: serve.kind === "team" ? "Stroopwafel Software" : "Test", workspace_address: server.workspace.slice(1) });
  const join = async (handle: string, name: string, workspace = server.workspace) => {
    const [sanne] = people;
    if (!sanne) throw new Error("join: nobody has set it up");
    const { url } = await sanne.in(workspace)("invite.create", { max_uses: 1 });
    return enter("invite", new URL(url).hash.slice(1), { handle, name }, {}, workspace);
  };
  if (server.worker) server.link = async (account) => (await people[0]!.api("account.sign_in_link", { account })).url;
  return Object.assign(server, { setup, join, people });
}
