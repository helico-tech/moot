import { useQuery } from "@tanstack/react-query";
import { useEffect } from "react";
import { call, type Output, type Schema } from "@/api/client";
import { lastWorkspace } from "@/lib/kept";
import { startPushes } from "./push";

export type Mine = Output<"account.show">;
export type MyWorkspace = Schema<"MyWorkspace">;

/** Where the cache keeps the answer of account.show. */
export const ACCOUNT = ["account.show"] as const;
const MINUTE = 60_000;

/** Who is signed in, and their workspaces with what is new in each. No event tells of other workspaces, so it is asked again when the tab is shown, and once a minute while it is. */
export function useAccount(enabled = true) {
  const answer = useQuery({
    queryKey: ACCOUNT, queryFn: ({ signal }) => call("account.show", {}, signal), enabled, staleTime: Infinity, gcTime: 0, refetchOnWindowFocus: "always", refetchInterval: MINUTE,
  });
  const id = enabled ? answer.data?.account.id : undefined;
  useEffect(() => { if (id !== undefined) void startPushes(id); }, [id]);
  return answer;
}

/** Whether a workspace has something for you, or unread. */
export const hasNews = ({ unread, mention_count }: MyWorkspace) => unread || mention_count > 0;

/** The workspace that this browser had last, of those that you are in. */
export function lastOf({ account, workspaces: { items } }: Mine) {
  const last = lastWorkspace(account.id);
  return items.find(({ address }) => address === last);
}
