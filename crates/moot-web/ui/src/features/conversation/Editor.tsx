import { notifyManager, useQueryClient } from "@tanstack/react-query";
import { type ComponentProps, useEffect, useEffectEvent, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { call } from "@/api/client";
import { sorry } from "@/api/failed";
import type { Boot } from "@/api/events";
import { changed, type Message } from "@/api/messages";
import { Button } from "@/components/ui/button";
import { taken } from "@/lib/esc";
import { focusPage, pageOf } from "@/lib/focus";
import { keep, kept } from "@/lib/kept";
import { onTouch } from "@/lib/phone";
import type { Channel } from "./channels";
import { useCompletions } from "./useCompletions";
import { measure, WriteBox } from "./WriteBox";

type Props = {
  message: Message;
  channel: Channel;
  boot: Boot;
  /** Somebody came here from the message, with a key: it has the focus again. Else the page has, to write on. */
  keyed: boolean;
  /** Somebody comes back to an edit that they left open. It takes the focus only from nothing, and on a phone the keyboard stays away. */
  reopened?: boolean;
  onDone: () => void;
  /** All of its text is gone. */
  onEmpty: () => void;
};

/** Where a change stays that is not saved: until it is, or is given up. With its channel, for it goes when one is out of a private one. */
export const editKey = ({ channel_id, id }: Pick<Message, "channel_id" | "id">) => `edit.${channel_id}.${id}`;

/** In place of the text of a message, while one changes it. */
export function Editor({ message, channel, boot, keyed, reopened = false, onDone, onEmpty }: Props) {
  const qc = useQueryClient(), box = useRef<HTMLTextAreaElement>(null), [text, setText] = useState(() => kept(editKey(message)) ?? message.text), [sending, setSending] = useState(false);
  const { shown, left } = measure(text, boot), completing = useCompletions(box, channel, boot);
  const type = (now: string) => { setText(now); keep(editKey(message), now === message.text ? "" : now); };

  useEffect(() => {
    const field = box.current!, now = document.activeElement, page = pageOf(field);
    // Nor from the thread beside the channel, or the other way round.
    if (reopened && (onTouch() || !(now === document.body || now === page || (now instanceof HTMLTextAreaElement && now.value === "" && pageOf(now) === page)))) return;
    field.focus({ preventScroll: true });
    field.setSelectionRange(field.value.length, field.value.length);
    // The box is higher than the text was. The list that opens at one is on its way there, and would stop short.
    if (!reopened) field.closest("article")?.scrollIntoView({ block: "nearest" });
  }, []);

  const leave = () => {
    keep(editKey(message), "");
    if (!box.current) return;
    if (keyed) box.current.closest("article")?.focus();
    else focusPage(pageOf(box.current));
    onDone();
  };
  const save = async () => {
    if (left < 0 || sending) return;
    if (!shown && !message.files.length) return onEmpty();
    if (shown === message.text) return leave();
    setSending(true);
    try {
      changed(qc, await call("message.edit", { message_id: message.id, text: shown }));
      // Wait behind the cache notification so the old text never shows. Close at once there:
      // otherwise the list can flush the close while measuring the open editor in ResizeObserver.
      notifyManager.schedule(() => flushSync(leave));
    } catch (error) {
      sorry(error);
      setSending(false);
    }
  };

  // Wherever the focus is: an edit closes before the pane does. What lies above the page keeps its Esc for itself. With one in the channel and one in its thread it closes the one with the focus.
  const onEsc = useEffectEvent((event: KeyboardEvent) => {
    const at = document.activeElement?.closest("article [data-slot=composer]");
    if (event.key !== "Escape" || event.isComposing || taken.has(event) || (at && !at.contains(box.current))) return;
    taken.add(event);
    leave();
  });
  useEffect(() => {
    window.addEventListener("keydown", onEsc);
    return () => window.removeEventListener("keydown", onEsc);
  }, []);

  return <EditorBox box={box} boot={boot} text={text} onText={type} onSubmit={() => void save()} onCancel={leave} busy={sending} completing={completing} />;
}

type BoxProps = Pick<ComponentProps<typeof WriteBox>, "box" | "boot" | "text" | "onText" | "onSubmit" | "busy" | "completing"> & { onCancel: () => void };

/** What it looks like. */
export function EditorBox({ onCancel, ...props }: BoxProps) {
  return (
    <div className="max-w-170 py-1 max-sm:[&_textarea]:pr-4">
      <WriteBox label="Edit message" {...props}>
        <div className="flex items-center justify-end gap-2 px-2 pb-1.5">
          {!onTouch() && <p className="mr-auto pl-1 text-xs text-faint">Enter to save, Esc to cancel</p>}
          <Button size="sm" onClick={onCancel}>Cancel</Button>
          <Button size="sm" variant="primary" disabled={measure(props.text, props.boot).left < 0} loading={props.busy} onClick={props.onSubmit}>Save</Button>
        </div>
      </WriteBox>
    </div>
  );
}
