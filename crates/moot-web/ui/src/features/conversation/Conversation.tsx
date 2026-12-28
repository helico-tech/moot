import { useQueryClient } from "@tanstack/react-query";
import { type ComponentProps, createContext, type MouseEvent, useEffect, useEffectEvent, useId, useRef, useState } from "react";
import { Navigate, useLocation, useMatch, useNavigate, useOutlet, useParams } from "react-router";
import type { Boot } from "@/api/events";
import { isAdmin, useBoot } from "@/app/boot";
import { useAddPeople, useChannelForm, useInvite } from "@/app/later";
import { Page, useLeave } from "@/app/Page";
import { BEHIND } from "@/app/RightPane";
import { Button, type ButtonProps } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Icon } from "@/components/ui/icon";
import { Tag } from "@/components/ui/tag";
import { Tooltip } from "@/components/ui/tooltip";
import { ChannelMenu } from "@/features/channels/ChannelMenu";
import { NotifyMenu } from "@/features/channels/NotifyMenu";
import { SEARCH } from "@/features/search/pages";
import { useNews } from "@/features/thread/news";
import { taken } from "@/lib/esc";
import { focusPage, pageOf } from "@/lib/focus";
import { names } from "@/lib/format";
import { keep, kept } from "@/lib/kept";
import { usePaneLink } from "@/lib/pane";
import { useNarrow, usePhone } from "@/lib/phone";
import { cn } from "@/lib/utils";
import { bringBack, type Channel as Of, channelIcon, forYou, join, nameOf, others, people as peopleOf, setLast, takesText, useChannel } from "./channels";
import { after, Composer, type ComposerHandle, draftKey } from "./Composer";
import { ConversationFrame } from "./ConversationSkeleton";
import { DirectHeader, DirectTop } from "./Direct";
import { CantLoad, idIn, Messages, type MessagesHandle } from "./Messages";

/** For its panes: puts a text that has lost its place in the message box of the channel. */
export const Rescue = createContext<(text: string) => void>(() => {});

const BACK = { label: "Back to your conversations", to: "/" };
const FOUND = { label: "Back to the search", to: SEARCH };

/** `/c/<channel>`: the id, or the name, which gives way to the id. What the address has after that is in the right pane. */
export function Conversation() {
  const boot = useBoot(), { channel: at } = useParams(), { pathname, search } = useLocation();
  const { channel, ...list } = useChannel(at), mine = channel?.me ? channel.id : undefined;
  useEffect(() => { if (mine !== undefined) setLast(mine); }, [mine]);

  if (!channel) return <Missing key={at} {...list} />;
  if (String(channel.id) !== at) return <Navigate to={{ pathname: pathname.replace(/^\/c\/[^/]+/, `/c/${channel.id}`), search }} replace />;
  return <Channel key={channel.id} channel={channel} boot={boot} />;
}

