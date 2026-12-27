import { useQueryClient } from "@tanstack/react-query";
import { type ComponentProps, type KeyboardEvent, type Ref, useEffect, useImperativeHandle, useRef, useState } from "react";
import { call } from "@/api/client";
import type { Boot } from "@/api/events";
import { send } from "@/api/unsent";
import { IconButton } from "@/components/ui/icon-button";
import { focusPage, pageOf } from "@/lib/focus";
import { keep, kept } from "@/lib/kept";
import { pressed } from "@/lib/keys";
import { onTouch, usePhone } from "@/lib/phone";
import { type Channel, nameOf } from "./channels";
import { EmojiPicker } from "./EmojiPicker";
import { Typing, useTypists } from "./Typing";
import { useCompletions } from "./useCompletions";
import { measure, WriteBox } from "./WriteBox";

export type ComposerHandle = {
  /** Puts a text in the box that has lost its place, after what is there. The box has the focus, if nothing else has it. */
  take: (text: string) => void;
};

type Props = {
  ref?: Ref<ComposerHandle>;
  channel: Channel;
  boot: Boot;
  /** Writes in the thread of this message. */
  thread?: number;
  /** Up in the empty box. Says whether there is something to edit. */
  onEditLast: () => boolean;
};

/** The others hear that somebody writes this often at most, in ms. */
const TELL = 3_000;

/** Where a message stays that is not sent. */
export const draftKey = (channel: number, thread?: number) => (thread === undefined ? `draft.${channel}` : `draft.${channel}.${thread}`);
/** A text that has lost its place, after what is there. */
export const after = (text: string, more: string) => (text.trim() ? `${text}\n\n${more}` : more);

/** What one writes in. What is typed stays, with its channel or its thread, until it is sent. */
export function Composer({ ref, channel, boot, thread, onEditLast }: Props) {
  const { id } = channel, qc = useQueryClient(), box = useRef<HTMLTextAreaElement>(null);
  const draft = draftKey(id, thread), [text, setText] = useState(() => kept(draft) ?? "");
  const { shown } = measure(text, boot), completing = useCompletions(box, channel, boot);
  const type = (now: string) => { setText(now); keep(draft, now); };
  // Of a thread nobody hears.
  const typists = useTypists(id, boot), told = useRef(-Infinity);
  const onText = (now: string) => {
    type(now);
    if (thread !== undefined || !now.trim() || Date.now() - told.current < TELL) return;
    told.current = Date.now();
    void call("typing.start", { channel: id }).catch(() => {}); // the next letter says it again
  };
  useImperativeHandle(ref, () => ({
    take: (more) => {
      const page = pageOf(box.current), on = document.activeElement;
      if (more) type(after(text, more));
      if (on === document.body || on === page) focusPage(page);
    },
  }));
  const submit = () => {
    send(qc, boot.me.user.id, id, shown, thread);
    type("");
    if (!onTouch()) box.current?.focus();
  };

  // Who opens a conversation can write at once, unless they are somewhere already. Who opens a thread comes from there.
  useEffect(() => {
    const field = box.current!;
    field.setSelectionRange(field.value.length, field.value.length); // after the draft
    if (!onTouch() && (thread !== undefined || document.activeElement?.matches("body, main"))) field.focus();
  }, []);

  const onKey = (event: KeyboardEvent) => {
    if (!text && pressed(event, "Up") && onEditLast()) event.preventDefault();
  };

  return <ComposerBox box={box} boot={boot} to={nameOf(channel, boot)} inThread={thread !== undefined} text={text} onText={onText} typists={thread === undefined ? typists : undefined} onSubmit={submit} onKey={onKey} completing={completing} />;
}

type BoxProps = Pick<ComponentProps<typeof WriteBox>, "box" | "boot" | "text" | "onText" | "onSubmit" | "onKey" | "completing"> & { /** "#general", "Tom Becker" */ to: string; inThread?: boolean; /** The names of who else writes here. */ typists?: string[] };

/** What it looks like. `onSubmit` comes only with a text that can go. */
export function ComposerBox({ to, inThread = false, typists = [], text, onSubmit, ...props }: BoxProps) {
  const phone = usePhone(), typing = typists.length > 0 && <Typing who={typists} />;
  const { shown, left } = measure(text, props.boot), ready = shown !== "" && left >= 0, submit = () => { if (ready) onSubmit(); };
  const insert = (what: (before: string) => string) => {
    const field = props.box.current!;
    field.focus();
    document.execCommand("insertText", false, what(field.value.slice(0, field.selectionStart))); // as if it was typed
  };
  const [picking, setPicking] = useState(false);
  return (
    <div className="relative shrink-0 px-(--gutter) max-sm:pb-2">
      {/* A phone has no line below: there it lies over the end of the list, and moves nothing. */}
      {phone && typing && <div className="absolute inset-x-0 bottom-full flex h-6 items-center bg-background px-(--gutter) text-xs text-faint">{typing}</div>}
      <WriteBox
        {...props}
        label={inThread ? "Reply in thread" : `Message ${to}`}
        placeholder={inThread ? "Reply…" : `Message ${to}`}
        text={text}
        onSubmit={submit}
        // On a phone the line lies over it, so that its 44 px are all for the button.
        className="max-sm:flex-row max-sm:items-end max-sm:rounded-[22px] max-sm:border-0 max-sm:before:pointer-events-none max-sm:before:absolute max-sm:before:inset-0 max-sm:before:rounded-[inherit] max-sm:before:border max-sm:before:border-inherit"
        start={!phone && typing}
        below={text && !onTouch() && <p className="shrink-0">Shift+Enter for a new line</p>}
        lineClass="max-sm:hidden"
      >
        <div className="flex shrink-0 justify-between sm:px-2 sm:pb-1.5">
          <div className="flex">
            <IconButton icon="at" label={`Mention someone${inThread ? " in thread" : ""}`} size="sm" onClick={() => insert((before) => (/(^|\s)$/.test(before) ? "@" : " @"))} className="max-sm:hidden" />
            <EmojiPicker
              open={picking}
              setOpen={setPicking}
              align="start"
              trigger={<IconButton icon="smile" label={`Add an emoji${inThread ? " in thread" : ""}`} size="sm" className="aria-expanded:bg-accent" />}
              back={() => props.box.current}
              onPick={(emoji) => insert(() => emoji)}
            />
          </div>
          {/* On a phone a circle of 36 px in the 44 px that take the press. */}
          <IconButton icon="send" label={inThread ? "Send to thread" : "Send"} size="sm" variant="primary" disabled={!ready} onClick={submit} className="max-sm:rounded-full max-sm:border-4 max-sm:bg-clip-padding" />
        </div>
      </WriteBox>
    </div>
  );
}
