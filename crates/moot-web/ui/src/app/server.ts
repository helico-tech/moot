import { useQuery } from "@tanstack/react-query";
import { call } from "@/api/client";

/** What the server tells everyone, signed in or not. `name` is moot's own until the workspace has one. */
export function useServer() {
  const { data, isPending } = useQuery({ queryKey: ["server.info"], queryFn: ({ signal }) => call("server.info", {}, signal) });
  return { name: data?.name ?? "moot", version: data?.version, isPending };
}
