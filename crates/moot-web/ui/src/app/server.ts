import { useQuery } from "@tanstack/react-query";
import { call } from "@/api/client";
import { INFO } from "@/api/events";

/** What the server tells everyone, signed in or not. `name` is moot's own until the workspace has one. */
export function useServer() {
  const { data, isPending } = useQuery({ queryKey: INFO, queryFn: ({ signal }) => call("server.info", {}, signal) });
  return { name: data?.name ?? "moot", version: data?.version, needsSetup: data?.needs_setup, minPassword: data?.min_password, isPending };
}
