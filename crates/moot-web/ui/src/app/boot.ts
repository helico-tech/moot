import { type QueryClient, useQuery, useQueryClient } from "@tanstack/react-query";
import { createContext, useEffect, useRef, useState } from "react";
import { matchPath, useNavigate, useOutletContext } from "react-router";
import { ApiError, call, onSignedOut, type Schema } from "@/api/client";
import { sorry } from "@/api/failed";
import { applyEvent, BOOT, type Boot, connect, readFailed, startOver, tidy } from "@/api/events";
import { markOutdated } from "@/api/report";
import { toast } from "@/components/ui/toast";
import { base, goTo, within } from "@/lib/address";
import { belongTo, forget, inUse, isOthers } from "@/lib/kept";
import { leaving as asked, letGo, stay } from "@/lib/unsaved";
import { ACCOUNT, type Mine, useAccount } from "./account";
import { type Connection, useTrouble } from "./connection";
import { tellPresence } from "./presence";

/** How it came that nobody is signed in: they chose to, nobody ever was, or it was done to them. `not here`: they are, and this workspace is not there for them. */
export type End = "left" | "nobody" | "signed out" | "not here";
/** What the sign-in page is told in the browser's history: where the person was going, and why they are not there. */
export type Way = { from: string; why: End };

export type Start = {
  /** What the server said at the start, with every event since then on it. */
  boot: Boot | undefined;
  /** Why there is nothing at the start. */
  failed: Error | null;
  /** Who is signed in, and what is new in their other workspaces: as it was a minute ago at most. */
  mine: Mine | undefined;
  askMine: () => void;
  end: End | undefined;
  connection: Connection;
  again: () => void;
  signOut: () => void;
};

/** The version of the server that this page is from: that of its first client.boot. */
let version: string | undefined;
/** The account that this page is of. */
let whose: number | undefined;

async function read(qc: QueryClient, signal: AbortSignal) {
  const ask = () => Promise.all([call("client.boot", {}, signal), call("account.show", {}, signal)]);
  let [boot, mine] = await ask();
  if (boot.me.user.handle !== mine.account.handle) [boot, mine] = await ask(); // somebody else has signed in between the two
  const { account } = mine;
  belongTo(account.id, { id: boot.workspace.id, address: base().slice(1) });
  if (whose !== undefined && whose !== account.id) return leave(); // the session behind this tab is another one since
  whose = account.id;
  version ??= boot.version;
  qc.setQueryData<Mine>(ACCOUNT, mine);
  return boot;
}

let left = false;
/**
 * Somebody else is signed in here now. Nothing of whoever was here before stays on the page, and nothing goes out in the other one's name.
 * One sign-in elsewhere comes here as several storage events, and the stream can say it too: a second reload would break off the first.
 */
function leave() {
  if (!left) {
    left = true;
    letGo();
    document.documentElement.hidden = true; // the new page can take a while to come
    location.reload();
  }
  return new Promise<never>(() => {});
}

/** Whether this page is one of that channel. */
export const isAt = (channel: number) => matchPath("/c/:channel/*", within(location.pathname) ?? "")?.params.channel === String(channel);

