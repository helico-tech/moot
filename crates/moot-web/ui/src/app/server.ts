import { useQuery } from "@tanstack/react-query";
import { callWithHeaders } from "@/api/client";

/** Where the cache keeps the answer of server.info. */
export const INFO = ["server.info"] as const;

/** What the server tells everyone, signed in or not. */
export function useServer(enabled = true) {
  const { data, isPending, isFetching, isError } = useQuery({
    queryKey: INFO, enabled,
    queryFn: async ({ signal }) => {
      const { data, headers } = await callWithHeaders("server.info", {}, signal);
      return { ...data, deployment: headers.get("Moot-Deployment") };
    },
  });
  // A previous reply is not a receipt for the deployment someone just made.
  const deployment = !isFetching && !isError ? data?.deployment : undefined;
  const cloudflare = data && Boolean(data.deployment); // the host stays the same while the receipt refreshes
  return { needsSetup: data?.needs_setup, openAt: data?.open_url, provider: data?.provider ?? undefined, demo: data?.demo, cloudflare, deployment, isPending };
}
