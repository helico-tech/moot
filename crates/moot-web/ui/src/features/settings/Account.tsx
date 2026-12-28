import { type QueryKey, useQuery, useQueryClient } from "@tanstack/react-query";
import { type MouseEvent, type ReactNode, use, useRef, useState } from "react";
import { ApiError, call, type Output, type Schema } from "@/api/client";
import { said, sorry, whyNone } from "@/api/failed";
import { makePasskey } from "@/api/passkey";
import { ACCOUNT, type Mine, useAccount } from "@/app/account";
import { SignOutContext, useBoot } from "@/app/boot";
import { useServer } from "@/app/server";
import { Button } from "@/components/ui/button";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { EmptyState } from "@/components/ui/empty-state";
import { Field, Form } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { IconButton } from "@/components/ui/icon-button";
import { Input } from "@/components/ui/input";
import { ListRow, ListSkeleton } from "@/components/ui/list-row";
import { Menu, MenuItem, MenuLine, MenuNote, MenuTitle } from "@/components/ui/menu";
import { Tag } from "@/components/ui/tag";
import { TextLink } from "@/components/ui/text-link";
import { toast } from "@/components/ui/toast";
import { nothingOver, usePasskeyAgain } from "@/features/auth/Again";
import { usePress } from "@/features/auth/press";
import { leaveFor } from "@/features/auth/provider";
import { SignInLink } from "@/features/auth/SignInLink";
import { Ask } from "@/features/channels/Ask";
import { deviceName } from "@/lib/device";
import { openedFrom } from "@/lib/focus";
import { lastUsed, shortMoment } from "@/lib/format";
import { usePhone } from "@/lib/phone";
import { useStill } from "@/lib/still";
import { Content } from "./Content";
import { OF_SERVER } from "./pages";

type Passkey = Schema<"Passkey">;
type Session = Schema<"Session">;

const PASSKEYS = ["passkey.list"] as const, SESSIONS = ["auth.list_sessions"] as const;
const HOUR = 3_600_000;
/** So long after a row has gone nothing else is signed out: the second press of a double click finds the next row in its place. */
const SETTLES = 500;

/** `/settings/account`: what is the same in all workspaces of whoever is here. */
export function Account() {
  const passkeys = useList<Passkey>(PASSKEYS, (signal) => call("passkey.list", {}, signal));
  const sessions = useList<Session>(SESSIONS, (signal) => call("auth.list_sessions", {}, signal));
  const { provider, isPending } = useServer(), mine = useAccount(false).data, connected = mine?.connected ?? false, works = passkeys.data?.items.some(({ works_here }) => works_here) ?? false;
  return (
    <Content>
      <p className="mb-6 text-sm text-muted-foreground">The same in all your workspaces.</p>
      <Handle />
      <Passkeys list={passkeys} connected={connected} />
      {/* Nobody knows how high the passkeys will be: what stands below them would jump when they come. */}
      {passkeys.data && provider && <Provider name={provider} connected={connected} works={works} />}
      {passkeys.isFetched && !isPending && <Sessions list={sessions} />}
      {passkeys.isFetched && sessions.isFetched && !isPending && mine && mine.sign_in_links.length > 0 && (
        <section className="mt-8 border-t pt-6">
          <h2 className="mb-2 text-sm font-semibold">Sign-in links made for you</h2>
          <p className="mb-2 text-sm text-muted-foreground">Anyone with one of these links could sign in as you. This list is kept for one year.</p>
          <ul className="-mx-2">{mine.sign_in_links.map(({ at, by_name }, index) => (
            <ListRow key={index} whole title={by_name ? `Made by ${by_name}` : "Made on the server’s command line"} text={shortMoment(at)} />
          ))}</ul>
        </section>
      )}
    </Content>
  );
}

