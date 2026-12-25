import { type FocusEvent, type KeyboardEvent, memo, type PointerEvent, type ReactNode, type TouchEvent, useEffect, useRef, useState } from "react";
import type { Message as Of } from "@/api/messages";
import { Avatar, type Face } from "@/components/ui/avatar";
import { IconButton } from "@/components/ui/icon-button";
import { Menu, MenuItem, MenuLine, MenuTitle } from "@/components/ui/menu";
import { Tag } from "@/components/ui/tag";
import { toast } from "@/components/ui/toast";
import { copy } from "@/lib/copy";
import { front, pageOf } from "@/lib/focus";
import { moment, sameDay, shortMoment, shortTime, time } from "@/lib/format";
import { pressed } from "@/lib/keys";
import { MessageText } from "@/lib/markdown";
import { usePhone } from "@/lib/phone";
import { cn } from "@/lib/utils";

const JOINS = 5 * 60_000;
const PRESS = 400; // ms that a finger stays on a message
const SLIP = 10; // px that it may move meanwhile

/** Whether it belongs to the one before it: the same author, soon after it, on the same day, and both are still there (ui.md, section 6). */
export const joins = (message: Of, before: Of | undefined) =>
  before !== undefined && before.user_id === message.user_id && message.created_at - before.created_at < JOINS && sameDay(message.created_at, before.created_at) && before.deleted_at === null && message.deleted_at === null;

/** What one can do with it. `keyed`: with a key on the message, which then has the focus again. */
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

export const Message = memo(function Message({ message, author, joined, stop, lit, sending = false, live = false, mine = false, forYou = false, today, onThread, onEdit, onDelete, editor, children }: Props) {
  const { text, created_at, edited_at, deleted_at } = message, at = today === undefined || sameDay(created_at, today) ? time(created_at) : shortMoment(created_at, today), clock = { dateTime: new Date(created_at).toISOString(), title: moment(created_at) };
  const gone = deleted_at !== null, does = live && !gone && !editor;
  const { over, actions, open, setOpen, on } = useNear(does);

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (event.target !== event.currentTarget) return;
    // Of a deleted one there is still the thread.
    const act = live && !editor && pressed(event, "T") ? onThread : !does ? undefined : pressed(event, "E") ? onEdit : pressed(event, "Delete") ? onDelete : undefined;
    if (!act) return;
    event.preventDefault();
    act(message, true);
  };

  return (
    <article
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
        open && "bg-row-hover", // or its menu could belong to the one above
        // The bar is a border: that stays where a system has colours of its own.
        forYou && "bg-brand-soft before:absolute before:inset-y-0 before:left-0 before:border-l-2 before:border-brand hover:bg-brand-soft",
        lit && "bg-selected [--text-faint:var(--text-dim)] hover:bg-selected",
        does && "pointer-coarse:select-none pointer-coarse:[-webkit-touch-callout:none]",
      )}
    >
      {does && over && (
        <div ref={actions} data-slot="message-actions" className="absolute -top-3.5 right-(--gutter) z-5 flex rounded-md bg-card shadow-sm max-sm:invisible">
          <Actions message={message} author={author.name} whose={mine ? "your" : `${author.name}’s`} open={open} setOpen={setOpen} onThread={onThread} onEdit={onEdit} onDelete={onDelete} />
        </div>
      )}
      {joined ? (
        // The name of the message says it, so this is for the eye alone.
        <span aria-hidden="true" className="flex h-[22px] w-9 shrink-0 items-center justify-end max-sm:h-6">
          <time {...clock} className={cn("text-xs text-faint tabular-nums opacity-0 group-hover/message:opacity-100 group-focus-visible/message:opacity-100", open && "opacity-100")}>{shortTime(created_at)}</time>
        </span>
      ) : gone ? <span className="mt-0.5 size-9 shrink-0 rounded-full bg-accent" /> : <Avatar user={author} className="mt-0.5" />}
      <div className="min-w-0 max-w-200 flex-1">
        {!joined && (
          <div className="flex h-5 items-baseline gap-2 max-sm:h-[22px]">
            {gone && <span className="-mr-2 w-0 text-base">&nbsp;</span> /* the time stands as high as beside a name */}
            {!gone && <span data-slot="message-author" title={author.name} className="truncate text-base font-semibold">{author.name}</span>}
            {!gone && author.kind === "bot" && <Tag className="self-center">Bot</Tag>}
            <time {...clock} className="shrink-0 text-xs text-faint tabular-nums">{at}</time>
          </div>
        )}
        {gone ? <p className="text-base text-faint italic">This message was deleted.</p>
          : editor || <MessageText text={text} edited={edited_at} named={live ? message.mentions : undefined} className={cn(sending && "animate-sending text-muted-foreground")} />}
        {children}
      </div>
    </article>
  );
});

type ActionsProps = Pick<Props, "message" | "onThread" | "onEdit" | "onDelete"> & { author: string; whose: string; open: boolean; setOpen: (open: boolean | "closed") => void };

