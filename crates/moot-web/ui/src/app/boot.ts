import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useOutletContext } from "react-router";
import { ApiError, call, onSignedOut, words } from "@/api/client";
import { applyEvent, BOOT, type Boot, connect } from "@/api/events";
import { toast } from "@/components/ui/toast";
import { forget, inUse } from "@/lib/kept";

/** How it came that nobody is signed in: they chose to, nobody ever was, or it was done to them. */
export type End = "left" | "nobody" | "signed out" | "deactivated";
/** What the sign-in page is told in the browser's history: where the person was going, and why they are not there. */
export type Way = { from: string; why: End };

export type Start = {
  /** What the server said at the start, with every event since then on it. */
  boot: Boot | undefined;
  failed: boolean;
  end: End | undefined;
  again: () => void;
  signOut: () => void;
};

/** client.boot, then the stream from its seq. Called once, above every screen that reads. */
export function useStart(): Start {
  const qc = useQueryClient();
  // Nobody keeps it up to date once the app's frame is gone, so it goes with it.
  const { data: boot, error, refetch } = useQuery({ queryKey: BOOT, queryFn: ({ signal }) => call("client.boot", {}, signal), staleTime: Infinity, gcTime: 0 });
  const [end, setEnd] = useState<End>(), [round, setRound] = useState(0), leaving = useRef(false);
  const ready = boot !== undefined && !end;
  const over = (why: End) => {
    if (leaving.current) forget();
    setEnd((before) => before ?? (leaving.current ? "left" : why));
  };

  useEffect(() => onSignedOut(() => over(qc.getQueryData(BOOT) || inUse() ? "signed out" : "nobody")), [qc]);
  useEffect(() => {
    const from = qc.getQueryData<Boot>(BOOT)?.seq; // events change the rest of it, and must not open a new connection
    if (!ready || from === undefined) return;
    return connect(from, {
      event: (event) => applyEvent(qc, event),
      signedOut: (reason) => over(reason === "deactivated" ? reason : "signed out"),
      // Boot first, the lists after it: a list read before boot's seq can miss a message for good.
      reset: () => void qc.refetchQueries({ queryKey: BOOT }).then(() => {
        void qc.invalidateQueries({ predicate: ({ queryKey }) => queryKey[0] !== BOOT[0] });
        setRound((n) => n + 1);
      }),
    });
  }, [qc, ready, round]);

  const signOut = async () => {
    leaving.current = true; // the stream says that it is over before the answer comes
    try {
      await call("auth.logout", {});
      over("left");
    } catch (error) {
      if (error instanceof ApiError && error.status === 401) return; // it was over already, and `onSignedOut` has heard it
      leaving.current = false;
      toast(words(error), { kind: "error" });
    }
  };
  return { boot, failed: !boot && error !== null, end, again: () => void refetch(), signOut: () => void signOut() };
}

/** Whether you run the workspace, as its owner or as an admin. */
export const isAdmin = ({ me }: Boot) => me.user.role !== "member";

/** For every page that needs a sign-in: it is only shown once this is there. */
export const useBoot = () => useOutletContext<Boot>();
