import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { call, type Schema } from "@/api/client";
import { sorry, whyNone } from "@/api/failed";
import { ACCOUNT, SERVER_WARNING } from "@/app/account";
import { useNewWorkspace } from "@/app/later";
import { Page } from "@/app/Page";
import { useMine, wayBack } from "@/app/ServerShell";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { IconButton } from "@/components/ui/icon-button";
import { ListRow, ListSkeleton } from "@/components/ui/list-row";
import { Menu, MenuItem, MenuTitle } from "@/components/ui/menu";
import { toast } from "@/components/ui/toast";
import { usePasskeyAgain } from "@/features/auth/Again";
import { Ask } from "@/features/channels/Ask";
import { people } from "@/features/conversation/channels";
import { ACTIONS, HEALTH, PEOPLE, WORKSPACES } from "@/features/server/pages";
import { Content } from "@/features/settings/Content";
import { OF_SERVER } from "@/features/settings/pages";
import { openedFrom } from "@/lib/focus";
import { date } from "@/lib/format";
import { usePhone } from "@/lib/phone";
import { cn } from "@/lib/utils";

type One = Schema<"ServerWorkspace">;
const LIST = ["workspace.list"] as const;
const size = ({ people_count }: One) => people({ member_count: people_count });

/** Whom it is closed for. `mine`: whoever deletes it is one of them. */
const closed = (count: number, mine: boolean) => count === 0 || (count === 1 && mine) ? "Nobody can open it any more."
  : count === 1 ? "Its 1 person can’t open it any more, and sees that you deleted it."
    : `Its ${count} people can’t open it any more, and they see that you deleted it.`;

/** `/server/workspaces`: every workspace of the server, by name and number of people, and the way to a new one. A deleted one can be restored here until it is gone. */
export default function Workspaces() {
  const mine = useMine(), phone = usePhone(), qc = useQueryClient(), { ask: newWorkspace, dialog, waits } = useNewWorkspace({});
  const { data, error, refetch } = useQuery({ queryKey: LIST, queryFn: ({ signal }) => call("workspace.list", {}, signal) });
  const isMine = (id: number) => mine.workspaces.some((one) => one.id === id);
  // The ⋯ of a workspace: the item of its menu is gone by then.
  const opener = useRef<Element>(null), back = () => openedFrom(opener.current), again = usePasskeyAgain(mine.account.id, back);
  const [one, setOne] = useState<One>(), [asks, setAsks] = useState(false), [restoring, setRestoring] = useState<number[]>([]);
  // No event tells of it.
  const look = () => Promise.all([ACCOUNT, LIST].map((queryKey) => qc.invalidateQueries({ queryKey })));

  const remove = async ({ address }: One, still: () => boolean) => {
    await again.fresh(async () => { await call("workspace.delete", { address }); await look(); }, still, () => setAsks(false));
  };
  const restore = async ({ id, name, address }: One) => {
    setRestoring((all) => [...all, id]);
    try {
      await call("workspace.restore", { address });
      await look();
      toast(`${name} is back.`);
      // The button that was pressed is gone.
      requestAnimationFrame(() => { if (document.activeElement === document.body) document.getElementById(`workspace-${id}`)?.focus(); });
    } catch (error) {
      sorry(error);
    }
    setRestoring((all) => all.filter((one) => one !== id));
  };
  const more = (one: One) => (
    <Menu align="end" trigger={<IconButton id={`workspace-${one.id}`} icon="more" label={`More about ${one.name}`} size="sm" />}>
      {phone && <MenuTitle title={one.name} text={`/${one.address} · ${size(one)}`} />}
      <MenuItem icon="trash" danger onClick={() => { opener.current = document.getElementById(`workspace-${one.id}`); setOne(one); setAsks(true); }}>Delete</MenuItem>
    </Menu>
  );
  const open = data?.items.filter(({ deleted_at }) => deleted_at === null) ?? [], deleted = data?.items.filter(({ deleted_at }) => deleted_at !== null) ?? [];
  return (
    <Page title={WORKSPACES.name} back={wayBack(mine)}>
      <Content>
        <Button variant="primary" icon="plus" loading={waits} onClick={newWorkspace}>New workspace</Button>
        {data ? (
          <>
            {open.length > 0 && <>
              <ul aria-label="Workspaces" className="-mx-2 mt-4">
                {open.map((one) => (
                  <ListRow
                    key={one.id}
                    title={one.name}
                    text={`/${one.address} · ${size(one)}`}
                    {...(phone && isMine(one.id) && { href: `/${one.address}`, onward: true })}
                    actions={<>{!phone && isMine(one.id) && <Button size="sm" aria-label={`Open ${one.name}`} onClick={() => location.assign(`/${one.address}`)}>Open</Button>}{more(one)}</>}
                  />
                ))}
              </ul>
              <p className="mt-4 text-sm text-pretty text-muted-foreground">You see the workspaces, not what is in them. To get in, ask somebody there for an invite.</p>
            </>}
            {deleted.length > 0 && (
              <section className={cn("mt-8", open.length > 0 && "border-t pt-6")}>
                <h2 className="mb-2 text-sm font-semibold">Deleted</h2>
                <ul aria-label="Deleted" className="-mx-2">
                  {deleted.map((one) => (
                    <ListRow
                      key={one.id}
                      whole
                      title={one.name}
                      text={`/${one.address} · Deleted by @${one.deleted_by_handle} · Gone on ${date(one.gone_at!)}`}
                      actions={<Button size="sm" aria-label={`Restore ${one.name}`} loading={restoring.includes(one.id)} onClick={() => void restore(one)}>Restore</Button>}
                    />
                  ))}
                </ul>
              </section>
            )}
          </>
        ) : error ? (
          <EmptyState
            inline
            icon="warning"
            title="Can’t load the workspaces"
            text={whyNone(error)}
            action={<Button onClick={(event) => { event.currentTarget.closest("main")?.focus(); void refetch(); }}>Try again</Button>}
          />
        ) : <ListSkeleton rows={3} className="-mx-2 mt-4" />}
        {/* There is no room for the navigation. Not before the rows above it are there: it would move. */}
        {phone && (data || error) && (
          <ul className="-mx-2 mt-6">
            <ListRow title={PEOPLE.name} text="Everyone with an account on this server" to={PEOPLE.to} onward lined />
            <ListRow title={HEALTH.name} text="Disk, activity and the log" wrong={mine.server_wrong ? SERVER_WARNING : undefined} to={HEALTH.to} onward />
            <ListRow title={ACTIONS.name} text="Changes to this server" to={ACTIONS.to} onward />
            <ListRow title={OF_SERVER.name} text="For the command line or an agent, at the server" to={OF_SERVER.to} onward />
          </ul>
        )}
      </Content>
      {dialog}
      {one && (
        <Ask
          title={`Delete ${one.name}?`}
          text={`${closed(one.people_count, isMine(one.id))} For 14 days a server admin can restore it. After that its messages and files are gone for good.`}
          verb="Delete"
          open={asks}
          onClose={() => setAsks(false)}
          onYes={(still) => remove(one, still)}
          back={back}
        />
      )}
      {again.dialog}
    </Page>
  );
}