function Handle() {
  const { handle } = useBoot().me.user, qc = useQueryClient();
  const [typed, setTyped] = useState<string>(), [wrong, setWrong] = useState<string>(), [failure, setFailure] = useState<ReactNode>(), [sending, setSending] = useState(false);
  // What stands there is the handle again: it changes along when it is changed in another tab.
  if (typed === handle) setTyped(undefined);
  const text = typed ?? handle;

  const save = async () => {
    setFailure(undefined);
    setWrong(text.trim() ? undefined : "Enter a handle.");
    if (!text.trim()) return false;
    setSending(true);
    try {
      // The new one comes to every page as an event, to this one too.
      const account = await call("account.update", { handle: text });
      qc.setQueryData<Mine>(ACCOUNT, (mine) => mine && { ...mine, account });
      setTyped((now) => (now === text ? account.handle : now)); // else somebody typed on meanwhile
      toast("Saved.");
    } catch (error) {
      if (error instanceof ApiError && error.field) setWrong(error.message);
      else setFailure(said(error));
    }
    setSending(false);
    return false; // it can be sent again
  };

  return (
    <Form onSubmit={save} className="flex max-w-100 flex-col gap-4">
      {failure && <FormNotice kind="error">{failure}</FormNotice>}
      <Field label="Handle" hint={`You are @${handle} in all your workspaces.`} error={wrong}>
        <Input prefix="@" autoComplete="username" autoCapitalize="none" spellCheck={false} value={text} onValueChange={setTyped} />
      </Field>
      <Button type="submit" variant="primary" loading={sending} className="self-start">Save</Button>
    </Form>
  );
}

/** What goes with a way in. */
const SIGNS_OUT = <>You can’t sign in with it any more, and you are signed out everywhere but here. Your unused <span className="whitespace-nowrap">sign-in</span> links and your access tokens of the server stop working too. Access tokens of a workspace go on working. Look at them in each workspace.</>;

/** No event tells of these lists: they are read again when the tab is shown. */
const useList = <T,>(queryKey: QueryKey, read: (signal: AbortSignal) => Promise<{ items: T[] }>) =>
  useQuery({ queryKey, queryFn: ({ signal }) => read(signal), refetchOnWindowFocus: "always" });

type List<T> = ReturnType<typeof useList<T>>;
type GroupProps<T> = { title: string; of: List<T>; /** What could not be loaded. */ what: string; row: (one: T, all: T[]) => ReactNode; children?: ReactNode };

/** A heading, and the rows below it. */
function Group<T>({ title, of: { data, error, refetch }, what, row, children }: GroupProps<T>) {
  return (
    <section className="mt-8 border-t pt-6">
      <h2 className="mb-2 text-sm font-semibold">{title}</h2>
      {data ? <ul aria-label={title} className="-mx-2">{data.items.map((one) => row(one, data.items))}</ul> : error ? (
        <EmptyState
          inline
          icon="warning"
          title={`Can’t load ${what}`}
          text={whyNone(error)}
          action={<Button onClick={(event) => { event.currentTarget.closest("main")?.focus(); void refetch(); }}>Try again</Button>}
        />
      ) : <ListSkeleton rows={2} className="-mx-2" />}
      {data && children}
    </section>
  );
}

