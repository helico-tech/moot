import { type FocusEvent, type KeyboardEvent, memo, type MouseEvent, type PointerEvent, type ReactNode, type RefObject, useEffect, useRef, useState } from "react";
import type { Message as Of } from "@/api/messages";
import { AuthorFace, AuthorName } from "@/components/ui/author";
import type { Face } from "@/components/ui/avatar";
import { IconButton } from "@/components/ui/icon-button";
import { Icon } from "@/components/ui/icon";
import { Menu, MenuFace, MenuFaces, MenuItem, MenuLine, MenuTitle } from "@/components/ui/menu";
import { Tag } from "@/components/ui/tag";
import { toast } from "@/components/ui/toast";
import { base } from "@/lib/address";
import { copy } from "@/lib/copy";
import { inWords } from "@/lib/files";
import { front, pageOf, Reach } from "@/lib/focus";
import { moment, sameDay, shortMoment, shortTime, time } from "@/lib/format";
import { useHold } from "@/lib/hold";
import { pressed } from "@/lib/keys";
import { MessageText } from "@/lib/markdown";
import { usePhone } from "@/lib/phone";
import { QUICK } from "@/lib/recent";
import { cn } from "@/lib/utils";
import { EmojiPicker } from "./EmojiPicker";
import { Files, type Filing } from "./Files";
import { type Reacting, Reactions } from "./Reactions";

const JOINS = 5 * 60_000;

/** Whether it belongs to the one before it: the same author, soon after it, on the same day, and both are still there (ui.md, section 6). */
export const joins = (message: Of, before: Of | undefined) =>
  before !== undefined && before.user_id === message.user_id && message.created_at - before.created_at < JOINS && sameDay(message.created_at, before.created_at) && before.deleted_at === null && message.deleted_at === null;

/** What one can do with it. `keyed`: with a key, on the message or in its menu. The message then has the focus again. */
export type Act = (message: Of, keyed: boolean) => void;

type Props = {
  message: Of;
  author: Face;
  joined: boolean;
  /** Tab stops here. */
  stop: boolean;
  /** Somebody was sent to it. */
  lit: boolean;
  /** It is on its way to the server. That shows only when it takes a while. */
  sending?: boolean;
  /** The server has it, so there is something to do with it. */
  live?: boolean;
  mine?: boolean;
  /** It names you, or everyone in the channel. */
  forYou?: boolean;
  /** Now, where no line above it says which day it is of. */
  today?: number;
  /** Opens who wrote it. */
  onAuthor?: (user: number) => void;
  /** Without it nobody reacts to it: the server does not have it. */
  reacting?: Reacting;
  filing?: Filing;
  /** Whether one can write here. */
  writes?: boolean;
  /** Opens its thread. Not in the thread itself. */
  onThread?: Act;
  /** Without one it cannot be done, or not by this person. */
  onEdit?: Act;
  onDelete?: Act;
  /** In place of the text, while one changes it. */
  editor?: ReactNode;
  /** Below the text. */
  children?: ReactNode;
};

