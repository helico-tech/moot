import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { Link } from "react-router";
import { ApiError, call, type Schema, upload, words } from "@/api/client";
import { applyEvent, putUser } from "@/api/events";
import { useBoot } from "@/app/boot";
import { Avatar } from "@/components/ui/avatar";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { EmptyState } from "@/components/ui/empty-state";
import { Field } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { IconButton } from "@/components/ui/icon-button";
import { Input } from "@/components/ui/input";
import { ListRow } from "@/components/ui/list-row";
import { Menu, MenuItem, MenuLine, MenuTitle } from "@/components/ui/menu";
import { Tag } from "@/components/ui/tag";
import { toast } from "@/components/ui/toast";
import { Ask } from "@/features/channels/Ask";
import { openedFrom } from "@/lib/focus";
import { usePhone } from "@/lib/phone";
import { useStill } from "@/lib/still";
import { AboutBots, BotsSkeleton } from "./BotsSkeleton";
import { Content } from "./Content";
import { WEBHOOKS } from "./pages";
import { type Picked, PictureField } from "./PictureField";
import { NewToken, type Token, TokenRows, TOKENS, useRevoke } from "./Tokens";

type User = Schema<"User">;
/** `posts`: the bots that the messages of a webhook are from. Those have no tokens. */
type Has = { tokens: Token[]; posts: number[] };