function Passkeys({ list, connected }: { list: List<Passkey>; /** With the login provider: a way in without one. */ connected: boolean }) {
  const qc = useQueryClient(), phone = usePhone(), account = qc.getQueryData<Mine>(ACCOUNT)!.account.id;
  const { press, notice, restart, busy } = usePress();
  // What was pressed. An item of a menu is gone by then, and the button of its menu had the focus before.
  const opener = useRef<Element>(null), back = () => openedFrom(opener.current), { fresh, dialog } = usePasskeyAgain(account, back);
  const [link, setLink] = useState<string>(), [shows, setShows] = useState(false), [making, setMaking] = useState(false);
  const [one, setOne] = useState<Passkey>(), [ask, setAsk] = useState<"rename" | "remove">();
  const readAgain = async () => { await Promise.all([PASSKEYS, SESSIONS].map((queryKey) => qc.invalidateQueries({ queryKey }))); };

  /** Makes a link that signs another device in. */
  const add = async ({ currentTarget }: MouseEvent) => {
    opener.current = currentTarget;
    restart();
    setMaking(true);
    try {
      const made = await fresh(() => call("account.sign_in_link", {}), nothingOver, () => setMaking(false)); // while it asks, nothing is under way
      if (made) { setLink(made.url); setShows(true); }
      void readAgain(); // a passkey that was asked for is that of this device now
    } catch (error) {
      sorry(error);
    }
    setMaking(false);
  };
  /** Whoever came in by a link has no passkey for the next time. */
  const make = ({ currentTarget }: MouseEvent) => {
    opener.current = currentTarget;
    void press(async (asking) => {
      const start = await fresh(() => call("passkey.start", {}), nothingOver, restart);
      if (!start) return;
      await call("passkey.finish", await asking(makePasskey(start)));
      opener.current?.closest("main")?.focus({ preventScroll: true }); // the button goes, and the focus would go with it
      await readAgain();
    }).then((done) => { if (done) restart(); }); // else the notice says why not
  };
  const remove = (one: Passkey, still: () => boolean) => fresh(async () => {
    await call("passkey.delete", { passkey_id: one.id });
    await readAgain();
  }, still, () => setAsk(undefined));

  const row = (one: Passkey, all: Passkey[]) => {
    const text = one.works_here ? lastUsed(one.last_used_at) : `Does not work here. Made at ${one.host}.`;
    // One that works here is always left.
    const last = !all.some(({ id, works_here }) => works_here && id !== one.id);
    const asks = (what: "rename" | "remove") => () => { opener.current = document.getElementById(`passkey-${one.id}`); setOne(one); setAsk(what); };
    return (
      <ListRow
        key={one.id}
        title={one.name}
        tags={one.current && <Tag>This device</Tag>}
        text={text}
        actions={
          <Menu align="end" trigger={<IconButton id={`passkey-${one.id}`} icon="more" label={`More about ${one.name}`} size="sm" />}>
            {phone && <MenuTitle title={one.name} text={text} />}
            <MenuItem icon="edit" onClick={asks("rename")}>Rename</MenuItem>
            {last ? <MenuNote>This is your last passkey here. Add another one first.</MenuNote> : <><MenuLine /><MenuItem icon="trash" danger onClick={asks("remove")}>Remove</MenuItem></>}
          </Menu>
        }
      />
    );
  };
  return (
    <Group title="Passkeys" of={list} what="your passkeys" row={row}>
      <div className="mt-4 flex flex-col gap-4">
        {notice}
        {list.data && !connected && !list.data.items.some(({ works_here }) => works_here) && <p className="text-sm text-pretty text-muted-foreground">Make a passkey, so that you can sign in here again.</p>}
        <div className="flex flex-wrap gap-2">
          {!list.data?.items.some(({ current }) => current) && <Button icon="key" loading={busy !== undefined} onClick={make}>{busy === "browser" ? "Look at your browser…" : "Make a passkey here"}</Button>}
          <Button icon="device" loading={making} onClick={(event) => void add(event)}>Add a device</Button>
        </div>
      </div>
      <SignInLink
        title="Add a device"
        text="Open this link on the other device. It signs you in there once, within one hour."
        care="Send it only to yourself: whoever opens it is you."
        open={shows}
        url={link}
        onClose={() => { setShows(false); void readAgain(); }} // the other device may be in by now
        back={back}
      />
      {one && (
        <>
          <Rename key={one.id} one={one} open={ask === "rename"} onClose={() => setAsk(undefined)} back={back} />
          <Ask
            title={`Remove “${one.name}”?`}
            text={SIGNS_OUT}
            verb="Remove"
            open={ask === "remove"}
            onClose={() => setAsk(undefined)}
            onYes={(still) => remove(one, still)}
            back={back}
          />
        </>
      )}
      {dialog}
    </Group>
  );
}

type ProviderProps = { name: string; connected: boolean; /** Whether there is a passkey that works here. */ works: boolean };

/** The login provider of this server, if it has one. */
function Provider({ name, connected, works }: ProviderProps) {
  const qc = useQueryClient(), account = qc.getQueryData<Mine>(ACCOUNT)!.account.id, { press, notice, restart, busy, waits } = usePress();
  const button = useRef<HTMLButtonElement>(null), back = () => button.current, { fresh, dialog } = usePasskeyAgain(account, back), [asks, setAsks] = useState(false);

  const connect = () => void press(async () => {
    const start = await fresh(() => call("provider.start", { to: location.pathname }), nothingOver, restart);
    if (start) leaveFor(start);
    else restart();
  });
  const disconnect = (still: () => boolean) => fresh(async () => {
    await call("provider.disconnect", {});
    qc.setQueryData<Mine>(ACCOUNT, (mine) => mine && { ...mine, connected: false });
    await qc.invalidateQueries({ queryKey: SESSIONS });
  }, still, () => setAsks(false));

  const title = `Sign in with ${name}`;
  return (
    <section aria-label={title} className="mt-8 border-t pt-6">
      <h2 className="mb-4 text-sm font-semibold wrap-anywhere">{title}</h2>
      <div className="flex flex-col items-start gap-4">
        {notice}
        <p className="text-sm text-pretty text-muted-foreground">
          {!connected ? "Connect your account there, and you can sign in with it too." : works ? "Your account is connected." : "Your account is connected. To disconnect it, make a passkey first. Without one you could not get back in."}
        </p>
        {connected ? works && <Button ref={button} onClick={() => setAsks(true)}>Disconnect</Button>
          : <Button ref={button} loading={busy !== undefined} disabled={waits} onClick={connect}>Connect</Button>}
      </div>
      <Ask
        title={`Disconnect ${name}?`}
        text={SIGNS_OUT}
        verb="Disconnect"
        open={asks}
        onClose={() => setAsks(false)}
        onYes={disconnect}
        back={back}
      />
      {dialog}
    </section>
  );
}

