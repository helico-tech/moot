import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { useOutletContext } from "react-router";
import { ApiError, call } from "@/api/client";
import { applyEvent, BOOT, type Boot, connect } from "@/api/events";

export type Start = {
  /** What the server said at the start, with every event since then on it. */
  boot: Boot | undefined;
  failed: boolean;
  signedOut: boolean;
  again: () => void;
};

/** client.boot, then the stream from its seq. Called once, above every screen that reads. */
export function useStart(): Start {
  const qc = useQueryClient();
  // Nobody keeps it up to date once the app's frame is gone, so it goes with it.
  const { data: boot, error, refetch } = useQuery({ queryKey: BOOT, queryFn: ({ signal }) => call("client.boot", {}, signal), staleTime: Infinity, gcTime: 0 });
  const [ended, setEnded] = useState(false), [round, setRound] = useState(0);
  const signedOut = ended || (error instanceof ApiError && error.status === 401);
  const ready = boot !== undefined && !signedOut;
  useEffect(() => {
    const from = qc.getQueryData<Boot>(BOOT)?.seq; // events change the rest of it, and must not open a new connection
    if (!ready || from === undefined) return;
    return connect(from, {
      event: (event) => applyEvent(qc, event),
      signedOut: () => setEnded(true),
      // Boot first, the lists after it: a list read before boot's seq can miss a message for good.
      reset: () => void qc.refetchQueries({ queryKey: BOOT }).then(() => {
        void qc.invalidateQueries({ predicate: ({ queryKey }) => queryKey[0] !== BOOT[0] });
        setRound((n) => n + 1);
      }),
    });
  }, [qc, ready, round]);
  return { boot, failed: !boot && error !== null, signedOut, again: () => void refetch() };
}

/** For every page that needs a sign-in: it is only shown once this is there. */
export const useBoot = () => useOutletContext<Boot>();
