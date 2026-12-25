import type { QueryClient } from "@tanstack/react-query";
import { ApiError, call } from "./client";
import { BOOT, type Boot, putPlace } from "./events";
import type { Message, Page } from "./messages";

const SECOND = 1000, AGAIN = 3000; // ms

/** The channels whose mark went out less than a second ago, or has no answer yet, and how far they are read by now. */
const marking = new Map<number, number>();
const reader = (qc: QueryClient) => qc.getQueryData<Boot>(BOOT)?.me.user.id;

/** Everything in a channel up to this message has been on the screen. The server hears it at most once a second, and once more when it did not get through. */
export function markRead(qc: QueryClient, channel: number, to: number) {
  const further = marking.get(channel);
  marking.set(channel, Math.max(further ?? 0, to));
  if (further !== undefined) return;
  const me = reader(qc);
  const next = (wait: number, failed: boolean) => setTimeout(() => {
    const now = marking.get(channel) ?? 0;
    marking.delete(channel);
    if ((failed || now > to) && reader(qc) === me) markRead(qc, channel, now); // else it would be somebody else's mark
  }, wait);
  call("channel.mark_read", { channel, message_id: to }).then(
    (place) => { putPlace(qc, place); next(SECOND, false); },
    // What the server refuses it refuses again.
    (error) => { const refused = error instanceof ApiError && error.status >= 400 && error.status < 500; next(refused ? SECOND : AGAIN, !refused); },
  );
}

/** Whether the page has all there is around a read mark, so that it can tell what is new. */
const reaches = (page: Page, mark: number) => !page.has_older || (page.items[0]?.id ?? Infinity) <= mark;

/** The first message after a read mark that somebody else wrote. */
export const firstNew = (page: Page, mark: number, me: number): Message | undefined =>
  reaches(page, mark) ? page.items.find((message) => message.id > mark && message.user_id !== me) : undefined;

/** Whether there is none, and not only none that is loaded. */
export const nothingNew = (page: Page, mark: number, me: number) => reaches(page, mark) && !page.has_newer && !firstNew(page, mark, me);