/** client.boot, then the stream from its seq. Called once, above every screen that reads. */
export function useStart(): Start {
  const qc = useQueryClient(), navigate = useNavigate();
  // Nobody keeps it up to date once the app's frame is gone, so it goes with it.
  const { data: boot, error, refetch } = useQuery({ queryKey: BOOT, queryFn: ({ signal }) => read(qc, signal), staleTime: Infinity, gcTime: 0 });
  const [end, setEnd] = useState<End>(), [round, setRound] = useState(0), leaving = useRef(false);
  const nowhere = error instanceof ApiError && error.status === 404;
  const ready = boot !== undefined && !end && !nowhere, stream = useRef<ReturnType<typeof connect>>(undefined);
  const { data: mine, refetch: askMine } = useAccount(ready);
  const [retryAt, setRetryAt] = useState<number>(), [outdated, setOutdated] = useState(false), trouble = useTrouble(retryAt !== undefined);
  const over = (why: End) => {
    if (leaving.current) forget();
    setEnd((before) => before ?? (leaving.current ? "left" : why));
  };

  useEffect(() => onSignedOut(() => over(qc.getQueryData(BOOT) || inUse() ? "signed out" : "nobody")), [qc]);
  useEffect(() => {
    const from = qc.getQueryData<Boot>(BOOT)?.seq; // events change the rest of it, and must not open a new connection
    if (!ready || from === undefined) return;
    let down = false;
    const presence = tellPresence();
    const goHome = () => navigate("/", { replace: true }), tell = (name: string | null) => toast(`You’re no longer in #${name}.`);
    const again = async () => {
      const gone = await startOver(qc);
      if (!gone) return;
      const here = gone.find(({ id }) => isAt(id));
      if (here) { goHome(); tell(here.name); }
      setRound((n) => n + 1);
    };
    const { stop } = stream.current = connect(from, {
      event: (event) => {
        applyEvent(qc, event);
        const me = qc.getQueryData<Boot>(BOOT)?.me.user.id;
        if (event.type === "presence" && !event.data.active_user_ids.includes(me!)) presence.away();
        if (event.type !== "member.left" || event.data.user_id !== me || !isAt(event.data.channel.id)) return;
        const { channel: { kind, name }, by_user_id } = event.data, mine = by_user_id === me;
        // Who leaves by themselves has the answer to say so, here or in another tab. Of a public channel this page still has something to show.
        if (!mine || kind !== "public") goHome();
        if (!mine) tell(name);
      },
      live: (now) => {
        setRetryAt(undefined);
        setOutdated(now !== version);
        markOutdated(now !== version);
        if (down) readFailed(qc);
        down = false;
      },
      up: presence.connected,
      lost: (at) => { down = true; presence.lost(); setRetryAt(at); },
      signedOut: (reason) => over(reason === "deactivated" ? "not here" : "signed out"),
      // Not up to date until the next connection says so.
      reset: () => { setRetryAt((at) => at ?? Date.now()); void again(); },
      others: () => void leave(),
    });
    return () => { presence.stop(); stop(); };
  }, [qc, ready, round]);
  useEffect(() => { if (ready) void tidy(qc); }, [qc, ready]);
  useEffect(() => {
    if (!ready) return;
    const changed = () => { if (isOthers()) void leave(); };
    window.addEventListener("storage", changed);
    return () => window.removeEventListener("storage", changed);
  }, [ready]);

  const signOut = async () => {
    leaving.current = true; // the stream says that it is over before the answer comes
    try {
      await call("auth.logout", {});
      over("left");
    } catch (error) {
      if (error instanceof ApiError && error.status === 401) return; // it was over already, and `onSignedOut` has heard it
      leaving.current = false;
      stay();
      sorry(error);
    }
  };
  const connection = { trouble, retryAt, outdated, tryNow: () => stream.current?.now() };
  return { boot, mine, askMine: () => void askMine(), failed: boot ? null : error, end: end ?? (nowhere ? "not here" : undefined), connection, again: () => void refetch(), signOut: () => asked(() => void signOut()) };
}

/** What signs this browser out, for a page inside the shell. */
export const SignOutContext = createContext(() => {});

/** To the sign-in page, and from there back to this one. Who chose to sign out was going nowhere. */
export const toLogin = (why: End) => {
  const { pathname, search, hash } = location;
  goTo("/login", why === "left" ? null : { from: pathname + search + hash, why } satisfies Way);
};

/** Whether somebody runs the workspace, as its owner or as an admin. Not in a role that this version does not know. */
export const runsIt = ({ role }: Schema<"User">) => role === "owner" || role === "admin";
export const isAdmin = ({ me }: Boot) => runsIt(me.user);

/** For every page that needs a sign-in: it is only shown once this is there. */
export const useBoot = () => useOutletContext<Boot>();
