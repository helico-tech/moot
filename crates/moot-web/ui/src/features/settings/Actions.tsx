import { useInfiniteQuery } from "@tanstack/react-query";
import { useState } from "react";
import { call } from "@/api/client";
import { said } from "@/api/failed";
import { Page } from "@/app/Page";
import { useMine, wayBack } from "@/app/ServerShell";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Form } from "@/components/ui/field";
import { SearchInput } from "@/components/ui/input";
import { ListRow, ListSkeleton } from "@/components/ui/list-row";
import { shortMoment } from "@/lib/format";
import { usePhone } from "@/lib/phone";
import { ACTIONS, WORKSPACES } from "@/features/server/pages";
import { Content } from "./Content";

/** A workspace and its server have separate lists and separate admins. */
function Actions({ op }: { op: "workspace.list_actions" | "server.list_actions" }) {
  const [typed, setTyped] = useState(""), [user, setUser] = useState("");
  const { data, error, refetch, hasNextPage, fetchNextPage, isFetchingNextPage, isFetchNextPageError } = useInfiniteQuery({
    queryKey: [op, user],
    queryFn: ({ pageParam, signal }) => call(op, { user: user || null, cursor: pageParam, limit: 20 }, signal),
    initialPageParam: null as string | null,
    getNextPageParam: ({ next_cursor }) => next_cursor,
    refetchOnWindowFocus: "always",
    gcTime: 0, // A channel or this list may no longer be open to the reader when they come back.
  });
  const items = data?.pages.flatMap((page) => page.items);
  return (
    <Content>
      <p className="mb-4 text-sm text-muted-foreground">{op === "server.list_actions" ? "Changes to this server" : "Changes to this workspace"} are kept for one year.</p>
      <Form className="mb-4 flex max-w-100 gap-2" onSubmit={() => { setUser(typed.trim()); return false; }}>
        <SearchInput aria-label="Handle or ID" placeholder="Handle or ID" autoCapitalize="none" spellCheck={false} value={typed} onValueChange={(value) => { setTyped(value); if (!value) setUser(""); }} />
        <Button type="submit">Filter</Button>
      </Form>
      {items && items.length > 0 && (!error || isFetchNextPageError) && (
        <ul aria-label="Actions" className="-mx-2">{items.map(({ id, at, sentence }) => <ListRow key={id} whole title={sentence} text={shortMoment(at)} />)}</ul>
      )}
      {error ? <EmptyState inline icon="warning" title="Can’t load these actions" text={said(error)} action={<Button onClick={() => void (isFetchNextPageError ? fetchNextPage() : refetch())}>Try again</Button>} />
        : !items ? <ListSkeleton className="-mx-2" />
          : !items.length ? <EmptyState inline icon="clock" title={user ? "No actions by this person" : "No actions yet"} />
            : hasNextPage && <Button className="mt-4" loading={isFetchingNextPage} onClick={() => void fetchNextPage()}>Show older actions</Button>}
    </Content>
  );
}

export const WorkspaceActions = () => <Actions op="workspace.list_actions" />;

export function ServerActions() {
  const mine = useMine(), phone = usePhone();
  return <Page title={ACTIONS.name} back={phone ? { label: "Back to workspaces", to: WORKSPACES.to } : wayBack(mine)}><Actions op="server.list_actions" /></Page>;
}
