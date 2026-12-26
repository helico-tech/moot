import { expect, test } from "vitest";
import type { Boot } from "@/api/events";
import { nextUnread } from "./channels";

/** The sidebar: the channels 1, 2, 3 and so on, with so much unread. */
const sidebar = (...unread: number[]) => ({ me: { notify: "mentions" }, channels: unread.map((unread_count, n) => ({ id: n + 1, kind: "public", archived_at: null, me: { notify: null, unread_count } })) }) as unknown as Boot;

test.each([
  ["the next one", sidebar(1, 0, 0, 1), 2, 4, 1],
  ["round the ends", sidebar(0, 1, 1, 0), 3, 2, 2],
  ["round the ends, from the first", sidebar(0, 1, 1, 0), 1, 2, 3],
  ["nothing open: from the top, or from the bottom", sidebar(1, 0, 1), undefined, 1, 3],
  ["nothing open, and the ends are read", sidebar(0, 1, 1, 0), undefined, 2, 3],
  ["one open that is not in the sidebar", sidebar(1, 0, 1), 99, 1, 3],
  ["only the open one is unread", sidebar(0, 1, 0), 2, undefined, undefined],
  ["none is unread", sidebar(0, 0), 1, undefined, undefined],
  ["none is unread, and nothing open", sidebar(0, 0), undefined, undefined, undefined],
  ["no channels", sidebar(), undefined, undefined, undefined],
])("the next unread channel: %s", (_, boot, open, down, up) => {
  const at = open === undefined ? undefined : String(open);
  expect([nextUnread(boot, at, 1)?.id, nextUnread(boot, at, -1)?.id]).toEqual([down, up]);
});
