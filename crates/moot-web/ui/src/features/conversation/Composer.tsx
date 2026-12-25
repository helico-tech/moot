import { useQueryClient } from "@tanstack/react-query";
import { type ComponentProps, type KeyboardEvent, useEffect, useRef, useState } from "react";
import type { Boot } from "@/api/events";
import { send } from "@/api/unsent";
import { IconButton } from "@/components/ui/icon-button";
import { keep, kept } from "@/lib/kept";
import { pressed } from "@/lib/keys";
import { onTouch } from "@/lib/phone";
import type { Channel } from "./channels";
import { useCompletions } from "./useCompletions";
import { measure, WriteBox } from "./WriteBox";

type Props = {
  channel: Channel;
  boot: Boot;
  /** Writes in the thread of this message. */
  thread?: number;
  /** Up in the empty box. Says whether there is something to edit. */
  onEditLast: () => boolean;
};

/** What one writes in. What is typed stays, with its channel or its thread, until it is sent. */
export function Composer({ channel, boot, thread, onEditLast }: Props) {
  const { id, name } = channel, qc = useQueryClient(), box = useRef<HTMLTextAreaElement>(null);
  const draft = thread === undefined ? `draft.${id}` : `draft.${id}.${thread}`, [text, setText] = useState(() => kept(draft) ?? "");
  const { shown } = measure(text, boot), completing = useCompletions(box, channel, boot);
  const type = (now: string) => { setText(now); keep(draft, now); };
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

  return <ComposerBox box={box} boot={boot} name={name} inThread={thread !== undefined} text={text} onText={type} onSubmit={submit} onKey={onKey} completing={completing} />;
}

type BoxProps = Pick<ComponentProps<typeof WriteBox>, "box" | "boot" | "text" | "onText" | "onSubmit" | "onKey" | "completing"> & Pick<Channel, "name"> & { inThread?: boolean };

/** What it looks like. `onSubmit` comes only with a text that can go. */
export function ComposerBox({ name, inThread = false, text, onSubmit, ...props }: BoxProps) {
  const { shown, left } = measure(text, props.boot), ready = shown !== "" && left >= 0, submit = () => { if (ready) onSubmit(); };
  const mention = () => {
    const field = props.box.current!;
    field.focus();
    document.execCommand("insertText", false, /(^|\s)$/.test(field.value.slice(0, field.selectionStart)) ? "@" : " @"); // as if it was typed
  };
  return (
    <div className="shrink-0 px-(--gutter) max-sm:pb-2">
      <WriteBox
        {...props}
        label={inThread ? "Reply in thread" : `Message #${name}`}
        placeholder={inThread ? "Reply…" : `Message #${name}`}
        text={text}
        onSubmit={submit}
        // On a phone the line lies over it, so that its 44 px are all for the button.
        className="max-sm:flex-row max-sm:items-end max-sm:rounded-[22px] max-sm:border-0 max-sm:before:pointer-events-none max-sm:before:absolute max-sm:before:inset-0 max-sm:before:rounded-[inherit] max-sm:before:border max-sm:before:border-inherit"
        below={text && !onTouch() && <p>Shift+Enter for a new line</p>}
        lineClass="max-sm:hidden"
      >
        <div className="flex shrink-0 justify-between sm:px-2 sm:pb-1.5">
          <IconButton icon="at" label={inThread ? "Mention someone in thread" : "Mention someone"} size="sm" onClick={mention} className="max-sm:hidden" />
          {/* On a phone a circle of 36 px in the 44 px that take the press. */}
          <IconButton icon="send" label={inThread ? "Send to thread" : "Send"} size="sm" variant="primary" disabled={!ready} onClick={submit} className="max-sm:rounded-full max-sm:border-4 max-sm:bg-clip-padding" />
        </div>
      </WriteBox>
    </div>
  );
}
