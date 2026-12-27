import { useQueryClient } from "@tanstack/react-query";
import { type ComponentProps, useState } from "react";
import { ApiError, call, words } from "@/api/client";
import { changed, type Message } from "@/api/messages";
import { Button } from "@/components/ui/button";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { toast } from "@/components/ui/toast";
import { inWords } from "@/lib/files";

type Props = Pick<ComponentProps<typeof Dialog>, "trigger" | "open" | "back"> & {
  /** What it says. */
  text: string;
  onOpenChange: (open: boolean) => void;
  /** Deletes it. It stays open until that is done. */
  onDelete: () => Promise<void>;
};

/** Asks before a message goes. */
export function AskDelete({ text, onDelete, ...props }: Props) {
  const [sending, setSending] = useState(false);
  const remove = async () => { setSending(true); await onDelete(); setSending(false); };
  return (
    <Dialog
      kind="confirm"
      title="Delete this message?"
      text="It goes away for everyone."
      buttons={<><DialogClose /><Button variant="danger" loading={sending} onClick={() => void remove()}>Delete</Button></>}
      {...props}
    >
      <p dir="auto" title={text} className="line-clamp-3 border-s-3 border-input ps-3 wrap-anywhere text-muted-foreground">{text}</p>
    </Dialog>
  );
}

type RealProps = Pick<Props, "open" | "back"> & {
  message: Message;
  /** `gone`: it is deleted. */
  onClose: (gone: boolean) => void;
};

export function DeleteMessage({ message, open, back, onClose }: RealProps) {
  const qc = useQueryClient();
  const remove = async () => {
    try {
      await call("message.delete", { message_id: message.id, sure: true });
    } catch (error) {
      // Somebody else was faster.
      if (!(error instanceof ApiError && error.code === "not_found")) return toast(words(error), { kind: "error" });
    }
    onClose(true);
    changed(qc, { ...message, text: "", deleted_at: Date.now() });
  };
  return <AskDelete text={inWords(message)} open={open} back={back} onOpenChange={() => onClose(false)} onDelete={remove} />;
}