/** `/settings/bots`, for admins: the accounts for programs, and the tokens that these sign in with. */
export function Bots() {
  const { users } = useBoot(), all = users.filter(({ kind }) => kind === "bot").sort((a, b) => a.name.localeCompare(b.name));
  const bots = all.filter(({ deactivated_at }) => deactivated_at === null), gone = all.filter(({ deactivated_at }) => deactivated_at !== null);
  const ids = bots.map(({ id }) => id), key = [...TOKENS, ids], qc = useQueryClient(), phone = usePhone();
  // The tokens of all of them. No event tells of those: they are read again when the tab is shown, and when there is another bot.
  const { data: has, error, refetch } = useQuery({
    queryKey: key,
    queryFn: async ({ signal }): Promise<Has> => {
      const posts = (await call("webhook.list", {}, signal)).items.flatMap(({ user_id }) => user_id ?? []);
      const lists = await Promise.all(ids.filter((id) => !posts.includes(id)).map((user) => call("token.list", { user }, signal)));
      return { tokens: lists.flatMap(({ items }) => items), posts };
    },
    placeholderData: keepPreviousData,
    refetchOnWindowFocus: "always",
  });
  const [bot, setBot] = useState<User | "new">("new"), [makes, setMakes] = useState(false);
  const [one, setOne] = useState<User>(), [does, setDoes] = useState<"edit" | "out">(), moreOf = (id: number) => document.getElementById(`bot-${id}`);
  const start = useRef<HTMLButtonElement>(null), makeFor = (bot: User | "new") => () => { setBot(bot); setMakes(true); };
  const buttonOf = (id?: number) => document.getElementById(`new-token-${id}`) ?? start.current, revoked = useRef<number>(undefined);
  const revoke = useRevoke((id) => qc.setQueryData<Has>(key, (has) => has && { ...has, tokens: has.tokens.filter((one) => one.id !== id) }), () => buttonOf(revoked.current));
  const [busy, setBusy] = useState<number>(), moves = useRef<number>(undefined), put = (user: User) => applyEvent(qc, { type: "user.updated", at: 0, data: { user } });
  const takeOut = async ({ id }: User) => { put(await call("user.deactivate", { user: id, sure: true })); moves.current = id; };
  const letIn = async ({ id }: User) => {
    if (busy !== undefined) return;
    setBusy(id);
    try { put(await call("user.reactivate", { user: id })); moves.current = id; } catch (error) { toast(words(error), { kind: "error" }); }
    setBusy(undefined);
  };
  // It goes to the other list with the answer, and the focus was on the control that it had in this one.
  useEffect(() => {
    if (moves.current === undefined || busy !== undefined || does !== undefined || !moreOf(moves.current)) return;
    if (document.activeElement === document.body) moreOf(moves.current)?.focus();
    moves.current = undefined;
  });

  const make = <Button ref={start} variant="primary" icon="plus" onClick={makeFor("new")}>New bot</Button>;
  const card = (bot: User, { tokens, posts }: Has) => {
    const { id, name, handle } = bot, its = tokens.filter(({ user_id }) => user_id === id), asks = (what: "edit" | "out") => () => { setOne(bot); setDoes(what); };
    const menu = (
      <Menu align="end" trigger={<IconButton id={`bot-${id}`} icon="more" label={`More about ${name}`} size="sm" />}>
        {phone && <MenuTitle title={name} text={`@${handle}`} />}
        <MenuItem icon="edit" onClick={asks("edit")}>Edit</MenuItem>
        {/* That of a webhook goes with it. */}
        {!posts.includes(id) && <><MenuLine /><MenuItem icon="leave" danger onClick={asks("out")}>Deactivate</MenuItem></>}
      </Menu>
    );
    let rest: ReactNode = <p className="px-4 py-3 text-muted-foreground">Posts for a webhook, and has no tokens. <Link to={WEBHOOKS.to} aria-label={`See the webhooks, for ${name}`} className="relative rounded-sm text-link underline underline-offset-2 before:absolute before:inset-x-0 before:-inset-y-1 max-sm:before:-inset-y-3">See the webhooks</Link></p>;
    if (!posts.includes(id)) rest = (
      <>
        {its.length > 0 ? <TokenRows label={`Access tokens of ${name}`} tokens={its} of={name} onRevoke={(one) => { revoked.current = id; revoke.ask(one); }} className="px-2" />
          : <p className="flex h-14 items-center px-4 text-muted-foreground">No tokens yet</p>}
        <Button id={`new-token-${id}`} size="sm" icon="plus" aria-label={`New token for ${name}`} onClick={makeFor(bot)} className="mx-4 mt-2 mb-4">New token</Button>
      </>
    );
    return <Card key={id} start={<Avatar user={bot} />} title={name} tags={<Tag>Bot</Tag>} text={`@${handle}`} actions={menu}>{rest}</Card>;
  };

  const goneRow = (bot: User) => (
    <ListRow
      key={bot.id}
      start={<Avatar user={bot} />}
      title={bot.name}
      tags={<Tag>Bot</Tag>}
      text={`@${bot.handle}`}
      actions={phone ? (
        <Menu align="end" trigger={<IconButton id={`bot-${bot.id}`} icon="more" label={`More about ${bot.name}`} size="sm" loading={busy === bot.id} />}>
          <MenuTitle title={bot.name} text={`@${bot.handle}`} />
          <MenuItem icon="bot" onClick={() => void letIn(bot)}>Reactivate</MenuItem>
        </Menu>
      ) : <Button id={`bot-${bot.id}`} size="sm" aria-label={`Reactivate ${bot.name}`} loading={busy === bot.id} onClick={() => void letIn(bot)}>Reactivate</Button>}
    />
  );

  let content: ReactNode;
  if (all.length === 0) content = <EmptyState icon="bot" title="No bots yet" text="A bot is an account for a program. It posts with a token." action={make} />;
  else if (has) content = (
    <Content>
      <AboutBots />
      {make}
      {bots.length > 0 && <ul aria-label="Bots" className="mt-4 grid gap-4">{bots.map((bot) => card(bot, has))}</ul>}
      {gone.length > 0 && (
        <section className="mt-8 border-t pt-6">
          <h2 className="text-sm font-semibold">Deactivated</h2>
          <p className="mt-1 mb-2 text-sm text-muted-foreground">One that comes back needs a new token.</p>
          <ul aria-label="Deactivated" className="-mx-2">{gone.map(goneRow)}</ul>
        </section>
      )}
    </Content>
  );
  else if (error) content = (
    <EmptyState
      icon="warning"
      title="Can’t load the bots"
      text="Check your connection and try again."
      action={<Button onClick={(event) => { event.currentTarget.closest("main")?.focus(); void refetch(); }}>Try again</Button>}
    />
  );
  else content = <BotsSkeleton />;
  return (
    <>
      {content}
      {/* Whatever comes of the tokens behind it: it shows a new one once. */}
      <NewToken bot={bot} open={makes} setOpen={setMakes} back={() => buttonOf(bot === "new" ? undefined : bot.id)} />
      {revoke.dialog}
      {one && (
        <>
          <EditBot bot={bots.find(({ id }) => id === one.id) ?? one} open={does === "edit"} onClose={() => setDoes(undefined)} back={() => openedFrom(moreOf(one.id))} />
          <Ask
            title={`Deactivate ${one.name}?`}
            text="Its tokens stop working at once, and it can’t post any more. Its messages stay. You can reactivate it here, and then make a new token."
            verb="Deactivate"
            open={does === "out"}
            onClose={() => setDoes(undefined)}
            onYes={() => takeOut(one)}
            back={() => openedFrom(moreOf(one.id)) ?? start.current}
          />
        </>
      )}
    </>
  );
}

