import { expect, test } from "vitest";
import { type Channel, nextUnread } from "./channels";

/** The sidebar: the channels 1, 2, 3 and so on, with so much unread. */
const sidebar = (...unread: number[]) => unread.map((unread_count, n) => ({ id: n + 1, me: { unread_count } }) as Channel);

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
])("the next unread channel: %s", (_, all, open, down, up) => {
  expect([nextUnread(all, open, 1)?.id, nextUnread(all, open, -1)?.id]).toEqual([down, up]);
});
