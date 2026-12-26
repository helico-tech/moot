import { QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { BOOT, type Boot } from "./events";
import type { Message, Page } from "./messages";
import { firstNew, markRead, nothingNew } from "./read";

const page = (ids: number[], more: Partial<Page> = {}) => ({ items: ids.map((id) => ({ id, user_id: id % 10 === 0 ? 1 : 2 }) as Message), has_older: false, has_newer: false, ...more }) as Page;

test("the first new message is somebody else's, and known only when nothing is missing before it", () => {
  expect(firstNew(page([1, 2, 3]), 1, 1)?.id).toBe(2);
  expect(firstNew(page([9, 10, 11]), 9, 1)?.id).toBe(11);
  expect(firstNew(page([1, 2]), 0, 1)?.id).toBe(1);
  expect(firstNew(page([5, 6], { has_older: true }), 3, 1)).toBeUndefined();
  expect(firstNew(page([5, 6], { has_older: true }), 5, 1)?.id).toBe(6);
  expect([nothingNew(page([1, 2]), 2, 1), nothingNew(page([1, 2]), 1, 1), nothingNew(page([1, 2], { has_newer: true }), 2, 1), nothingNew(page([5], { has_older: true }), 3, 1)]).toEqual([true, false, false, false]);
});

const sent: number[] = [];
let answer = () => Response.json({ channel_id: 1 });
beforeEach(() => {
  vi.useFakeTimers();
  sent.length = 0;
  vi.stubGlobal("fetch", async (_: string, { body }: { body: string }) => { sent.push((JSON.parse(body) as { message_id: number }).message_id); return answer(); });
});
afterEach(async () => {
  await vi.advanceTimersByTimeAsync(10_000);
  vi.useRealTimers();
  vi.unstubAllGlobals();
});
const cache = (id: number) => { const qc = new QueryClient(); qc.setQueryData(BOOT, { me: { user: { id } }, channels: [] } as unknown as Boot); return qc; };

test("a mark goes out at once, and then once a second with the newest", async () => {
  answer = () => Response.json({ channel_id: 1 });
  const qc = cache(1);
  for (const id of [3, 4, 5, 5]) markRead(qc, 1, id);
  expect(sent).toEqual([3]);
  await vi.advanceTimersByTimeAsync(990);
  expect(sent).toEqual([3]);
  await vi.advanceTimersByTimeAsync(20);
  expect(sent).toEqual([3, 5]);
  await vi.advanceTimersByTimeAsync(5000);
  expect(sent).toEqual([3, 5]);
});

test("one that does not get through goes out again, and one that is refused does not, nor in somebody else's name", async () => {
  const qc = cache(1);
  answer = () => Response.json({}, { status: 503 });
  markRead(qc, 1, 3);
  await vi.advanceTimersByTimeAsync(2900);
  expect(sent).toEqual([3]);
  answer = () => Response.json({ error: { code: "rate_limited", message: "", field: null, retry_after: 6 } }, { status: 429 });
  await vi.advanceTimersByTimeAsync(200);
  expect(sent).toEqual([3, 3]);
  answer = () => Response.json({}, { status: 403 });
  await vi.advanceTimersByTimeAsync(5800); // it said when
  expect(sent).toEqual([3, 3]);
  await vi.advanceTimersByTimeAsync(200);
  expect(sent).toEqual([3, 3, 3]);
  await vi.advanceTimersByTimeAsync(5000);
  expect(sent).toEqual([3, 3, 3]);

  answer = () => Response.json({}, { status: 503 });
  markRead(qc, 1, 4);
  await vi.advanceTimersByTimeAsync(100);
  qc.setQueryData(BOOT, cache(2).getQueryData(BOOT));
  await vi.advanceTimersByTimeAsync(5000);
  expect(sent).toEqual([3, 3, 3, 4]);
});