function Channel({ channel, boot }: { channel: Of; boot: Boot }) {
  const { name, topic, member_count: count, archived_at } = channel, icon = channelIcon(channel), to = `/c/${channel.id}`, direct = channel.kind === "dm";
  const { ask: invite, dialog, waits: inviting } = useInvite({}), { ask: edit, dialog: editor, waits: editing } = useChannelForm({ channel }), { ask: add, dialog: adder, waits: adding } = useAddPeople({ channel, invite });
  const navigate = useNavigate(), { pathname, state } = useLocation(), phone = usePhone(), narrow = useNarrow(), pane = useOutlet(boot), open = pane !== null, close = useLeave(to);
  const thread = idIn(useMatch("/c/:channel/t/:root")?.params.root), news = useNews(channel, thread);

  const messages = useRef<MessagesHandle>(null), composer = useRef<ComposerHandle>(null), frame = useRef<HTMLDivElement>(null);
  // What opened the pane has the focus again when it closes, or the message that it was in. Without it, as after a reload: the button in the header. After a thread it is the message that this hangs on.
  const button = useRef<HTMLButtonElement>(null), pressed = useRef<HTMLElement>(null), opener = useRef<HTMLElement>(null), was = useRef({ open, thread });
  useEffect(() => { if (open) opener.current = pressed.current; }, [open, pathname]);
  useEffect(() => {
    const before = was.current;
    was.current = { open, thread };
    if (!before.open || open) return;
    if (before.thread === undefined) (opener.current?.isConnected ? opener.current : button.current)?.focus();
    else if (!messages.current?.focusOn(before.thread)) focusPage(frame.current!.querySelector("main"));
  }, [open, thread]);
  const onPress = ({ target }: MouseEvent) => { if (!(target as Element).closest("aside")) pressed.current = (target as Element).closest<HTMLElement>("article, button"); };

  // The last thing that Esc does, when there is nothing to close: RightPane has the same exceptions.
  const onEsc = useEffectEvent((event: KeyboardEvent) => {
    if (event.key === "Escape" && !event.isComposing && !open && !taken.has(event) && !document.querySelector("article [data-slot=composer]")) messages.current?.readAll();
  });
  useEffect(() => {
    window.addEventListener("keydown", onEsc);
    return () => window.removeEventListener("keydown", onEsc);
  }, []);

  const rescue = (text: string) => {
    const draft = draftKey(channel.id);
    if (composer.current) composer.current.take(text);
    else keep(draft, after(kept(draft) ?? "", text)); // for when there is a box again
  };

  const archived = archived_at !== null && <Tag>Archived</Tag>;
  const people = peopleOf(channel), bell = <NotifyMenu channel={channel} boot={boot} />, menu = <ChannelMenu channel={channel} boot={boot} onEdit={edit} onInvite={invite} onAdd={add} waits={inviting || editing || adding} />;
  const link = usePaneLink(to, "");
  const opens = (pane: string): ButtonProps => {
    const here = pathname === `${to}/${pane}`;
    return { ref: button, variant: "ghost", "aria-expanded": here, onClick: () => here ? close() : navigate(link.to + pane, link) };
  };
  const openThread = (root: number) => {
    if (root === thread) focusPage(frame.current!.querySelector("aside"));
    else navigate(`${link.to}t/${root}`, link);
  };
  return (
    <div ref={frame} className="relative flex min-h-0 flex-1" onClickCapture={onPress}>
      <Page
        fill
        title={nameOf(channel, boot)}
        back={state?.from === SEARCH ? FOUND : { ...BACK, count: forYou(boot, channel.id) }}
        className={cn("relative" /* for what is dropped on it */, open && BEHIND)}
        header={direct ? <DirectHeader channel={channel} boot={boot} opens={opens} /> : phone ? (
          // All of it is the way to the people.
          <div className="-mr-3 flex min-w-0 flex-1 items-center justify-between">
            <div className="flex min-w-0 items-center">
              <h1 className="flex min-w-0">
                <Button aria-label={`${name}, ${people}`} className="min-w-0 shrink justify-start gap-2 text-title font-semibold max-sm:pr-2 max-sm:pl-0" {...opens("people")}>
                  <Icon name={icon} className="text-muted-foreground max-sm:size-5" />
                  <span className="truncate">{name}</span>
                </Button>
              </h1>
              {archived}
            </div>
            <div className="flex shrink-0">{bell}{menu}</div>
          </div>
        ) : (
          <div className="-mr-2 flex min-w-0 flex-1 items-center gap-2">
            <Icon name={icon} className="text-muted-foreground" />
            <h1 title={name ?? undefined} className="truncate text-title">{name}</h1>
            {archived}
            {topic && <p title={topic} className="ml-1 min-w-12 flex-1 truncate text-xs text-muted-foreground">{topic}</p>}
            <Tooltip text="People">
              <Button icon="users" aria-label={people} className="ml-auto px-2 text-muted-foreground tabular-nums aria-expanded:bg-accent" {...opens("people")}>{count}</Button>
            </Tooltip>
            {bell}
            {menu}
          </div>
        )}
      >
        <Messages ref={messages} channel={channel} boot={boot} covered={open && narrow} onThread={openThread} news={news} onLost={(text) => composer.current?.take(text)} top={direct ? <DirectTop channel={channel} boot={boot} /> : <Top channel={channel} boot={boot} onEdit={edit} onInvite={invite} onAdd={add} editing={editing} adding={inviting || adding} />} />
        {takesText(channel, boot) ? <Composer ref={composer} channel={channel} boot={boot} onEditLast={() => messages.current?.editLast() ?? false} /> : <Closed channel={channel} boot={boot} />}
      </Page>
      <Rescue value={rescue}>{pane}</Rescue>
      {dialog}
      {editor}
      {adder}
    </div>
  );
}