export const Message = memo(function Message({ message, author, joined, stop, lit, sending = false, live = false, mine = false, forYou = false, today, onAuthor, reacting, filing, writes = false, onThread, onEdit, onDelete, editor, children }: Props) {
  const { text, created_at, edited_at, deleted_at } = message, at = today === undefined || sameDay(created_at, today) ? time(created_at) : shortMoment(created_at, today), clock = { dateTime: new Date(created_at).toISOString(), title: moment(created_at) };
  const gone = deleted_at !== null, does = live && !gone && !editor;
  const row = useRef<HTMLElement>(null);
  const { over, inside, actions, open, setOpen, picking, setPicking, on } = useNear(does, row), whose = mine ? "your" : `${author.name}’s`;
  const who = { user: author, onOpen: onAuthor && (() => onAuthor(author.id)) };
  // Whoever asked for the picker with a key on the message is back at the message.
  const byKey = useRef(false), pick = (opens: Turn) => { if (opens !== true || !picking) setPicking(opens); };
  const reacts = does && writes && reacting ? { picking, setPicking: (opens: Turn) => { if (opens === true) byKey.current = false; pick(opens); }, back: () => (byKey.current ? row.current : undefined), reacting } : undefined;

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    // F6 leaves the toolbar, which then goes: the way back, from a toast too, is to the message.
    if (event.key === "F6" && actions.current?.contains(event.target as Element)) row.current?.focus({ preventScroll: true });
    if (event.target !== event.currentTarget) return;
    if (reacts && pressed(event, "R")) {
      event.preventDefault();
      byKey.current = true;
      return pick(true);
    }
    // Of a deleted one there is still the thread.
    const act = live && !editor && pressed(event, "T") ? onThread : !does ? undefined : pressed(event, "E") ? onEdit : pressed(event, "Delete") ? onDelete : undefined;
    if (!act) return;
    event.preventDefault();
    act(message, true);
  };

  return (
    <article
      ref={row}
      data-slot="message"
      data-message={message.id}
      data-for-you={forYou || undefined}
      aria-label={gone ? `Deleted message, ${at}` : `${author.name}, ${at}`}
      tabIndex={stop ? 0 : -1}
      onKeyDown={onKeyDown}
      {...on}
      className={cn(
        "group/message relative flex gap-3 px-(--gutter) transition-colors -outline-offset-2 hover:bg-row-hover",
        joined ? "py-0.5" : "pt-2 pb-0.5",
        (open || picking) && "bg-row-hover max-sm:bg-accent", // or what it has opened could belong to the one above. Under the scrim of a sheet the lighter one hardly shows
        // The bar is a border: that stays where a system has colours of its own.
        forYou && "bg-brand-soft before:absolute before:inset-y-0 before:left-0 before:border-l-2 before:border-brand hover:bg-brand-soft",
        lit && "bg-selected [--text-faint:var(--text-dim)] hover:bg-selected",
        does && "pointer-coarse:select-none pointer-coarse:[-webkit-touch-callout:none]",
      )}
    >
      {does && over && (
        <div ref={actions} data-slot="message-actions" className="absolute -top-3.5 right-(--gutter) z-5 flex rounded-md border border-input bg-card shadow-sm max-sm:invisible">
          <Actions message={message} author={author.name} whose={whose} open={open} setOpen={setOpen} reacts={reacts} onThread={onThread} onEdit={onEdit} onDelete={onDelete} />
        </div>
      )}
      {joined ? (
        // The name of the message says it, so this is for the eye alone.
        <span aria-hidden="true" className="flex h-[22px] w-9 shrink-0 items-center justify-end max-sm:h-6">
          <time {...clock} className={cn("text-xs text-faint tabular-nums opacity-0 group-hover/message:opacity-100 group-focus-visible/message:opacity-100", open && "sm:opacity-100") /* a sheet says when it was */}>{shortTime(created_at)}</time>
        </span>
      ) : gone ? <span className="mt-0.5 size-9 shrink-0 rounded-full bg-accent" /> : <Reach value={inside}><AuthorFace {...who} className="mt-0.5" /></Reach>}
      <div className="min-w-0 max-w-200 flex-1">
        {!joined && (
          <div className="flex h-5 items-baseline gap-2 max-sm:h-[22px]">
            {gone && <span className="-mr-2 w-0 text-base">&nbsp;</span> /* the time stands as high as beside a name */}
            {!gone && <Reach value={inside}><AuthorName {...who} /></Reach>}
            {!gone && author.kind === "bot" && <Tag className="relative top-px self-center">Bot</Tag>}
            <time {...clock} className="shrink-0 text-xs text-faint tabular-nums">{at}</time>
          </div>
        )}
        {gone ? <p className="text-base text-faint italic">This message was deleted.</p>
          : editor || ((text !== "" || edited_at !== null || message.files.length === 0) && <Reach value={inside}><MessageText text={text} edited={edited_at} named={live ? message.named_user_ids : undefined} className={cn(sending && "animate-sending text-muted-foreground")} /></Reach>)}
        {!gone && filing && message.files.length > 0 && <Reach value={inside}><Files message={message} live={live} {...filing} /></Reach>}
        {!gone && reacting && message.reactions.length > 0 && <Reach value={inside}><Reactions message={message} whose={whose} adds={does && writes} {...reacting} /></Reach>}
        <Reach value={inside}>{children}</Reach>
      </div>
    </article>
  );
});

