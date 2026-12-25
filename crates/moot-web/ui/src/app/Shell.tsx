import { useEffect, useRef } from "react";
import { Navigate, Outlet, useLocation, useMatch, useOutletContext } from "react-router";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Toasts } from "@/components/ui/toast";
import { ConversationSkeleton } from "@/features/conversation/ConversationSkeleton";
import { SettingsNav } from "@/features/settings/SettingsNav";
import { Sidebar } from "@/features/sidebar/Sidebar";
import { usePhone } from "@/lib/phone";
import { type End, type Start, useStart, type Way } from "./boot";
import { Page } from "./Page";
import { useServer } from "./server";

/** The frame of every page: the sidebar and the main area. A phone shows one of them at a time, and its home page is the sidebar. The window itself never scrolls. */
export function Shell() {
  const { pathname } = useLocation(), phone = usePhone(), { name } = useServer();
  const inSettings = useMatch("/settings") !== null;
  const start = useStart(), { boot, failed, end } = start;
  const list = phone && pathname === "/" && !failed && !end;
  const frame = useRef<HTMLDivElement>(null);

  // A new page takes the focus with it, or it would be lost with what was pressed. Unless the page has put it somewhere itself.
  const at = useRef<string>(undefined);
  useEffect(() => {
    if (at.current === pathname) return;
    const first = at.current === undefined;
    if (first && pathname === "/" && !phone) return; // it goes on to a conversation, and nobody has pressed anything
    at.current = pathname;
    const main = frame.current?.querySelector("main");
    if (!first && !main?.contains(document.activeElement)) main?.focus();
  }, [pathname, phone]);

  useEffect(() => { if (list) document.title = name; }, [list, name]);

  // Whoever was signed in goes, wherever they are. A page that needs no sign-in stays for who is not.
  if (end && boot) return <ToLogin why={end} />;
  return (
    <div ref={frame} className="flex h-dvh overflow-hidden bg-sidebar pt-[env(safe-area-inset-top)] pr-[env(safe-area-inset-right)] pl-[env(safe-area-inset-left)]">
      {!phone && !end && <div className="w-64 shrink-0 border-r">{inSettings ? <SettingsNav /> : <Sidebar start={start} />}</div>}
      <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
        {list ? <main aria-label={name} tabIndex={-1} className="min-h-0 flex-1 outline-none"><Sidebar start={start} /></main> : <Outlet context={start} />}
        <Toasts className="absolute inset-x-0 top-15" />
      </div>
    </div>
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