type TopProps = Omit<ComponentProps<typeof ChannelMenu>, "waits"> & Record<"editing" | "adding", boolean>;

/** Above the first message: what the channel is, and what one can do with it. */
function Top({ channel, boot, onEdit, onInvite, onAdd, editing, adding }: TopProps) {
  const { id, name, topic, me, archived_at } = channel, title = useId();
  return (
    // A group: its buttons are also in the sidebar and in the pane.
    <div role="group" aria-labelledby={title} className="px-(--gutter) pt-4 pb-2">
      <span className="grid size-12 place-items-center rounded-full bg-accent text-muted-foreground"><Icon name={channelIcon(channel)} size={24} /></span>
      <h2 id={title} className="mt-3 text-hero wrap-anywhere">#{name}</h2>
      <p className="mt-1 max-w-170 text-base wrap-anywhere">This is the start of #{name}.</p>
      {topic && <p className="mt-1 max-w-170 text-sm wrap-anywhere text-muted-foreground">{topic}</p>}
      {me && archived_at === null && (
        <div className="mt-4 flex gap-2">
          {id === boot.workspace.general_channel_id ? <Button variant={isAdmin(boot) ? "primary" : "secondary"} loading={adding} onClick={onInvite}>Invite people</Button> : <Button loading={adding} onClick={onAdd}>Add people</Button>}
          <Button loading={editing} onClick={onEdit}>Edit channel</Button>
        </div>
      )}
    </div>
  );
}

/** In place of the composer, with its lower edge and its text column, where one cannot write: why, and what to do about it. The channel and a `thread` in it can both show it: their buttons do not have the same name, and beside the channel's that of the thread is not a second primary one. */
export function Closed({ channel, boot, thread = false }: { channel: Of; boot: Boot; thread?: boolean }) {
  const qc = useQueryClient(), bar = useRef<HTMLDivElement>(null), [sending, setSending] = useState(false), { id, name, archived_at } = channel, closed = channel.kind === "dm";
  const beside = !useNarrow() && thread;
  const press = (run: () => Promise<void>) => async (event: MouseEvent) => {
    pageOf(event.currentTarget)?.focus(); // the button goes, and the focus would go with it
    setSending(true);
    await run();
    setSending(false);
  };
  // It can take the place of a box that somebody was typing in: the page then has the focus, and not nobody.
  useEffect(() => { if (document.activeElement === document.body) pageOf(bar.current)?.focus(); }, []);
  return (
    <div ref={bar} className="mx-(--gutter) mb-6 flex min-h-14.5 items-center justify-between gap-4 rounded-lg border bg-card py-2 pr-2 pl-3 text-sm max-sm:mb-2 max-sm:pl-4">
      <p className="min-w-0 wrap-anywhere">{closed ? `${names(others(channel, boot).map((one) => one.name))} can’t read messages any\u00a0more.` : archived_at === null ? `You’re looking at #${name}.` : "This channel is archived. Nobody can write here."}</p>
      {closed ? null : archived_at === null ? <Button variant={beside ? "secondary" : "primary"} onClick={press(() => join(qc, channel))}>{thread ? "Join channel to reply" : "Join channel"}</Button>
        : isAdmin(boot) && <Button loading={sending} aria-label={thread ? "Bring it back to reply" : undefined} onClick={press(() => bringBack(qc, id))}>Bring it back</Button>}
    </div>
  );
}

/** An address without a channel, until the list is there or for good. The list is read again with each change: what was found missing stays so meanwhile. */
function Missing({ loading, failed, again }: { loading: boolean; failed: Error | null; again: () => void }) {
  const [sure, setSure] = useState(false), none = sure || !(loading || failed);
  if (none && !sure) setSure(true);
  return none ? <Nothing /> : loading ? <ConversationFrame /> : <Page><CantLoad as="h1" why={failed} again={again} /></Page>;
}

/** One text for what does not exist and for what is not yours: nobody learns which it is. */
function Nothing() {
  const navigate = useNavigate(), title = "There’s nothing here for you";
  return (
    <Page title={title}>
      <EmptyState as="h1" icon="comment" title={title} text="This conversation doesn’t exist, or you’re not in it." action={<Button onClick={() => navigate("/")}>Go to your messages</Button>} />
    </Page>
  );
}
