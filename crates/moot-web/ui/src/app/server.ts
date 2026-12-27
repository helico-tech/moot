import { useQuery } from "@tanstack/react-query";
import { call } from "@/api/client";

/** Where the cache keeps the answer of server.info. */
export const INFO = ["server.info"] as const;

/** What the server tells everyone, signed in or not. */
export function useServer() {
  const { data, isPending } = useQuery({ queryKey: INFO, queryFn: ({ signal }) => call("server.info", {}, signal) });
  return { needsSetup: data?.needs_setup, openAt: data?.open_url, provider: data?.provider ?? undefined, demo: data?.demo, isPending };
}
