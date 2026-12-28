import { useEffect, useState } from "react";
import { Navigate, useLocation, useNavigate } from "react-router";
import { ApiError } from "@/api/client";
import { NO_ANSWER, whyNone } from "@/api/failed";
import { Button } from "@/components/ui/button";
import { ListRow } from "@/components/ui/list-row";
import { Toasts } from "@/components/ui/toast";
import { Card } from "@/features/auth/Card";
import { SignedInAs, SignOut } from "@/features/auth/SignOut";
import { goTo } from "@/lib/address";
import { date } from "@/lib/format";
import { inUse } from "@/lib/kept";
import { hasNews, lastOf, type Mine, type MyWorkspace, openOf, useAccount } from "./account";
import { useBackCloses } from "./back";
import type { Way } from "./boot";
import { useNewWorkspace } from "./later";

/** What the way from `NoWorkspace` says to `/`. */
type FromNowhere = { nowhere?: true };

/**
 * Where `/` leads. Nowhere when there is something to choose, or when the last one was deleted: the list says what happened to it. `nowhere`: somebody
 * comes from the page of a workspace that is not there. It can be any of the deleted ones.
 */
function wayOn(mine: Mine, nowhere = false) {
  const last = lastOf(mine), open = openOf(mine);
  return (nowhere ? open.length < mine.workspaces.length : last && last.deleted_at !== null) ? undefined : open.length === 1 ? open[0] : last;
}

const goneText = ({ name, deleted_by_handle, gone_at }: MyWorkspace) => `${name} was deleted by @${deleted_by_handle}. A server admin can restore it until ${date(gone_at!)}.`;

/** `/`: on to the workspace that this browser had last, or to the only one. Else the list of yours, or that there is none. */
export function Entrance() {
  const { data, error, isFetching, refetch } = useAccount(), { ask: newWorkspace, dialog, waits } = useNewWorkspace({});
  const all = data?.workspaces ?? [], isOpen = ({ deleted_at }: MyWorkspace) => deleted_at === null;
  // The first answer says where to go. After that somebody is looking at the list: what comes later is only news in it.
  const [to, setTo] = useState<string | null>(), from = useLocation().state as FromNowhere | null, navigate = useNavigate();
  if (data && to === undefined) setTo(wayOn(data, from?.nowhere)?.address ?? null);
  useEffect(() => { if (to) goTo(`/${to}`); }, [to]);
  useBackCloses();

  // Who was signed in here is told that it is over.
  if (error instanceof ApiError && error.status === 401) return <Navigate to="/login" replace state={data || inUse() ? { from: "/", why: "signed out" } satisfies Way : null} />;
  if (!data) return error && <CantAsk why={error} again={() => void refetch()} loading={isFetching} />;
  if (to !== null) return null;

  const { account } = data, none = !all.some(isOpen), make = account.server_admin && (
    <div className="flex flex-col gap-2">
      <Button variant={none ? "primary" : "secondary"} size="lg" icon="plus" className="w-full" loading={waits} onClick={newWorkspace}>New workspace</Button>
      {/* Where a deleted one can be restored. The other way there is in the menu of a workspace, and there may be none. */}
      <Button variant="ghost" size="lg" icon="settings" className="w-full" onClick={() => void navigate("/server")}>Server settings</Button>
    </div>
  );
  // In the order of the names, those that can be opened first.
  const list = all.length > 0 && (
    <ul aria-label="Your workspaces" className="-mx-2 -mt-2 mb-6">
      {all.filter(isOpen).map((one) => <ListRow key={one.id} title={one.name} text={`/${one.address}`} href={`/${one.address}`} news={{ unread: hasNews(one), count: one.mention_count }} onward />)}
      {all.filter((one) => !isOpen(one)).map((one) => <li key={one.id} className="mx-2 border-t py-3 text-sm text-pretty wrap-anywhere text-muted-foreground first:border-t-0">{goneText(one)}</li>)}
    </ul>
  );
  if (none && !make) return <Card title="You’re in no workspace" text="Ask somebody for an invite.">{list}<SignOut /></Card>;
  return (
    <Card title={none ? "You’re in no workspace" : "Your workspaces"} text={none && "Make a workspace, or ask somebody for an invite."}>
      {list}
      {make}
      <SignedInAs name={account.name} />
      {dialog}
      <Toasts className="fixed inset-x-0 top-[calc(8px+env(safe-area-inset-top))]" />
    </Card>
  );
}

/** In place of a page of the server, when that did not say who is signed in. */
export const CantAsk = ({ why, again, loading }: { why: unknown; again: () => void; loading: boolean }) => (
  <Card title="Can’t load your messages" text={whyNone(why, NO_ANSWER)}><Button size="lg" className="w-full" loading={loading} onClick={again}>Try again</Button></Card>
);

/** In place of a workspace that is not there for you. The server does not say why. */
export const NoWorkspace = () => (
  <Card title="There’s no workspace here for you" text="The address may be wrong, you were taken out of it, or it was deleted.">
    <Button variant="primary" size="lg" className="w-full" onClick={() => goTo("/", { nowhere: true } satisfies FromNowhere)}>Go to your workspaces</Button>
  </Card>
);
