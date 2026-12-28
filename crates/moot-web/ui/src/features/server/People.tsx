import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { call, type Schema } from "@/api/client";
import { whyNone } from "@/api/failed";
import { ACCOUNT, type Mine } from "@/app/account";
import { Page } from "@/app/Page";
import { useMine, wayBack } from "@/app/ServerShell";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { IconButton } from "@/components/ui/icon-button";
import { SearchInput } from "@/components/ui/input";
import { ListRow, ListSkeleton } from "@/components/ui/list-row";
import { Menu, MenuItem, MenuTitle } from "@/components/ui/menu";
import { Tag } from "@/components/ui/tag";
import { usePasskeyAgain } from "@/features/auth/Again";
import { SignInLink } from "@/features/auth/SignInLink";
import { Ask } from "@/features/channels/Ask";
import { PEOPLE, WORKSPACES } from "@/features/server/pages";
import { Content } from "@/features/settings/Content";
import { useFinder } from "@/lib/find";
import { openedFrom } from "@/lib/focus";
import { usePhone } from "@/lib/phone";

type Person = Schema<"ServerAccount">;
type What = "link" | "admin" | "no admin";
const LIST = ["account.list"] as const;

/** Everybody with an account, and what the workspaces are called. */
async function read(signal: AbortSignal) {
  const workspaces = call("workspace.list", {}, signal), all: Person[] = [];
  let cursor: string | null | undefined;
  do {
    const page = await call("account.list", { limit: 1000, cursor: cursor ?? null }, signal);
    all.push(...page.items);
    cursor = page.next_cursor;
  } while (cursor);
  return { people: all.sort((a, b) => a.name.localeCompare(b.name)), names: new Map((await workspaces).items.map(({ address, name }) => [address, name])) };
}

/** `/server/people`: everybody with an account on this server, a sign-in link for whoever lost their passkeys, and who runs the server. */
export default function People() {
  const mine = useMine(), phone = usePhone(), qc = useQueryClient(), { contains } = useFinder(), [typed, setTyped] = useState("");
  const { data, error, refetch } = useQuery({ queryKey: LIST, queryFn: ({ signal }) => read(signal) });
  // The ⋯ of somebody: an item of its menu is gone by then.
  const opener = useRef<Element>(null), back = () => openedFrom(opener.current), { fresh, dialog } = usePasskeyAgain(mine.account.id, back);
  const [one, setOne] = useState<Schema<"Account">>(), [ask, setAsk] = useState<What>(), [link, setLink] = useState<{ url: string; of: Schema<"Account"> }>(), [shows, setShows] = useState(false);
  const away = () => setAsk(undefined);

  // It is said whose link it is from what it was made for, and not from who was asked about last.
  const makeLink = async (of: Schema<"Account">, still: () => boolean) => {
    const made = await fresh(() => call("account.sign_in_link", { account: of.handle }), still, away);
    if (made) { setLink({ url: made.url, of }); setShows(true); }
  };
  const setAdmin = ({ id, handle }: Schema<"Account">, server_admin: boolean, still: () => boolean) => fresh(async () => {
    const account = await call("account.set_admin", { account: handle, server_admin });
    qc.setQueryData<typeof data>(LIST, (old) => old && { ...old, people: old.people.map((one) => (one.id === id ? { ...one, ...account } : one)) });
    if (id === mine.account.id) qc.setQueryData<Mine>(ACCOUNT, (old) => old && { ...old, account }); // these pages are not there for you any more
  }, still, away);

  const wanted = typed.trim(), found = data?.people.filter(({ name, handle }) => contains(name, wanted) || contains(`@${handle}`, wanted)) ?? [];
  const admins = data?.people.filter(({ server_admin }) => server_admin).length;
  // shortcut: draws everybody, draw those in view when a server has more than a thousand people
  const row = (account: Person) => {
    const { id, name, handle, server_admin, workspace_addresses } = account, places = workspace_addresses.flatMap((address) => data?.names.get(address) ?? []);
    const where = places.length > 0 ? places.sort((a, b) => a.localeCompare(b)).join(", ") : "In no workspace";
    const asks = (what: What) => () => { opener.current = document.getElementById(`account-${id}`); setOne(account); setAsk(what); };
    return (
      <ListRow
        key={id}
        title={name}
        tags={server_admin && <Tag>Server admin</Tag>}
        text={`@${handle} · ${where}`}
        actions={
          <Menu align="end" trigger={<IconButton id={`account-${id}`} icon="more" label={`More about ${name}`} size="sm" />}>
            {phone && <MenuTitle title={name} text={`@${handle} · ${where}`} />}
            <MenuItem icon="link" onClick={asks("link")}>Make a sign-in link</MenuItem>
            {!server_admin ? <MenuItem icon="user" onClick={asks("admin")}>Make server admin</MenuItem>
              // Without one nobody could make another.
              : admins !== 1 && <MenuItem icon="user" onClick={asks("no admin")}>No longer server admin</MenuItem>}
          </Menu>
        }
      />
    );
  };
  const firstOf = (account?: Schema<"Account">) => account?.name.split(" ")[0], first = firstOf(one), whose = firstOf(link?.of);
  return (
    <Page title={PEOPLE.name} back={phone ? { label: "Back to workspaces", to: WORKSPACES.to } : wayBack(mine)}>
      <Content>
        <SearchInput aria-label="Find someone" placeholder="Find someone" value={typed} onValueChange={setTyped} className="max-w-100" />
        {!data ? error ? (
          <EmptyState
            inline
            icon="warning"
            title="Can’t load these people"
            text={whyNone(error)}
            action={<Button onClick={(event) => { event.currentTarget.closest("main")?.focus(); void refetch(); }}>Try again</Button>}
          />
        ) : <ListSkeleton className="-mx-2 mt-4" /> : found.length > 0 ? <ul aria-label="People" className="-mx-2 mt-4">{found.map(row)}</ul>
          : <EmptyState inline icon="search" title={`Nobody matches “${wanted}”`} />}
      </Content>
      {one && (
        <>
          <Ask
            title={`Make a sign-in link for ${one.name}?`}
            text={`Whoever opens it is signed in as ${first}, in every workspace ${first} is in. Give it to ${first} and nobody else. It works once, for one hour. It stops when you sign out.`}
            verb="Create link"
            safe
            open={ask === "link"}
            onClose={away}
            onYes={(still) => makeLink(one, still)}
            back={back}
          />
          <Ask
            title={`Make ${one.name} a server admin?`}
            text="Server admins make and delete workspaces, and make sign-in links. With such a link one can sign in as anybody here."
            verb="Make server admin"
            safe
            open={ask === "admin"}
            onClose={away}
            onYes={(still) => setAdmin(one, true, still)}
            back={back}
          />
          <Ask
            title={`Take server admin away from ${one.name}?`}
            text="Every sign-in link that nobody has used yet stops working. Make new ones."
            verb="Take away"
            open={ask === "no admin"}
            onClose={away}
            onYes={(still) => setAdmin(one, false, still)}
            back={back}
          />
          <SignInLink
            title={`Sign-in link for ${link?.of.name}`}
            text={`It works once, for one hour. Whoever opens it is signed in as ${whose}.`}
            care={`Give it to ${whose} and nobody else.`}
            open={shows}
            url={link?.url}
            onClose={() => setShows(false)}
            back={back}
          />
        </>
      )}
      {dialog}
    </Page>
  );
}
