import type { InfiniteData, QueryClient } from "@tanstack/react-query";
import type { Output, Schema } from "./client";

/** Where the cache keeps what a search found, with what was looked for behind it. */
export const SEARCH = ["search.messages"] as const;

export type Found = InfiniteData<Output<"search.messages">, string | undefined>;

/** An edit or a delete, in what was found too: a page of results can stay open for long, and one comes back to it. */
export const patchFound = (qc: QueryClient, message: Schema<"Message">) =>
  void qc.setQueriesData<Found>({ queryKey: SEARCH }, (found) => found?.pages.some(({ items }) => items.some(({ id }) => id === message.id)) ? {
    ...found,
    pages: found.pages.map((page) => ({ ...page, items: page.items.flatMap((one) => (one.id !== message.id ? [one] : message.deleted_at === null ? [message] : [])) })),
  } : undefined);
