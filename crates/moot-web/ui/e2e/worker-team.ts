import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import type { TestServer } from "./host";
import { Passkey } from "./passkey";
import type { Serve } from "./server";

/** The days of the tests that have the team: today, and the one that the searches are on. */
export const DAYS = [undefined, "1773325800000"];
const folder = (teams: string, day = "today") => path.join(teams, day);

/** For a test on the Worker that wants the team: the folder to copy, and everybody's passkey. `worker-setup.ts` has made them. */
export function teamOf({ kind, env }: Serve) {
  const teams = process.env.MOOT_E2E_TEAMS;
  if (!teams || kind !== "team") return;
  const day = folder(teams, env?.MOOT_TEST_NOW), keys = JSON.parse(readFileSync(path.join(day, "keys.json"), "utf8")) as [string, ReturnType<Passkey["copy"]>][];
  return { data: path.join(day, "data"), keys: new Map(keys.map(([handle, key]) => [handle, Passkey.from(key)])) };
}

/** Where a team for this day goes, and what it is handed with. */
export function saveTeam(teams: string, day: string | undefined, keys: Map<string, Passkey>) {
  const to = folder(teams, day);
  mkdirSync(to, { mode: 0o700 });
  writeFileSync(path.join(to, "keys.json"), JSON.stringify([...keys].map(([handle, key]) => [handle, key.copy()])), { mode: 0o600 });
  return path.join(to, "data");
}

// Only the binary has --demo. Make the people, permissions and conversations the specs use
// (moot-server/src/demo.rs) through the public Worker, including a passkey for each person.
export async function harbourBikes(server: TestServer, searchDate?: string) {
  const mia = await server.setup(), tom = await server.join("tom", "Tom Becker"), priya = await server.join("priya", "Priya Nair");
  const jonas = await server.join("jonas", "Jonas Weber"), aiko = await server.join("aiko", "Aiko Tanaka 田中愛子");
  const others = [
    ["sam", "Sam O'Neill"], ["lucia", "Lucía Fernández"], ["omar", "عمر حداد"], ["lee", "Lee"],
    ["maximiliane-hohenberg", "Maximiliane von Hohenberg-Lichtenstein"], ["noor", "Noor de Vries"],
  ] as const;
  for (const [handle, name] of others) await server.join(handle, name);
  await mia.api("user.set_role", { user: "tom", role: "admin" });
  await mia.api("workspace.create", { name: "Canal Rowing Club", address: "canal-rowing" });
  await mia.in("/canal-rowing")("user.update", { name: "Mia (cox)" });
  await mia.api("channel.update", { channel: 1, topic: "News for everyone at Harbour Bikes." });
  await tom.api("channel.create", { name: "workshop" });
  await tom.api("channel.create", { name: "website", topic: "The shop’s pages, prices and texts" });
  await jonas.api("channel.create", { name: "deploys" });
  await aiko.api("channel.create", { name: "photography", topic: "Pictures of bikes, and how to take them" });
  await aiko.api("channel.add_member", { channel: "photography", user: "sam" });
  await priya.api("channel.join", { channel: "photography" });
  await mia.api("channel.create", { name: "random", topic: "Anything that has nothing to do with bikes" });
  await mia.api("channel.create", { name: "money", kind: "private" });
  await mia.api("channel.create", { name: "customer-support-and-warranty-claims-europe-2026" });
  await mia.api("channel.create", { name: "ideas" });
  await tom.api("channel.create", { name: "summer-fair-2025" });
  await tom.api("channel.archive", { channel: "summer-fair-2025" });
  for (const channel of ["website", "workshop", "deploys"]) await mia.api("channel.join", { channel });
  await mia.api("webhook.create", { kind: "incoming", name: "Workshop bot", channel: "deploys" });
  for (const [channel, users] of [
    ["general", ["workshop-bot"]], ["website", ["priya", "jonas", "lucia"]], ["money", ["tom", "lucia"]],
    ["random", ["tom", "priya", "jonas", "aiko", "sam", "lucia", "omar", "lee", "maximiliane-hohenberg", "workshop-bot"]],
  ] as const) for (const user of users) await mia.api("channel.add_member", { channel, user });
  for (const users of [["noor"], ["priya", "jonas"]]) {
    const { id } = await mia.api("dm.open", { users });
    await mia.api("message.send", { channel: id, text: "See you at the shop." });
    if (users.includes("priya")) await priya.api("channel.mark_read", { channel: id });
  }
  await mia.api("user.deactivate", { user: "noor" });
  await priya.api("user.update", { status: "At the workshop" });
  const face = await mia.upload("me.png", "image/png", readFileSync(new URL("../../../moot-server/demo/mia.png", import.meta.url)));
  await mia.api("user.update", { avatar_id: face.id });
  if (searchDate) {
    await server.restart({ MOOT_TEST_NOW: String(Number(searchDate) - 16 * 86400000) });
    await tom.api("message.send", { channel: "workshop", text: "The red frame is ready" });
    await server.restart();
  }
  await tom.api("message.send", { channel: 1, text: "New frame in the shop" });
  for (let n = 1; n <= 105; n++) await mia.api("message.send", { channel: 1, text: `${n % 3 ? "Order" : "Frame"} ${n}\n\nReady to collect` });
  for (const channel of [1, "workshop"]) await mia.api("channel.mark_read", { channel });
  await mia.api("channel.set_notify", { channel: "random", notify: "none" });
  await priya.api("message.send", { channel: "random", text: "Lunch?" });
  await mia.api("message.send", { channel: "money", text: "Invoice received" });
  await mia.api("message.send", { channel: "money", text: "Paid" });
  await mia.api("message.send", { channel: "deploys", text: "Ready" });
  await jonas.api("message.send", { channel: "deploys", text: "Published" });
  const dm = await mia.api("dm.open", { users: ["tom"] });
  await tom.api("message.send", { channel: dm.id, text: "Shall we open?" });
  await priya.api("message.send", { channel: "website", text: "@mia the prices are up" });
  await priya.api("channel.mark_read", { channel: "website" });
  // Age the tokens and open invitations as in the demo; a recent call has a different label.
  const now = Number(searchDate ?? Date.now());
  await server.restart({ MOOT_TEST_NOW: String(now - 3 * 3600000) });
  for (const [name, may] of [["laptop", "write"], ["stock-count script", "read"], ["clean-up", "manage"]] as const) {
    const { secret } = await mia.api("token.create", { name, may, ...(may === "manage" && { manage_days: 7 }) });
    if (may === "read") continue;
    const used = await fetch(server.at("/api/v1/client.boot"), { method: "POST", headers: { authorization: `Bearer ${secret}`, "content-type": "application/json" }, body: "{}" });
    if (!used.ok) throw Error("The team token was not accepted");
    await used.arrayBuffer();
  }
  await tom.api("invite.create", { days: 6 });
  await priya.api("invite.create", { days: 1, max_uses: 1 });
  await server.restart();
  await tom.api("webhook.create", { kind: "outgoing", url: "https://status.harbour-bikes.example/receive" });
}