/** The toolbar of a message. On a phone only its menu shows, as a sheet. */
function Actions({ message, author, whose, open, setOpen, onThread, onEdit, onDelete }: ActionsProps) {
  const phone = usePhone(), { created_at, edited_at } = message, edited = edited_at !== null && `Edited ${(sameDay(created_at, edited_at) ? time : moment)(edited_at)}`;
  // The focus is back at the button for who works with the keyboard. After a press it goes on to the page: with the mouse gone it would hold the toolbar here. An edit and the question take it themselves.
  const page = useRef<Element | null>(null), taken = useRef(false);
  const back = (how: string) => { const gone = taken.current; taken.current = false; return gone ? false : how === "keyboard" || front(page.current); };
  const take = async (what: string, said: string) => {
    if (await copy(what)) toast(said);
    else toast("That didn’t work. Try again.", { kind: "error" });
  };
  const { channel_id, id, thread_id } = message, address = thread_id === null ? `/c/${channel_id}?m=${id}` : `/c/${channel_id}/t/${thread_id}?m=${id}`;
  return (<>
    {onThread && !phone && <IconButton icon="comment" label={`Reply in thread to ${whose} message`} size="sm" variant="outline" onClick={() => onThread(message, false)} className="rounded-r-none border-r-0" />}
    <Menu
      align="end"
      open={open}
      onOpenChange={(opens) => setOpen(opens)}
      onOpenChangeComplete={(opens) => { if (!opens) setOpen("closed"); }}
      back={back}
      trigger={<IconButton ref={(button) => { page.current = pageOf(button) ?? page.current; }} icon="more" label={`More about ${whose} message`} size="sm" variant="outline" className={cn("data-popup-open:bg-accent", onThread && !phone && "rounded-l-none")} />}
    >
      {phone && <MenuTitle title={author} text={<>{moment(created_at)}{edited && <><br />{edited}</>}</>} />}
      {phone && onThread && <MenuItem icon="comment" onClick={() => { taken.current = true; onThread(message, false); }}>Reply in thread</MenuItem>}
      <MenuItem icon="copy" onClick={() => void take(message.text, "Copied.")}>Copy text</MenuItem>
      <MenuItem icon="link" onClick={() => void take(`${location.origin}${address}`, "Link copied.")}>Copy link</MenuItem>
      {onEdit && <MenuItem icon="edit" onClick={() => { taken.current = true; onEdit(message, false); }}>Edit</MenuItem>}
      {onDelete && <MenuLine />}
      {onDelete && <MenuItem icon="trash" danger onClick={() => { taken.current = true; onDelete(message, false); }}>Delete</MenuItem>}
    </Menu>
  </>);
}

/** Whether somebody is at a message: with the mouse, with the focus that a key gave it, or in its menu, which a finger opens that stays on it. */
function useNear(does: boolean) {
  const [mouse, setMouse] = useState(false), [focus, setFocus] = useState(false), [menu, setMenu] = useState<"closed" | "open" | "closing">("closed");
  const actions = useRef<HTMLDivElement>(null), finger = useRef<{ x: number; y: number; timer: ReturnType<typeof setTimeout>; held: boolean }>(undefined);

  const lift = () => { clearTimeout(finger.current?.timer); finger.current = undefined; };
  useEffect(() => lift, []);
  const setOpen = (now: boolean | "closed") => setMenu(now === "closed" ? now : now ? "open" : "closing");

  return {
    over: mouse || focus || menu !== "closed",
    actions,
    open: menu === "open",
    setOpen,
    on: {
      onPointerEnter: ({ pointerType }: PointerEvent) => { if (pointerType !== "touch") setMouse(true); },
      onPointerLeave: () => setMouse(false),
      onFocus: ({ target }: FocusEvent) => setFocus(target.matches(":focus-visible") || !!actions.current?.contains(target)),
      onBlur: ({ currentTarget, relatedTarget }: FocusEvent) => { if (!currentTarget.contains(relatedTarget)) setFocus(false); }, // else Tab would find the toolbar gone
      onTouchStart: ({ touches, target }: TouchEvent) => {
        lift();
        if (!does || touches.length > 1 || (target as Element).closest("button, textarea")) return;
        const { clientX: x, clientY: y } = touches[0]!;
        const timer = setTimeout(() => { if (finger.current) finger.current.held = true; setMenu("open"); }, PRESS);
        finger.current = { x, y, timer, held: false };
      },
      onTouchMove: ({ touches }: TouchEvent) => {
        const from = finger.current, { clientX: x, clientY: y } = touches[0]!;
        if (from && Math.hypot(x - from.x, y - from.y) > SLIP) lift();
      },
      onTouchCancel: lift,
      // The press is over: without this what lies under the finger by now, such as an item of the menu, gets a click.
      onTouchEnd: (event: TouchEvent) => { if (finger.current?.held) event.preventDefault(); lift(); },
      // Android's own menu for a link that a finger stays on.
      onContextMenu: (event: { preventDefault: () => void }) => { if (finger.current) event.preventDefault(); },
    },
  };
}
