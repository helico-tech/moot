import { useQueryClient } from "@tanstack/react-query";
import { type KeyboardEvent, type MouseEvent, useEffect, useId, useRef, useState } from "react";
import type { Boot } from "@/api/events";
import { send } from "@/api/unsent";
import { IconButton } from "@/components/ui/icon-button";
import { BareTextarea } from "@/components/ui/textarea";
import { keep, kept } from "@/lib/kept";
import { onApple } from "@/lib/keys";
import { onTouch } from "@/lib/phone";
import { block, length } from "@/lib/text";
import { cn } from "@/lib/utils";
import type { Channel } from "./channels";

const NEAR = 500; // characters before the limit
const MARKS: Record<string, string> = { b: "**", i: "_" };

/** What one writes in. What is typed stays, with its channel, until it is sent. */
export function Composer({ channel: { id, name }, boot }: { channel: Channel; boot: Boot }) {
  const qc = useQueryClient(), box = useRef<HTMLTextAreaElement>(null), told = useId();
  const [text, setText] = useState(() => kept(`draft.${id}`) ?? "");
  const shown = block(text), left = boot.max_message - length(shown), ready = shown !== "" && left >= 0;
  const type = (now: string) => { setText(now); keep(`draft.${id}`, now); };
  const submit = () => {
    if (!ready) return;
    send(qc, boot.me.user.id, id, shown);
    type("");
    if (!onTouch()) box.current?.focus();
  };

  // Who opens a conversation can write at once, unless they are somewhere already.
  useEffect(() => {
    const field = box.current!;
    field.setSelectionRange(field.value.length, field.value.length); // after the draft
    if (!onTouch() && document.activeElement?.matches("body, main")) field.focus();
  }, []);

  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    // While an input method is composing, the keys are its own. Safari ends that just before it tells of the Enter.
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    if (event.key === "Enter" && !event.shiftKey && !onTouch()) {
      event.preventDefault();
      return submit();
    }
    const mark = MARKS[event.key.toLowerCase()];
    if (!mark || event.shiftKey || event.altKey || !(onApple ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey)) return;
    event.preventDefault();
    const { selectionStart: from, selectionEnd: to, value } = event.currentTarget;
    // As if it was typed: the browser's own undo takes it back.
    document.execCommand("insertText", false, mark + value.slice(from, to) + mark);
    box.current?.setSelectionRange(from + mark.length, to + mark.length);
  };

  // A press beside the text is one on the text, and one on the button leaves the focus where it is: on a phone the keyboard stays open.
  const onMouseDown = (event: MouseEvent) => {
    if (event.target === box.current) return;
    event.preventDefault();
    if (!(event.target as Element).closest("button")) box.current?.focus();
  };

  const near = left <= NEAR, over = -left;
  return (
    <div className="shrink-0 px-(--gutter) max-sm:pb-2">
      <div
        data-slot="composer"
        role="group"
        aria-label={`Message #${name}`}
        onMouseDown={onMouseDown}
        // On a phone the line lies over it, so that its 44 px are all for the button.
        className="relative flex cursor-text flex-col rounded-lg border border-input bg-card transition-colors has-[textarea:focus]:border-control sm:max-h-[40dvh] max-sm:flex-row max-sm:items-end max-sm:rounded-[22px] max-sm:border-0 max-sm:before:pointer-events-none max-sm:before:absolute max-sm:before:inset-0 max-sm:before:rounded-[inherit] max-sm:before:border max-sm:before:border-inherit"
      >
        <BareTextarea
          ref={box}
          dir="auto"
          value={text}
          aria-label={`Message #${name}`}
          aria-describedby={near ? told : undefined}
          placeholder={`Message #${name}`}
          onChange={(event) => type(event.target.value)}
          onKeyDown={onKeyDown}
        />
        <div className="flex shrink-0 justify-end sm:px-2 sm:pb-1.5">
          {/* On a phone a circle of 36 px in the 44 px that take the press. */}
          <IconButton icon="send" label="Send" size="sm" variant="primary" disabled={!ready} onClick={submit} className="max-sm:rounded-full max-sm:border-4 max-sm:bg-clip-padding" />
        </div>
      </div>
      <div className={cn("flex h-6 items-center justify-end gap-4 text-xs text-faint", !near && "max-sm:hidden")}>
        {near ? <p id={told} className={cn("tabular-nums", over > 0 && "text-destructive")}>{over > 0 ? `${over} ${over === 1 ? "character" : "characters"} too long` : `${left} ${left === 1 ? "character" : "characters"} left`}</p>
          : text && !onTouch() && <p>Shift+Enter for a new line</p>}
      </div>
    </div>
  );
}