/** Whether a key made this press: such a click counts none. */
const byKey = ({ detail }: MouseEvent) => detail === 0;

type ActionsProps = Pick<Props, "message" | "onThread" | "onEdit" | "onDelete"> & { author: string; whose: string; open: boolean; setOpen: (open: Turn) => void; reacts: Reacts | undefined };
/** The picker of the toolbar. `back`: what has the focus after it, when that is not its button. */
type Reacts = { picking: boolean; setPicking: (open: Turn) => void; back: () => HTMLElement | null | undefined; reacting: Reacting };

/** The toolbar of a message. On a phone only its menu shows, as a sheet. */
function Actions({ message, author, whose, open, setOpen, reacts, onThread, onEdit, onDelete }: ActionsProps) {
  const phone = usePhone(), { created_at, edited_at } = message, edited = edited_at !== null && `Edited ${(sameDay(created_at, edited_at) ? time : moment)(edited_at)}`;
  // The focus is back at the button for who works with the keyboard. After a press it goes on to the page: with the mouse gone it would hold the toolbar here. An edit and the question take it themselves.
  const page = useRef<Element | null>(null), taken = useRef(false);
  const back = (how: string) => { const gone = taken.current; taken.current = false; return gone ? false : how === "keyboard" || front(page.current); };
  const take = async (what: string, said: string) => {
    if (await copy(what)) toast(said);
    else toast("That didn’t work. Try again.", { kind: "error" });
  };
  const { channel_id, id, thread_id } = message, address = thread_id === null ? `/c/${channel_id}?m=${id}` : `/c/${channel_id}/t/${thread_id}?m=${id}`;
  const menu = (
    <Menu
      align="end"
      inset={-1} // the border of the toolbar
      open={open}
      onOpenChange={(opens) => setOpen(opens)}
      onOpenChangeComplete={(opens) => { if (!opens) setOpen("closed"); }}
      back={back}
      trigger={<IconButton ref={(button) => { page.current = pageOf(button) ?? page.current; }} icon="more" label={`More about ${whose} message`} size="sm" className="data-popup-open:bg-accent" />}
    >
      {phone && <MenuTitle title={author} text={<>{moment(created_at)}{edited && <><br />{edited}</>}<span dir="auto" title={inWords(message)} className="mt-1 block truncate text-foreground">{inWords(message)}</span></>} />}
      {phone && reacts && (
        <MenuFaces label="React">
          {QUICK.map((emoji) => {
            const { me, onReact } = reacts.reacting, on = message.reactions.some((one) => one.emoji === emoji && one.user_ids.includes(me));
            return <MenuFace key={emoji} label={`${emoji}${on ? ", you reacted" : ""}`} on={on} onClick={() => onReact(message, emoji, !on)}>{emoji}</MenuFace>;
          })}
          <MenuFace label="Another emoji" onClick={() => { taken.current = true; reacts.setPicking(true); }}><Icon name="smile" size={24} className="text-muted-foreground" /></MenuFace>
        </MenuFaces>
      )}
      {phone && onThread && <MenuItem icon="comment" onClick={() => { taken.current = true; onThread(message, false); }}>Reply in thread</MenuItem>}
      {message.text !== "" && <MenuItem icon="copy" onClick={() => void take(message.text, "Copied.")}>Copy text</MenuItem>}
      <MenuItem icon="link" onClick={() => void take(`${location.origin}${base()}${address}`, "Link copied.")}>Copy link</MenuItem>
      {onEdit && <MenuItem icon="edit" onClick={(event) => { taken.current = true; onEdit(message, byKey(event)); }}>Edit</MenuItem>}
      {onDelete && <MenuLine />}
      {onDelete && <MenuItem icon="trash" danger onClick={(event) => { taken.current = true; onDelete(message, byKey(event)); }}>Delete</MenuItem>}
    </Menu>
  );
  return (
    <>
      {reacts && (
        <EmojiPicker
          open={reacts.picking}
          setOpen={reacts.setPicking}
          onClosed={() => reacts.setPicking("closed")}
          align="end"
          back={reacts.back}
          onPick={(emoji) => reacts.reacting.onReact(message, emoji, true)}
          trigger={<IconButton icon="smile" label={`React to ${whose} message`} keys="R" size="sm" className="data-popup-open:bg-accent" />}
        />
      )}
      {onThread && !phone && <IconButton icon="comment" label={`Reply in thread to ${whose} message`} keys="T" size="sm" onClick={() => onThread(message, false)} />}
      {menu}
    </>
  );
}

