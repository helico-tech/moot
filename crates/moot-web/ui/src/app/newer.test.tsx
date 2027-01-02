import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router";
import { beforeAll, expect, test, vi } from "vitest";
import type { Schema } from "@/api/client";
import { applyEvent, BOOT, type Boot, type Event } from "@/api/events";

/* A server that is newer than this page can say what the page does not know: contract.md, section 1, "What can be added". The page passes over it, and shows the rest. */

const user = (id: number, name: string, more: Partial<Schema<"User">> = {}): Schema<"User"> => ({
  id, kind: "human", handle: name.toLowerCase(), name, role: "member", status: "", avatar_url: null, created_at: 1, deactivated_at: null, ...more,
});
const channel = (id: number, name: string | null, more: Partial<Schema<"Channel">> = {}): Schema<"Channel"> => ({
  id, kind: "public", name, topic: "", created_by: 1, created_at: 1, archived_at: null, member_count: 2, member_ids: null, last_message_id: 5, last_message_at: 5,
  me: { channel_id: id, last_read_id: 5, notify: "default", unread_count: 0, mention_count: 0, unread_thread_ids: [], counted_to: 5 }, ...more,
});
const guest = user(1, "Sanne", { role: "guest" }), robot = user(2, "Robo", { kind: "assistant" });
const loud = { ...channel(1, "x").me!, channel_id: 4, notify: "weekends", unread_count: 1 };
const boot: Boot = {
  me: { user: guest, notify: "digest" },
  workspace: { id: 1, address: "test", name: "Stroopwafel Software", general_channel_id: 1, created_at: 1 },
  users: [guest, robot],
  channels: [channel(1, "general"), channel(2, "on-air", { kind: "broadcast" }), channel(3, null, { kind: "huddle", member_ids: [1, 2] }), channel(4, "plans", { me: loud }), channel(5, null, { kind: "dm", member_ids: [1, 2] })],
  active_user_ids: [1, 2], seq: 5, version: "9.0.0", max_message: 8000, max_upload: 1,
};
// Without a browser React asks for what a server would show, and moot has none that draws pages.
vi.mock("react", async (real) => ({ ...await real<typeof import("react")>(), useSyncExternalStore: (_: unknown, now: () => unknown) => now() }));

/** Parts of the app want a window as soon as they are there. */
beforeAll(() => {
  const target = new EventTarget(), list = Object.assign(new EventTarget(), { matches: false });
  vi.stubGlobal("window", Object.assign(target, { matchMedia: () => list }));
  vi.stubGlobal("matchMedia", () => list);
  vi.stubGlobal("document", Object.assign(new EventTarget(), { documentElement: { dataset: {} }, hidden: false }));
});

test("a kind, a role, a level and a type of event that nobody knows here: the rest is shown", async () => {
  const { Sidebar } = await import("@/features/sidebar/Sidebar"), { isAdmin } = await import("./boot"), { isPrivate, levelOf } = await import("@/features/conversation/channels");
  const qc = new QueryClient(), none = () => {};
  qc.setQueryData<Boot>(BOOT, boot);
  const later = (type: string, data: object) => applyEvent(qc, { seq: 6, at: 1, type, data } as unknown as Event);
  later("huddle.started", { channel_id: 3 });
  later("channel.pinned", { channel: channel(1, "general"), message_id: 5 });
  expect(qc.getQueryData(BOOT)).toEqual(boot);
  later("channel.updated", { channel: channel(2, "off-air", { kind: "broadcast" }) });

  const now = qc.getQueryData<Boot>(BOOT)!, ask = Object.assign(none, {});
  const page = renderToStaticMarkup(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/c/1"]}>
        <Sidebar start={{ boot: now, failed: false, mine: undefined, askMine: none, again: none, signOut: none } as never} open={none} invite={ask} newChannel={ask} newMessage={ask} newWorkspace={ask} waits={undefined} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  const text = page.replace(/<[^>]*>/g, "|");
  for (const shown of ["Stroopwafel Software", "general", "off-air", "plans", "Robo", "Sanne"]) expect(text).toContain(`|${shown}|`);
  expect(text).not.toMatch(/null|undefined/);
  // It is careful with what it does not know: nobody takes the channel for one that everybody can read, or a guest for an admin.
  expect(now.channels.map(isPrivate)).toEqual([false, true, true, false, false]);
  expect(isAdmin(now)).toBe(false);
  expect(now.channels.map((one) => levelOf(one, now))).toEqual(Array(5).fill("mentions"));
});
