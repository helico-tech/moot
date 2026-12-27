import { type ComponentProps, type ReactNode, useState } from "react";
import { words } from "@/api/client";
import { Button } from "@/components/ui/button";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { toast } from "@/components/ui/toast";
import { useStill } from "@/lib/still";

type Props = Pick<ComponentProps<typeof Dialog>, "title" | "open" | "back"> & {
  text: ReactNode;
  /** What its button says. */
  verb: string;
  /** What the one says that does nothing. */
  no?: string;
  /** Nothing is lost by it. */
  safe?: boolean;
  onClose: () => void;
  /** It stays open until this is done, and when it fails. `still`: whether this question is open yet. */
  onYes: (still: () => boolean) => Promise<void>;
};

/** Asks before something is done to a channel, a person or a passkey. */
export function Ask({ verb, no, safe = false, onClose, onYes, ...props }: Props) {
  const { open } = props, [sending, setSending] = useState(false), [was, setWas] = useState(open), waits = useStill(open === true);
  // The next question is asked with the same dialog, and nothing is under way for that one.
  if (was !== open) { setWas(open); setSending(false); }
  const yes = async () => {
    const still = waits();
    setSending(true);
    try {
      await onYes(still);
      if (still()) onClose();
    } catch (error) {
      toast(words(error), { kind: "error" });
    }
    if (still()) setSending(false);
  };
  return (
    <Dialog
      kind="confirm"
      onOpenChange={onClose}
      buttons={<><DialogClose>{no}</DialogClose><Button variant={safe ? "primary" : "danger"} loading={sending} onClick={() => void yes()}>{verb}</Button></>}
      {...props}
    />
  );
}
