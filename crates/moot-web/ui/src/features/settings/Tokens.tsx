import { type QueryKey, useQuery, useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { ApiError, call, type Schema } from "@/api/client";
import { said, sorry, whyNone } from "@/api/failed";
import { ACCOUNT, type Mine } from "@/app/account";
import { useBoot } from "@/app/boot";
import { Button } from "@/components/ui/button";
import { Code } from "@/components/ui/code";
import { CopyField } from "@/components/ui/copy-field";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { EmptyState } from "@/components/ui/empty-state";
import { Field } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { IconButton } from "@/components/ui/icon-button";
import { Input } from "@/components/ui/input";
import { ListRow } from "@/components/ui/list-row";
import { Menu, MenuItem, MenuTitle } from "@/components/ui/menu";
import { notANumber, NumberLine, numberIn } from "@/components/ui/number-line";
import { RadioGroup } from "@/components/ui/radio-group";
import { TextLink } from "@/components/ui/text-link";
import { toast } from "@/components/ui/toast";
import { usePasskeyAgain } from "@/features/auth/Again";
import { Ask } from "@/features/channels/Ask";
import { base } from "@/lib/address";
import { date, lastUsed } from "@/lib/format";
import { handleFrom } from "@/lib/handle";
import { usePhone } from "@/lib/phone";
import { useStill } from "@/lib/still";
import { Content } from "./Content";
import { OF_SERVER } from "./pages";
import { AboutTokens, TokensSkeleton, useAbout } from "./TokensSkeleton";

export type Token = Schema<"Token">;
/** One of a workspace, or of the server. */
type One = Token | Schema<"AccountToken">;
type May = Schema<"May">;

/** What it may do, for a list. */
const mayDo = ({ may, manage_until }: One) => (manage_until === null ? may === "read" ? "Read" : "Write" : `Manage until ${date(manage_until)}`);

/** When it was used last. While a program works with it: how much. */
function used(one: One) {
  const calls = "last_hour" in one ? one.last_hour : 0;
  if (calls > 0) return `${calls.toLocaleString("en-GB")} ${calls === 1 ? "call" : "calls"} in the last hour`;
  return one.last_used_at === null ? "Not used yet" : lastUsed(one.last_used_at);
}

/** Every list of tokens begins with it: yours, and those of the bots. */
export const TOKENS = ["token.list"] as const;

type NewOne = { name: string; may: May; /** With `manage` only. */ manage_days?: number };
/** Where tokens are for: a workspace, or the server. */
export type Place = {
  /** Where the cache keeps the list of yours. */
  key: QueryKey;
  /** What they are for. */
  about: string;
  /** The same in the dialog of a new one. */
  short: string;
  empty: string;
  /** What `moot login` takes. An agent asks `/mcp` below it. */
  address: string;
  levels: { value: May; label: string; hint: string }[];
  list: (signal: AbortSignal) => Promise<{ items: One[] }>;
  create: (one: NewOne) => Promise<{ secret: string }>;
  revoke: (id: number) => Promise<unknown>;
};

const revoke = (id: number) => call("token.revoke", { token_id: id, sure: true });

/** This workspace. `bot`: the token is not yours, but that of this bot. */
function useHere(bot?: Schema<"User"> | "new"): Place {
  const { workspace } = useBoot(), of = bot === "new" ? undefined : bot;
  return {
    key: TOKENS, about: useAbout(), short: `For ${workspace.name} only.`, empty: "A token lets the command line, a script or an agent act as you.", address: `${location.origin}${base()}`, levels: levels(bot !== undefined),
    list: (signal) => call("token.list", {}, signal), create: (one) => call("token.create", { ...one, user: of?.id ?? null }), revoke,
  };
}

/** `/settings/tokens`: what lets a program act as whoever is here, in this workspace. */
export function Tokens() {
  return (
    <TokenList of={useHere()}>
      To look after your account and the server from the command line, make an <span className="whitespace-nowrap"><TextLink href={OF_SERVER.to}>access token of the server</TextLink>.</span>{" "}<TextLink href="https://moot.helico.app/api">API documentation</TextLink>
    </TokenList>
  );
}

/** Your tokens of one place, and the way to a new one. `children`: a line at the end. */
export function TokenList({ of, children }: { of: Place; children?: ReactNode }) {
  const qc = useQueryClient();
  // No event tells of them: they are read again when the tab is shown.
  const { data, error, refetch } = useQuery({ queryKey: of.key, queryFn: ({ signal }) => of.list(signal), refetchOnWindowFocus: "always" });
  const [makes, setMakes] = useState(false), start = useRef<HTMLButtonElement>(null);
  const revoke = useRevoke((id) => qc.setQueryData<typeof data>(of.key, (list) => list && { ...list, items: list.items.filter((one) => one.id !== id) }), () => start.current, of.revoke);

  if (!data) return error ? (
    <EmptyState
      icon="warning"
      title="Can’t load the access tokens"
      text={whyNone(error)}
      action={<Button onClick={(event) => { event.currentTarget.closest("main")?.focus(); void refetch(); }}>Try again</Button>}
    />
  ) : <TokensSkeleton about={of.about} />;

  const make = <Button ref={start} variant="primary" icon="plus" onClick={() => setMakes(true)}>New token</Button>;
  const line = children && <p className="mt-6 text-sm text-pretty text-muted-foreground">{children}</p>;
  return (
    <>
      {data.items.length === 0 ? (
        <div className="flex min-h-full flex-col">
          <EmptyState icon="key" title="No tokens yet" text={of.empty} action={make} className="min-h-0 flex-1" />
          {line && <Content>{line}</Content>}
        </div>
      ) : (
        <Content>
          <AboutTokens>{of.about}</AboutTokens>
          {make}
          <TokenRows label="Access tokens" tokens={data.items} onRevoke={revoke.ask} focusAfterRemove={() => start.current} className="-mx-2 mt-4" />
          {line}
        </Content>
      )}
      <TokenDialog of={of} open={makes} setOpen={setMakes} back={() => start.current} />
      {revoke.dialog}
    </>
  );
}

type RowsProps<T> = { label: string; tokens: T[]; /** The bot that has them, where there are more lists than one. */ of?: string; onRevoke: (one: T) => void; focusAfterRemove: () => HTMLElement | null; className?: string };
const buttonOf = (id: number) => `token-${id}`;

/** A row for each token, with the button that takes it away. On a phone that is behind ⋯. */
export function TokenRows<T extends One>({ label, tokens, of, onRevoke, focusAfterRemove, className }: RowsProps<T>) {
  const phone = usePhone();
  return (
    <ul aria-label={label} className={className}>
      {tokens.map((one) => {
        const text = `${mayDo(one)} · ${used(one)}`, named = `${one.name}${of ? ` of ${of}` : ""}, ${text}`; // two can have the same name
        return (
          <ListRow
            key={one.id}
            focusAfterRemove={focusAfterRemove}
            title={one.name}
            text={text}
            actions={phone ? (
              <Menu align="end" trigger={<IconButton id={buttonOf(one.id)} icon="more" label={`More about ${named}`} />}>
                <MenuTitle title={one.name} text={text} />
                <MenuItem icon="trash" danger onClick={() => onRevoke(one)}>Revoke</MenuItem>
              </Menu>
            ) : <Button id={buttonOf(one.id)} size="sm" aria-label={`Revoke ${named}`} onClick={() => onRevoke(one)}>Revoke</Button>}
          />
        );
      })}
    </ul>
  );
}

/** Asks before a token is taken away. `gone` takes it out of its list, and `back` is what has the focus then: the row took its button along. */
export function useRevoke(gone: (id: number) => void, back: () => Element | null, end: Place["revoke"] = revoke) {
  const [one, setOne] = useState<One>(), [asks, setAsks] = useState(false);
  return {
    ask: (one: One) => { setOne(one); setAsks(true); },
    dialog: one && (
      <Ask title={`Revoke “${one.name}”?`} text="Anything using it stops working at once." verb="Revoke" open={asks} onClose={() => setAsks(false)} onYes={async () => { await end(one.id); gone(one.id); }} back={() => document.getElementById(buttonOf(one.id)) ?? back()} />
    ),
  };
}

type OpenProps = { open: boolean; setOpen: (open: boolean) => void; back: () => Element | null };
type BotProps = { /** Whose token it is, when it is not yours: that of a bot, or of a new one, which it makes first. */ bot?: Schema<"User"> | "new" };
type Wrong = { name?: string; handle?: string; days?: string };

/** The three that a token can be, with what each may do. That of a bot is one of the first two. */
const levels = (isBots: boolean): Place["levels"] => [
  { value: "read", label: "Read", hint: "Read what a member can read" },
  { value: "write", label: "Write", hint: `Also write messages, and change what is ${isBots ? "its own" : "yours"}` },
  ...(isBots ? [] : [{ value: "manage" as const, label: "Manage", hint: "Do everything that you may do. For the big things it still asks you" }]),
];
/** On a small phone the line comes below what is in view. Always the same function, so only when it comes. */
const intoView = (line: HTMLElement | null) => line?.scrollIntoView({ block: "nearest" });
const LONGEST = 90; // days

/** On a line of its own, however short it is. On a phone it is as wide as the line. */
const Command = ({ children }: { children: string }) => <span className="my-1 block max-sm:*:w-full"><Code>{children}</Code></span>;

/** A new one of this workspace. */
export function NewToken({ bot, ...open }: BotProps & OpenProps) {
  const { channels, workspace } = useBoot(), general = channels.find(({ id }) => id === workspace.general_channel_id)?.name;
  const after = `is in no channel yet. To add it, open the channel, press ⋯ and choose “Add people”. In #${general} that is “Add a bot”.`;
  return <TokenDialog of={useHere(bot)} bot={bot} after={bot === "new" && after} {...open} />;
}

/** Asks for a name and what it may do, and for a new bot also for its handle, and shows the new token once. When a passkey is asked for in between, that takes its place. */
function TokenDialog({ of: { key, short, address, levels, create: createOne }, bot, after, open, setOpen, back }: { of: Place; /** What to do with a new bot, behind its name. */ after?: string | false } & BotProps & OpenProps) {
  const qc = useQueryClient(), account = qc.getQueryData<Mine>(ACCOUNT)!.account.id, { fresh, dialog } = usePasskeyAgain(account, back);
  const isNew = bot === "new", [name, setName] = useState(""), [typed, setTyped] = useState<string>(), handle = typed ?? handleFrom(name); // suggested from the name, until somebody types one
  const [may, setMay] = useState<May>("write"), [days, setDays] = useState("7");
  const [wrong, setWrong] = useState<Wrong>({}), [judged, setJudged] = useState(""); // what is wrong with a handle is about the one that was sent
  const [failure, setFailure] = useState<ReactNode>(), [sending, setSending] = useState(false);
  const [secret, setSecret] = useState<string>(), [seen, setSeen] = useState(false), [was, setWas] = useState(open), waits = useStill(open);
  // It starts anew each time that somebody opens it: not when it comes back with the token in it.
  if (was !== open) {
    setWas(open);
    if (open && (!secret || seen)) { setSecret(undefined); setSeen(false); setName(""); setTyped(undefined); setMay("write"); setDays("7"); setWrong({}); setFailure(undefined); setSending(false); }
  }
  // The button that made it is gone.
  const shown = useRef<HTMLDivElement>(null);
  useEffect(() => { if (secret && open) shown.current?.querySelector("button")?.focus(); }, [secret, open]);

  const close = () => setOpen(false);
  const create = async () => {
    setFailure(undefined);
    const missing: Wrong = { ...(!name.trim() && { name: "Enter a name." }), ...(isNew && !handle.trim() && { handle: "Enter a handle." }), ...(may === "manage" && notANumber(days, LONGEST) && { days: notANumber(days, LONGEST) }) };
    setWrong(missing);
    setJudged(handle);
    if (missing.name || missing.handle || missing.days) return false;
    const still = waits();
    let of = isNew ? undefined : bot;
    setSending(true);
    try {
      if (isNew) of = await call("user.create_bot", { name, handle });
      const made = await fresh(async () => {
        const wanted = { name, may, ...(may === "manage" && { manage_days: numberIn(days, LONGEST) }) };
        const made = await (isNew && of ? call("token.create", { ...wanted, name: "First token", user: of.id }) : createOne(wanted));
        void qc.invalidateQueries({ queryKey: key }); // also when nobody waits for it any more: then it can be revoked
        return made;
      }, still, close);
      if (made) { setSecret(made.secret); setOpen(true); }
    } catch (error) {
      if (isNew && of) { // the bot is there, and the same form would make another one
        if (still()) close();
        toast(`${of.name} is there, but it has no token. Make one with “New token”.`, { kind: "error" });
      } else if (!still()) sorry(error);
      else if (error instanceof ApiError && (error.field === "name" || error.field === "handle")) setWrong({ [error.field]: error.message });
      else setFailure(said(error));
    }
    if (still()) setSending(false);
    return false; // it can be sent again
  };

  return (
    <>
      <Dialog
        title={isNew ? "New bot" : bot ? `New token for ${bot.name}` : "New access token"}
        text={secret ? undefined : isNew ? "It is in no channel at first. Add it where it should post." : short}
        open={open}
        onOpenChange={() => { close(); setSeen(true); }}
        onSubmit={create}
        once={secret !== undefined}
        back={back}
        buttons={secret ? <DialogClose>Done</DialogClose> : <><DialogClose /><Button type="submit" variant="primary" loading={sending}>Create</Button></>}
      >
        {failure && <FormNotice kind="error">{failure}</FormNotice>}
        {secret ? (
          <div ref={shown} className="flex flex-col gap-4">
            <CopyField named label="Access token" value={secret} />
            <p>Copy it now. You won’t see it again.</p>
            <p className="border-t pt-4">On the command line, run this and paste the token: <Command>{`moot login ${address}`}</Command></p>
            <p>For an agent, the MCP address: <Command>{`${address}/mcp`}</Command></p>
            {after && <p>{name} {after}</p>}
          </div>
        ) : (
          <>
            <Field label="Name" hint={isNew ? "It stands above what the bot writes." : "What it is for: a computer, a script or an agent."} error={wrong.name}><Input autoComplete="off" value={name} onValueChange={setName} /></Field>
            {isNew && (
              <Field label="Handle" hint="People use it to mention the bot." error={judged === handle ? wrong.handle : undefined}>
                <Input prefix="@" autoComplete="off" autoCapitalize="none" spellCheck={false} value={handle} onValueChange={setTyped} />
              </Field>
            )}
            {/* Enter sends a form, and a radio takes it for itself. */}
            <div className="contents" onKeyDown={({ key, target }) => { if (key === "Enter") (target as Element).closest("form")?.requestSubmit(); }}>
              <Field label="What it may do"><RadioGroup options={levels} value={may} onValueChange={setMay} /></Field>
            </div>
            {may === "manage" && (
              <NumberLine ref={intoView} before="Manage for" after={`${numberIn(days, LONGEST) === 1 ? "day" : "days"}. After that it can still write.`} name="Manage for how many days" error={wrong.days} value={days} onValueChange={setDays} />
            )}
          </>
        )}
      </Dialog>
      {dialog}
    </>
  );
}