type RenameProps = { one: Passkey; open: boolean; onClose: () => void; back: () => Element | null };

function Rename({ one, open, onClose, back }: RenameProps) {
  const qc = useQueryClient(), [typed, setTyped] = useState<string>(), [wrong, setWrong] = useState<ReactNode>(), [sending, setSending] = useState(false);
  const text = typed ?? one.name, [was, setWas] = useState(open), waits = useStill(open);
  // It starts anew each time that it opens.
  if (was !== open) {
    setWas(open);
    if (open) { setTyped(undefined); setWrong(undefined); setSending(false); }
  }
  const save = async () => {
    setWrong(text.trim() ? undefined : "Enter a name.");
    if (!text.trim()) return false;
    const still = waits();
    setSending(true);
    try {
      const renamed = await call("passkey.update", { passkey_id: one.id, name: text });
      qc.setQueryData<Output<"passkey.list">>(PASSKEYS, (list) => list && { ...list, items: list.items.map((old) => (old.id === one.id ? renamed : old)) });
      if (still()) onClose();
    } catch (error) {
      if (still()) setWrong(said(error));
      else sorry(error);
    }
    if (still()) setSending(false);
    return false; // it can be sent again
  };
  return (
    <Dialog
      title="Rename this passkey"
      open={open}
      onOpenChange={onClose}
      onSubmit={save}
      back={back}
      buttons={<><DialogClose /><Button type="submit" variant="primary" loading={sending}>Save</Button></>}
    >
      <Field label="Name" error={wrong}><Input autoComplete="off" value={text} onValueChange={setTyped} /></Field>
    </Dialog>
  );
}

function Sessions({ list }: { list: List<Session> }) {
  const qc = useQueryClient(), phone = usePhone(), signOut = use(SignOutContext), [ending, setEnding] = useState<number>(), gone = useRef(-SETTLES);
  // An item of a menu is gone by then, and the button of its menu had the focus before.
  const opener = useRef<Element>(null), { fresh, dialog } = usePasskeyAgain(qc.getQueryData<Mine>(ACCOUNT)!.account.id, () => openedFrom(opener.current));

  const end = async ({ id, current }: Session) => {
    if (performance.now() - gone.current < SETTLES) return;
    if (current) return signOut();
    opener.current = document.getElementById(`session-${id}`);
    setEnding(id);
    try {
      await fresh(async () => {
        await call("auth.revoke_session", { session_id: id });
        gone.current = performance.now();
        // Its row goes, and the focus would go with it.
        document.querySelector("main")?.focus({ preventScroll: true });
        qc.setQueryData<Output<"auth.list_sessions">>(SESSIONS, (list) => list && { ...list, items: list.items.filter((one) => one.id !== id) });
      }, nothingOver, () => setEnding(undefined)); // while it asks, nothing is under way
    } catch (error) {
      sorry(error);
    }
    setEnding(undefined);
  };
  const row = (one: Session) => {
    // An iPad says that it is a Mac, and here nobody can ask it for its fingers.
    const name = deviceName(one.user_agent, 0), text = one.current || Date.now() - one.last_used_at < HOUR ? "Active now" : lastUsed(one.last_used_at);
    const named = `${name}, ${one.current ? "this device" : text}`; // two of them can be the same browser
    return (
      <ListRow
        key={one.id}
        title={name}
        tags={one.current && <Tag>This device</Tag>}
        text={text}
        actions={phone ? (
          <Menu align="end" trigger={<IconButton id={`session-${one.id}`} icon="more" label={`More about ${named}`} />}>
            <MenuTitle title={name} text={text} />
            <MenuItem icon="leave" onClick={() => void end(one)}>Sign out</MenuItem>
          </Menu>
        ) : <Button id={`session-${one.id}`} size="sm" aria-label={`Sign out ${named}`} loading={ending === one.id} onClick={() => void end(one)}>Sign out</Button>}
      />
    );
  };
  return (
    <Group title="Where you are signed in" of={list} what="where you are signed in" row={row}>
      <p className="mt-4 text-sm text-pretty text-muted-foreground">Access tokens go on working. Look at them in each workspace, and at <span className="whitespace-nowrap"><TextLink href={OF_SERVER.to}>those of the server</TextLink>.</span></p>
      {dialog}
    </Group>
  );
}