type EditProps = { bot: User; open: boolean; onClose: () => void; back: () => Element | null };
type Wrong = { name?: string; handle?: string; status?: string };

function EditBot({ bot, open, onClose, back }: EditProps) {
  const qc = useQueryClient(), [name, setName] = useState(bot.name), [handle, setHandle] = useState(bot.handle), [status, setStatus] = useState(bot.status), [picked, setPicked] = useState<Picked>();
  const [wrong, setWrong] = useState<Wrong>({}), [judged, setJudged] = useState(""); // what is wrong with a handle is about the one that was sent
  const [failure, setFailure] = useState<string>(), [sending, setSending] = useState(false), [was, setWas] = useState(open), waits = useStill(open);
  // It starts anew each time that it opens.
  if (was !== open) {
    setWas(open);
    if (open) { setName(bot.name); setHandle(bot.handle); setStatus(bot.status); setPicked(undefined); setWrong({}); setFailure(undefined); setSending(false); }
  }
  const save = async () => {
    const missing: Wrong = { ...(!name.trim() && { name: "Enter a name." }), ...(!handle.trim() && { handle: "Enter a handle." }) };
    setFailure(undefined);
    setWrong(missing);
    setJudged(handle);
    if (missing.name || missing.handle) return false;
    const still = waits();
    setSending(true);
    try {
      const { user } = await call("user.update", { user: bot.id, name, handle, status, ...(picked ? { avatar_id: (await upload(picked.file)).id } : { remove_avatar: picked === null }) });
      putUser(qc, user);
      if (still()) onClose();
      toast("Saved.");
    } catch (error) {
      if (!still()) toast(words(error), { kind: "error" });
      else if (error instanceof ApiError && (error.field === "name" || error.field === "handle" || error.field === "status")) setWrong({ [error.field]: error.message });
      else setFailure(words(error));
    }
    if (still()) setSending(false);
    return false; // it can be sent again
  };
  return (
    <Dialog
      title={`Edit ${bot.name}`}
      open={open}
      onOpenChange={onClose}
      onSubmit={save}
      back={back}
      buttons={<><DialogClose /><Button type="submit" variant="primary" loading={sending}>Save changes</Button></>}
    >
      {failure && <FormNotice kind="error">{failure}</FormNotice>}
      <PictureField user={bot} picked={picked} setPicked={setPicked} setFailure={setFailure} />
      <Field label="Name" hint="It stands above what the bot writes." error={wrong.name}><Input autoComplete="off" value={name} onValueChange={setName} /></Field>
      <Field label="Handle" hint="People use it to mention the bot." error={judged === handle ? wrong.handle : undefined}>
        <Input prefix="@" autoComplete="off" autoCapitalize="none" spellCheck={false} value={handle} onValueChange={setHandle} />
      </Field>
      <Field label="Status" hint="What it does, such as “Reports each build”." error={wrong.status}><Input autoComplete="off" value={status} onValueChange={setStatus} /></Field>
    </Dialog>
  );
}
