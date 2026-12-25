import { useQueryClient } from "@tanstack/react-query";
import { type ComponentProps, useEffect, useEffectEvent, useRef, useState } from "react";
import { call, words } from "@/api/client";
import type { Boot } from "@/api/events";
import { changed, type Message } from "@/api/messages";
import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast";
import { taken } from "@/lib/esc";
import { focusPage } from "@/lib/focus";
import type { Channel } from "./channels";
import { useCompletions } from "./useCompletions";
import { measure, WriteBox } from "./WriteBox";

type Props = {
  message: Message;
  channel: Channel;
  boot: Boot;
  /** Somebody came here from the message, with a key: it has the focus again. Else the page has, to write on. */
  keyed: boolean;
  onDone: () => void;
  /** All of its text is gone. */
  onEmpty: () => void;
};

/** In place of the text of a message, while one changes it. */
export function Editor({ message, channel, boot, keyed, onDone, onEmpty }: Props) {
  const qc = useQueryClient(), box = useRef<HTMLTextAreaElement>(null), [text, setText] = useState(message.text), [sending, setSending] = useState(false);
  const { shown, left } = measure(text, boot), completing = useCompletions(box, channel, boot);

  useEffect(() => {
    const field = box.current!;
    field.focus({ preventScroll: true });
    field.setSelectionRange(field.value.length, field.value.length);
    field.closest("article")?.scrollIntoView({ block: "nearest" }); // the box is higher than the text was
  }, []);

  const leave = () => {
    if (keyed) box.current?.closest("article")?.focus();
    else focusPage(box.current?.closest("main"));
    onDone();
  };
  const save = async () => {
    if (left < 0 || sending) return;
    if (!shown) return onEmpty();
    if (shown === message.text) return leave();
    setSending(true);
    try {
      changed(qc, await call("message.edit", { message_id: message.id, text: shown }));
      leave();
    } catch (error) {
      toast(words(error), { kind: "error" });
      setSending(false);
    }
  };

  // Wherever the focus is: an edit closes before the pane does. What lies above the page keeps its Esc for itself.
  const onEsc = useEffectEvent((event: KeyboardEvent) => {
    if (event.key !== "Escape" || event.isComposing) return;
    taken.add(event);
    leave();
  });
  useEffect(() => {
    window.addEventListener("keydown", onEsc);
    return () => window.removeEventListener("keydown", onEsc);
  }, []);

  return <EditorBox box={box} boot={boot} text={text} onText={setText} onSubmit={() => void save()} onCancel={leave} busy={sending} completing={completing} />;
}

type BoxProps = Pick<ComponentProps<typeof WriteBox>, "box" | "boot" | "text" | "onText" | "onSubmit" | "busy" | "completing"> & { onCancel: () => void };

/** What it looks like. */
export function EditorBox({ onCancel, ...props }: BoxProps) {
  return (
    <div className="max-w-170 py-1 max-sm:[&_textarea]:pr-4">
      <WriteBox label="Edit message" {...props}>
        <div className="flex justify-end gap-2 px-2 pb-2">
          <Button size="sm" onClick={onCancel}>Cancel</Button>
          <Button size="sm" variant="primary" disabled={measure(props.text, props.boot).left < 0} loading={props.busy} onClick={props.onSubmit}>Save</Button>
        </div>
      </WriteBox>
    </div>
  );
}
