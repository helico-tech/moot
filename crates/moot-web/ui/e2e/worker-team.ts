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
export async function stroopwafelSoftware(server: TestServer, searchDate?: string) {
  const sanne = await server.setup(), daan = await server.join("daan", "Daan Visser"), priya = await server.join("priya", "Priya Nair");
  const bram = await server.join("bram", "Bram Jansen"), aiko = await server.join("aiko", "Aiko Tanaka 田中愛子");
  const others = [
    ["sam", "Sam O'Neill"], ["fleur", "Fleur Daniëls"], ["omar", "عمر حداد"], ["lee", "Lee"],
    ["jeroen-van-oldenbarnevelt", "Jeroen van Oldenbarnevelt-Hoogendoorn"], ["noor", "Noor el Amrani"],
  ] as const;
  for (const [handle, name] of others) await server.join(handle, name);
  await sanne.api("user.set_role", { user: "daan", role: "admin" });
  await sanne.api("workspace.create", { name: "Canal Rowing Club", address: "canal-rowing" });
  await sanne.in("/canal-rowing")("user.update", { name: "Sanne (cox)" });
  await sanne.api("channel.update", { channel: 1, topic: "News for everyone at Stroopwafel Software." });
  await daan.api("channel.create", { name: "platform", topic: "What the app runs on: servers, database and tests" });
  await daan.api("channel.create", { name: "website", topic: "Our pages, prices and texts" });
  await bram.api("channel.create", { name: "deploys" });
  await aiko.api("channel.create", { name: "design", topic: "How the app looks: pages, icons and colours" });
  await aiko.api("channel.add_member", { channel: "design", user: "sam" });
  await priya.api("channel.join", { channel: "design" });
  await sanne.api("channel.create", { name: "random", topic: "Anything that has nothing to do with work" });
  await sanne.api("channel.create", { name: "money", kind: "private" });
  await sanne.api("channel.create", { name: "customer-support-and-refund-requests-europe-2026" });
  await sanne.api("channel.create", { name: "ideas" });
  await daan.api("channel.create", { name: "hackathon-2025" });
  await daan.api("channel.archive", { channel: "hackathon-2025" });
  for (const channel of ["website", "platform", "deploys"]) await sanne.api("channel.join", { channel });
  await sanne.api("webhook.create", { kind: "incoming", name: "Deploys", channel: "deploys" });
  await sanne.api("user.update", { user: "deploys", handle: "deploys-bot" });
  for (const [channel, users] of [
    ["general", ["deploys-bot"]], ["website", ["priya", "bram", "fleur"]], ["money", ["daan", "fleur"]],
    ["random", ["daan", "priya", "bram", "aiko", "sam", "fleur", "omar", "lee", "jeroen-van-oldenbarnevelt", "deploys-bot"]],
  ] as const) for (const user of users) await sanne.api("channel.add_member", { channel, user });
  for (const users of [["noor"], ["priya", "bram"]]) {
    const { id } = await sanne.api("dm.open", { users });
    await sanne.api("message.send", { channel: id, text: "See you at the office." });
    if (users.includes("priya")) await priya.api("channel.mark_read", { channel: id });
  }
  await sanne.api("user.deactivate", { user: "noor" });
  await priya.api("user.update", { status: "In the office" });
  const face = await sanne.upload("me.png", "image/png", readFileSync(new URL("../../../moot-server/demo/sanne.png", import.meta.url)));
  await sanne.api("user.update", { avatar_id: face.id });
  if (searchDate) {
    await server.restart({ MOOT_TEST_NOW: String(Number(searchDate) - 16 * 86400000) });
    await daan.api("message.send", { channel: "platform", text: "The export works again" });
    await server.restart();
  }
  await daan.api("message.send", { channel: 1, text: "The export is on staging" });
  for (let n = 1; n <= 105; n++) await sanne.api("message.send", { channel: 1, text: `${n % 3 ? "Invoice" : "Export"} ${n}\n\nReady to test` });
  for (const channel of [1, "platform"]) await sanne.api("channel.mark_read", { channel });
  await sanne.api("channel.set_notify", { channel: "random", notify: "none" });
  await priya.api("message.send", { channel: "random", text: "Lunch?" });
  await sanne.api("message.send", { channel: "money", text: "Invoice received" });
  await sanne.api("message.send", { channel: "money", text: "Paid" });
  await sanne.api("message.send", { channel: "deploys", text: "Ready" });
  await bram.api("message.send", { channel: "deploys", text: "Published" });
  const dm = await sanne.api("dm.open", { users: ["daan"] });
  await daan.api("message.send", { channel: dm.id, text: "Shall we publish it?" });
  await priya.api("message.send", { channel: "website", text: "@sanne the prices are up" });
  await priya.api("channel.mark_read", { channel: "website" });
  // Age the tokens and open invitations as in the demo; a recent call has a different label.
  const now = Number(searchDate ?? Date.now());
  await server.restart({ MOOT_TEST_NOW: String(now - 3 * 3600000) });
  for (const [name, may] of [["laptop", "write"], ["daily report", "read"], ["clean-up", "manage"]] as const) {
    const { secret } = await sanne.api("token.create", { name, may, ...(may === "manage" && { manage_days: 7 }) });
    if (may === "read") continue;
    const used = await fetch(server.at("/api/v1/client.boot"), { method: "POST", headers: { authorization: `Bearer ${secret}`, "content-type": "application/json" }, body: "{}" });
    if (!used.ok) throw Error("The team token was not accepted");
    await used.arrayBuffer();
  }
  await daan.api("invite.create", { days: 6 });
  await priya.api("invite.create", { days: 1, max_uses: 1 });
  await server.restart();
  await daan.api("webhook.create", { kind: "outgoing", url: "https://status.stroopwafel.example/receive" });
}
