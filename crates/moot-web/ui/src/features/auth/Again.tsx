import { useRef, useState } from "react";
import { ApiError, call } from "@/api/client";
import { showPasskey } from "@/api/passkey";
import { Button } from "@/components/ui/button";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { useStill } from "@/lib/still";
import { usePress } from "./press";

/**
 * What a press on a page wants done, whether somebody `still` waits for it, and what goes when a passkey is asked for first: the
 * dialog that it came from. Undefined: they would not, or nobody waits for it any more. What has to follow in any case is part of the work.
 */
type Fresh = <T>(work: () => Promise<T>, still: () => boolean, away?: () => void) => Promise<T | undefined>;

/**
 * For whatever hands an account to somebody: the server wants to have seen a passkey just before. `fresh` does it, and when the server
 * asks for one, shows the dialog and does it once more. That stays until it is done. `dialog` stands on the page.
 * `account`: of whom the page is. `back`: what has the focus after it.
 */
export function usePasskeyAgain(account: number, back: () => Element | null) {
  const [open, setOpen] = useState(false), answer = useRef<(shown: boolean) => void>(undefined), { press, busy, waits, notice, restart } = usePress(), asks = useStill(open);

  const fresh: Fresh = async (work, still, away) => {
    try {
      const done = await work();
      return still() ? done : undefined;
    } catch (error) {
      if (!(error instanceof ApiError && error.field === "session")) throw error;
    }
    if (!still()) return;
    away?.();
    restart();
    setOpen(true);
    const shown = await new Promise<boolean>((resolve) => { answer.current = resolve; });
    if (!shown) return;
    const here = asks();
    try {
      const done = await work();
      return here() ? done : undefined;
    } finally {
      if (here()) setOpen(false);
    }
  };
  const use = async () => {
    const shown = await press(async (asking) => {
      const { id } = await call("auth.finish", await asking(showPasskey(await call("auth.start", {}))));
      if (id !== account) { location.reload(); await new Promise(() => {}); } // it was the passkey of somebody else: nothing goes out in their name
    });
    if (shown) answer.current?.(true);
  };

  const dialog = (
    <Dialog
      kind="confirm"
      title="Use your passkey again"
      text="So that nobody else can do this while you are away from your screen."
      open={open}
      onOpenChange={() => { setOpen(false); answer.current?.(false); }}
      back={back}
      buttons={<><DialogClose /><Button variant="primary" loading={busy !== undefined} disabled={waits} onClick={() => void use()}>{busy === "browser" ? "Look at your browser…" : "Use passkey"}</Button></>}
    >
      {notice}
    </Dialog>
  );
  return { fresh, dialog };
}
