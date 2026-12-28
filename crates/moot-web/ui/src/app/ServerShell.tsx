import { useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { Outlet, useLocation, useOutletContext } from "react-router";
import { ApiError, onSignedOut } from "@/api/client";
import { NavItem } from "@/components/ui/nav-item";
import { SectionLabel } from "@/components/ui/section-label";
import { Toasts } from "@/components/ui/toast";
import { fetchServer } from "@/features/server/pages";
import { OF_SERVER } from "@/features/settings/pages";
import { goTo } from "@/lib/address";
import { inUse } from "@/lib/kept";
import { usePhone } from "@/lib/phone";
import { ACCOUNT, homeOf, type Mine, useAccount } from "./account";
import { useBackCloses } from "./back";
import { toLogin } from "./boot";
import { CantAsk } from "./Entrance";
import { NoPage } from "./NotFound";
import { usePageFocus } from "./pageFocus";
import { Pane } from "./Pane";

/** The way back from the server's settings: to the workspace that one came from, or to `/` when one is in none. */
export function wayBack(mine: Mine) {
  const to = homeOf(mine), address = `/${to?.address ?? ""}`;
  return { label: to ? `Back to ${to.name}` : "Back", to: address, leave: () => goTo(address) };
}

/** The frame of the server's settings: their navigation and the page. Whoever is no server admin finds only their own page here. */
export function ServerShell() {
  const qc = useQueryClient(), { data, error, isFetching, refetch } = useAccount(), phone = usePhone(), { pathname } = useLocation();
  useEffect(() => onSignedOut(() => toLogin(qc.getQueryData(ACCOUNT) || inUse() ? "signed out" : "nobody")), [qc]);
  useBackCloses();
  usePageFocus();
  useEffect(fetchServer, []);

  if (!data) return error && !(error instanceof ApiError && error.status === 401) && <CantAsk why={error} again={() => void refetch()} loading={isFetching} />;
  if (!data.account.server_admin && !pathname.startsWith("/account")) return <NoPage />;
  return (
    <div className="flex h-(--screen) overflow-hidden bg-sidebar pt-[env(safe-area-inset-top)] pr-[env(safe-area-inset-right)] pl-[env(safe-area-inset-left)]">
      {!phone && <div className="w-64 shrink-0 border-r"><Pane as="h2"><ServerNav mine={data} /></Pane></div>}
      <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
        <Pane whole><Outlet context={data} /></Pane>
        <Toasts className="absolute inset-x-0 top-15" />
      </div>
    </div>
  );
}

/** Who is signed in, for the pages in it. */
export const useMine = () => useOutletContext<Mine>();

export const WORKSPACES = { name: "Workspaces", to: "/server/workspaces" };
export const ACTIONS = { name: "Who did what", to: "/server/actions" };
export const PEOPLE = { name: "People", to: "/server/people" };

function ServerNav({ mine }: { mine: Mine }) {
  const { pathname } = useLocation(), { label, leave } = wayBack(mine);
  const page = (page: { name: string; to: string }) => <NavItem key={page.to} {...page} selected={pathname === page.to} />;
  return (
    <nav aria-label="Server settings" className="h-full overflow-y-auto px-2 py-3">
      <NavItem icon="chevron-left" name={label} onClick={leave} />
      {mine.account.server_admin && <><SectionLabel>Server</SectionLabel>{[WORKSPACES, PEOPLE, ACTIONS].map(page)}</>}
      <SectionLabel>You</SectionLabel>
      {page(OF_SERVER)}
    </nav>
  );
}
