import { useQuery } from "@tanstack/react-query";
import { call } from "@/api/client";
import { useNewWorkspace } from "@/app/later";
import { Page } from "@/app/Page";
import { PEOPLE, useMine, wayBack, WORKSPACES } from "@/app/ServerShell";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { ListRow, ListSkeleton } from "@/components/ui/list-row";
import { people } from "@/features/conversation/channels";
import { Content } from "@/features/settings/Content";
import { OF_SERVER } from "@/features/settings/pages";
import { usePhone } from "@/lib/phone";

/** `/server/workspaces`: every workspace of the server, by name and number of people, and the way to a new one. */
export default function Workspaces() {
  const mine = useMine(), phone = usePhone(), { ask: newWorkspace, dialog, waits } = useNewWorkspace({});
  const { data, error, refetch } = useQuery({ queryKey: ["workspace.list"], queryFn: ({ signal }) => call("workspace.list", {}, signal) });
  const isMine = (id: number) => mine.workspaces.some((one) => one.id === id);
  return (
    <Page title={WORKSPACES.name} back={wayBack(mine)}>
      <Content>
        <Button variant="primary" icon="plus" loading={waits} onClick={newWorkspace}>New workspace</Button>
        {data ? (
          <>
            <ul aria-label="Workspaces" className="-mx-2 mt-4">
              {data.items.map((one) => (
                <ListRow
                  key={one.id}
                  title={one.name}
                  text={`/${one.address} · ${people({ member_count: one.people_count })}`}
                  {...(phone && isMine(one.id) && { href: `/${one.address}`, onward: true })}
                  actions={!phone && isMine(one.id) && <Button size="sm" aria-label={`Open ${one.name}`} onClick={() => location.assign(`/${one.address}`)}>Open</Button>}
                />
              ))}
            </ul>
            <p className="mt-4 text-sm text-pretty text-muted-foreground">You see the workspaces, not what is in them. To get in, ask somebody there for an invite.</p>
          </>
        ) : error ? (
          <EmptyState
            inline
            icon="warning"
            title="Can’t load the workspaces"
            text="Check your connection and try again."
            action={<Button onClick={(event) => { event.currentTarget.closest("main")?.focus(); void refetch(); }}>Try again</Button>}
          />
        ) : <ListSkeleton rows={3} className="-mx-2 mt-4" />}
        {/* There is no room for the navigation. Not before the rows above it are there: it would move. */}
        {phone && (data || error) && (
          <ul className="-mx-2 mt-6">
            <ListRow title={PEOPLE.name} text="Everyone with an account on this server" to={PEOPLE.to} onward lined />
            <ListRow title={OF_SERVER.name} text="For the command line or an agent, at the server" to={OF_SERVER.to} onward />
          </ul>
        )}
      </Content>
      {dialog}
    </Page>
  );
}
