import { useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { call, type Schema, words } from "@/api/client";
import { applyEvent } from "@/api/events";
import { ACCOUNT, type Mine } from "@/app/account";
import { isAdmin, useBoot } from "@/app/boot";
import { useInvite } from "@/app/later";
import { Avatar } from "@/components/ui/avatar";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { IconButton } from "@/components/ui/icon-button";
import { SearchInput } from "@/components/ui/input";
import { ListRow } from "@/components/ui/list-row";
import { Menu, MenuItem, MenuLine, MenuNote, MenuTitle } from "@/components/ui/menu";
import { Tag } from "@/components/ui/tag";
import { toast } from "@/components/ui/toast";
import { nothingOver, usePasskeyAgain } from "@/features/auth/Again";
import { Ask } from "@/features/channels/Ask";
import { useOpenDirect } from "@/features/people/direct";
import { useFinder } from "@/lib/find";
import { openedFrom } from "@/lib/focus";
import { usePhone } from "@/lib/phone";
import { Content } from "./Content";

type Person = Schema<"User">;
type Role = Schema<"Role">;
const ROLES = [["admin", "Admin", "Make admin"], ["owner", "Owner", "Make owner"], ["member", undefined, "Make member"]] as const;

/** What somebody made as an admin ends when they are none any more, and does not come back with them. */
const STOPS = "Bots whose token they made, and webhooks they made, stop until an admin makes new ones.";

/** The control of somebody's row that does something to them. */
const moreOf = (id: number) => document.getElementById(`person-${id}`);

/** `/settings/people`: who is in this workspace. Admins say who runs it, and who is in it no more. Nothing here is about an account. */
export function People() {
  const boot = useBoot(), { me: { user: me }, users, workspace } = boot, admin = isAdmin(boot), phone = usePhone(), qc = useQueryClient();
  const { contains } = useFinder(), [typed, setTyped] = useState(""), { ask: invite, dialog, waits } = useInvite({}), find = useOpenDirect();
  const [busy, setBusy] = useState<string>(), [asked, setAsked] = useState<Person>(), [asks, setAsks] = useState<"out" | "owner" | "member">(), moves = useRef<{ id: number; out: boolean }>(undefined);
  const answered = () => setAsks(undefined), { account } = qc.getQueryData<Mine>(ACCOUNT)!, changed = useRef(0), { fresh, dialog: again } = usePasskeyAgain(account.id, () => openedFrom(moreOf(changed.current)));

  // Whom I take out or let in goes to the other list, with the answer or with the event before it, and the focus was in the row that they had.
  useEffect(() => {
    const { id, out } = moves.current ?? {};
    if (id === undefined || users.some((one) => one.id === id && (one.deactivated_at !== null) !== out)) return;
    if (document.activeElement === document.body) moreOf(id)?.focus();
    moves.current = undefined;
  }, [users]);

  /** The answer is what the event says, which comes before it or after it. */
  const put = (user: Person) => applyEvent(qc, { type: "user.updated", at: 0, data: { user } });
  /** One thing at a time. */
  const press = async (what: string, run: () => Promise<unknown>) => {
    if (busy !== undefined) return;
    setBusy(what);
    try { await run(); } catch (error) { toast(words(error), { kind: "error" }); }
    setBusy(undefined);
  };
  const write = ({ id }: Person) => press(`write ${id}`, async () => (await find([id]))?.());
  const move = async (id: number, out: boolean) => {
    moves.current = { id, out };
    try { put(await (out ? call("user.deactivate", { user: id, sure: true }) : call("user.reactivate", { user: id }))); } catch (error) { moves.current = undefined; throw error; }
  };
  const setRole = ({ id }: Person, role: Role, still: () => boolean, away: () => void) => {
    changed.current = id;
    return fresh(async () => put(await call("user.set_role", { user: id, role })), still, away);
  };
  const makeAdmin = (user: Person) => press(`role ${user.id}`, () => setRole(user, "admin", nothingOver, () => setBusy(undefined))); // while it asks, nothing is under way
  const letIn = ({ id }: Person) => press(`in ${id}`, () => move(id, false));

  const wanted = typed.trim(), found = users.filter(({ name, handle }) => contains(name, wanted) || contains(`@${handle}`, wanted)).sort((a, b) => a.name.localeCompare(b.name));
  const active = found.filter(({ deactivated_at }) => deactivated_at === null), gone = admin ? found.filter(({ deactivated_at }) => deactivated_at !== null) : [];
  /** An admin does nothing to an owner. */
  const beneath = ({ role }: Person) => admin && (me.role === "owner" || role !== "owner");
  const askFor = (user: Person, what: typeof asks) => () => { setAsked(user); setAsks(what); };
  const more = (user: Person, items: ReactNode) => (
    <Menu align="end" trigger={<IconButton id={`person-${user.id}`} icon="more" label={`More about ${user.name}`} size="sm" loading={busy === `role ${user.id}`} />}>
      {phone && <MenuTitle title={user.name} text={`@${user.handle}`} />}
      {items}
    </Menu>
  );
  // shortcut: draws everybody, draw those in view when a workspace has more than a thousand people
  const row = (user: Person) => {
    // What a bot may do is on the page of the bots.
    const { id, name, handle, role, kind } = user, mine = id === me.id, runs = !mine && kind === "human" && beneath(user), tag = ROLES.find(([one]) => one === role)?.[1];
    return (
      <ListRow
        key={id}
        start={<Avatar user={user} />}
        title={name}
        tags={kind === "bot" ? <Tag>Bot</Tag> : tag && <Tag>{tag}</Tag>}
        text={`@${handle}`}
        actions={!mine && (
          <>
            {!phone && <Button size="sm" aria-label={`Message ${name}`} loading={busy === `write ${id}`} onClick={() => void write(user)}>Message</Button>}
            {(phone || runs) && more(user, (
              <>
                {phone && <MenuItem icon="comment" onClick={() => void write(user)}>Message</MenuItem>}
                {runs && (
                  <>
                    {ROLES.filter(([one]) => one !== role && (one !== "owner" || me.role === "owner")).map(([one, , label]) => <MenuItem key={one} icon="user" onClick={one === "admin" ? () => void makeAdmin(user) : askFor(user, one)}>{label}</MenuItem>)}
                    <MenuNote>With a new role, their Manage tokens can only write.</MenuNote>
                    <MenuLine />
                    <MenuItem icon="ban" danger onClick={askFor(user, "out")}>Deactivate</MenuItem>
                  </>
                )}
              </>
            ))}
            {/* The place of ⋯, so that all of "Message" stand below each other. */}
            {!phone && admin && !runs && <span className="size-7" />}
          </>
        )}
      />
    );
  };
  const goneRow = (user: Person) => (
    <ListRow
      key={user.id}
      start={<Avatar user={user} />}
      title={user.name}
      tags={user.kind === "bot" && <Tag>Bot</Tag>}
      text={`@${user.handle}`}
      actions={beneath(user) && <Button id={`person-${user.id}`} size="sm" aria-label={`Reactivate ${user.name}`} loading={busy === `in ${user.id}`} onClick={() => void letIn(user)}>Reactivate</Button>}
    />
  );
  return (
    <Content>
      <Button variant="primary" icon="plus" loading={waits} onClick={invite}>Invite people</Button>
      <SearchInput aria-label="Find someone" placeholder="Find someone" value={typed} onValueChange={setTyped} className="mt-4 max-w-100" />
      {active.length > 0 && <ul aria-label="People" className="-mx-2 mt-4">{active.map(row)}</ul>}
      {gone.length > 0 && (
        <section className="mt-8 border-t pt-6">
          <h2 className="text-sm font-semibold">Deactivated</h2>
          <p className="mt-1 mb-2 text-sm text-muted-foreground">Whoever comes back is a member.</p>
          <ul aria-label="Deactivated" className="-mx-2">{gone.map(goneRow)}</ul>
        </section>
      )}
      {active.length + gone.length === 0 && <EmptyState inline icon="search" title={`Nobody matches “${wanted}”`} />}
      {dialog}
      {again}
      {asked && (
        <>
          <Ask
            title={`Deactivate ${asked.name}?`}
            text={(
              <>
                They can’t open {workspace.name} until you reactivate them. Other workspaces they are in stay open to them. Their messages stay.
                <span className="mt-3 block">Open invite links stop working, so make new ones. {STOPS}</span>
                {/* Who is one is only for the server to say. */}
                <span className="mt-3 block">If they are a server admin, they can still get in with a sign-in link. {account.server_admin ? "Take that away first, in Server settings, People." : "Ask a server admin to take that away first."}</span>
              </>
            )}
            verb="Deactivate"
            open={asks === "out"}
            onClose={answered}
            onYes={() => move(asked.id, true)}
            back={() => openedFrom(moreOf(asked.id))}
          />
          <Ask
            title={`Make ${asked.name} a member?`}
            text={`They no longer run ${workspace.name}. ${STOPS}`}
            verb="Make member"
            open={asks === "member"}
            onClose={answered}
            onYes={async (still) => { await setRole(asked, "member", still, answered); }}
            back={() => openedFrom(moreOf(asked.id))}
          />
          <Ask
            title={`Make ${asked.name} an owner?`}
            text="An owner can do everything you can, also change your role or deactivate you."
            verb="Make owner"
            safe
            open={asks === "owner"}
            onClose={answered}
            onYes={async (still) => { await setRole(asked, "owner", still, answered); }}
            back={() => openedFrom(moreOf(asked.id))}
          />
        </>
      )}
    </Content>
  );
}
