import { type ComponentProps, useState } from "react";
import { words } from "@/api/client";
import { Button } from "@/components/ui/button";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { toast } from "@/components/ui/toast";

type Props = Pick<ComponentProps<typeof Dialog>, "title" | "open" | "back"> & {
  text: string;
  /** What its button says. */
  verb: string;
  /** Nothing is lost by it. */
  safe?: boolean;
  onClose: () => void;
  /** It stays open until this is done, and when it fails. */
  onYes: () => Promise<void>;
};

/** Asks before something is done to a channel, a person or a passkey. */
export function Ask({ verb, safe = false, onClose, onYes, ...props }: Props) {
  const [sending, setSending] = useState(false);
  const yes = async () => {
    setSending(true);
    try {
      await onYes();
      onClose();
    } catch (error) {
      toast(words(error), { kind: "error" });
    }
    setSending(false);
  };
  return (
    <Dialog
      kind="confirm"
      onOpenChange={onClose}
      buttons={<><DialogClose /><Button variant={safe ? "primary" : "danger"} loading={sending} onClick={() => void yes()}>{verb}</Button></>}
      {...props}
    />
  );
}