/** What a button has opened, which is on the screen until it is closed. */
type Opened = "closed" | "open" | "closing";
type Turn = boolean | "closed";

/** Whether somebody is at a message: with the mouse, with the focus that a key gave it, in its picker, or in its menu, which a finger opens that stays on it. */
function useNear(does: boolean, row: RefObject<HTMLElement | null>) {
  const [mouse, setMouse] = useState(false), [focus, setFocus] = useState(false), [inside, setInside] = useState(false), [menu, setMenu] = useState<Opened>("closed"), [picker, setPicker] = useState<Opened>("closed");
  const actions = useRef<HTMLDivElement>(null);
  const turned = (now: Turn): Opened => (now === "closed" ? now : now ? "open" : "closing");
  const isAt = () => { const at = document.activeElement; return !!at && !!row.current?.contains(at) && (at.matches(":focus-visible") || !!actions.current?.contains(at)); };
  // An edit takes the toolbar away, and with it what that had open: nobody tells then that it has closed.
  if (!does && menu !== "closed") setMenu("closed");
  if (!does && picker !== "closed") setPicker("closed");
  // What the toolbar has opened takes the focus, and gives it back to a button that must still be there. Then it shows where the focus is.
  const opened = menu !== "closed" || picker !== "closed";
  useEffect(() => (opened ? () => void requestAnimationFrame(() => setFocus(isAt())) : undefined), [opened]);
  // Not in what a button of it has opened: that lies elsewhere.
  const hold = useHold(() => setMenu("open"), ({ target, currentTarget }) => does && currentTarget.contains(target as Element) && !(target as Element).closest("button:not([data-slot=picture]), textarea, video, audio"));

  return {
    over: mouse || focus || opened,
    /** The focus is in it, however it came there. */
    inside,
    actions,
    open: menu === "open",
    setOpen: (now: Turn) => setMenu(turned(now)),
    picking: picker === "open",
    setPicking: (now: Turn) => setPicker(turned(now)),
    on: {
      // For React what a button has opened is in the message too, and the mouse never leaves what is taken away.
      onPointerOver: ({ pointerType, target, currentTarget }: PointerEvent) => { if (pointerType !== "touch") setMouse(currentTarget.contains(target as Element)); },
      onPointerLeave: () => setMouse(false),
      onFocus: ({ target, currentTarget }: FocusEvent) => { if (currentTarget.contains(target)) { setInside(true); setFocus(isAt()); } },
      onBlur: ({ currentTarget, relatedTarget }: FocusEvent) => {
        if (currentTarget.contains(relatedTarget)) return;
        setInside(false);
        if (!opened) setFocus(false); // else Tab would find the toolbar gone
      },
      ...hold,
    },
  };
}
