import { useEffect, useRef } from "react";
import { Navigate, Outlet, useLocation, useMatch, useNavigationType, useOutletContext } from "react-router";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Toasts } from "@/components/ui/toast";
import { ConversationSkeleton } from "@/features/conversation/ConversationSkeleton";
import { forYou } from "@/features/conversation/channels";
import { SettingsNav } from "@/features/settings/SettingsNav";
import { Sidebar } from "@/features/sidebar/Sidebar";
import { focusPage } from "@/lib/focus";
import { useNarrow, usePhone } from "@/lib/phone";
import { cn } from "@/lib/utils";
import { type End, isAdmin, type Start, useBoot, useStart, type Way } from "./boot";
import { ConnectionContext, hasBar } from "./connection";
import { useUnreadKeys } from "./unreadKeys";
import { NotFound } from "./NotFound";
import { Page } from "./Page";
import { Pane } from "./Pane";
import { useServer } from "./server";
import { ForYou, titled, useDot } from "./title";

/** Whether what had the focus is gone. */
function lost() {
  const { activeElement: on, body } = document;
  return on === body || !on?.checkVisibility({ visibilityProperty: true });
}

/** The frame of every page: the sidebar and the main area. A phone shows one of them at a time, and its home page is the sidebar. The window itself never scrolls. */
export function Shell() {
  const { pathname } = useLocation(), how = useNavigationType(), phone = usePhone(), narrow = useNarrow(), { name } = useServer();
  const inSettings = useMatch("/settings/*") !== null;
  const start = useStart(), { boot, failed, end, connection } = start;
  useUnreadKeys(boot);
  const list = phone && pathname === "/" && !failed && !end;
  const frame = useRef<HTMLDivElement>(null);

  /** What is in front: a right pane, or the page. */
  const front = () => frame.current?.querySelector("aside") ?? frame.current?.querySelector("main");

  // A new page takes the focus with it, or it would be lost with what was pressed. Unless the page has put it somewhere itself.
  const at = useRef<string>(undefined), pressed = useRef(false);
  useEffect(() => {
    if (at.current === pathname) return;
    const first = at.current === undefined;
    if (first && pathname === "/" && !phone) return; // it goes on to a conversation, and nobody has pressed anything
    at.current = pathname;
    if (!first && how !== "REPLACE") pressed.current = true;
    const page = front();
    if (first || !page) return;
    // When an address gives way to another one, as a channel's name does to its id, nobody has gone anywhere.
    const takes = pressed.current || lost();
    pressed.current = false;
    if (takes && !page.contains(document.activeElement)) focusPage(page);
  }, [pathname, how, phone]);

  // What had the focus can be gone when the window crosses to another layout, such as the way back. The other way back is the first thing in front.
  const layout = `${phone} ${narrow}`, was = useRef(layout);
  useEffect(() => {
    if (was.current === layout) return;
    was.current = layout;
    if (lost()) front()?.focus();
  }, [layout]);

  const count = boot ? forYou(boot) : 0;
  useEffect(() => { if (list) document.title = titled(name, count); }, [list, name, count]);
  useDot(count > 0);

  // Whoever was signed in goes, wherever they are. A page that needs no sign-in stays for who is not.
  if (end && boot) return <ToLogin why={end} />;
  return (
    <ConnectionContext value={connection}><ForYou value={count}>
      <div ref={frame} className="flex h-dvh overflow-hidden bg-sidebar pt-[env(safe-area-inset-top)] pr-[env(safe-area-inset-right)] pl-[env(safe-area-inset-left)]">
        {!phone && !end && <div className="w-64 shrink-0 border-r"><Pane as="h2">{inSettings ? <SettingsNav boot={boot} /> : <Sidebar start={start} />}</Pane></div>}
        <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
          {list ? <main aria-label={name} tabIndex={-1} className="min-h-0 flex-1 outline-none"><Pane><Sidebar start={start} /></Pane></main> : <Pane whole><Outlet context={start} /></Pane>}
          <Toasts className={cn("absolute inset-x-0", hasBar(connection) ? "top-24" : "top-15")} />
        </div>
      </div>
    </ForYou></ConnectionContext>
  );
}

/** To the sign-in page, and from there back to this one. Who chose to sign out was going nowhere. */
function ToLogin({ why }: { why: End }) {
  const { pathname, search, hash } = useLocation();
  return <Navigate to="/login" replace state={why === "left" ? null : { from: pathname + search + hash, why } satisfies Way} />;
}

/** Around the pages that need a sign-in and what the server says at the start: `useBoot` has it for them. */
export function Booted() {
  const { boot, failed, end, again } = useOutletContext<Start>();
  if (end) return <ToLogin why={end} />;
  if (boot) return <Outlet context={boot} />;
  return (
    <Page>
      {failed ? (
        <EmptyState
          as="h1"
          icon="warning"
          title="Can’t load your messages"
          text="moot didn’t answer."
          // The button goes, and the focus would go with it.
          action={<Button onClick={(event) => { event.currentTarget.closest("main")?.focus(); again(); }}>Try again</Button>}
        />
      ) : <ConversationSkeleton />}
    </Page>
  );
}

/** Around the pages for admins. For everyone else they are not there, and they go at once when somebody stops being one. */
export function Admins() {
  const boot = useBoot();
  return isAdmin(boot) ? <Outlet context={boot} /> : <NotFound />;
}
