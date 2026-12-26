import { useRef, useState } from "react";
import { ApiError, call } from "@/api/client";
import { showPasskey } from "@/api/passkey";
import { Button } from "@/components/ui/button";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { usePress } from "./press";

/** What a press on a page wants done, and what goes when a passkey is asked for first: the dialog that it came from. */
type Fresh = <T>(work: () => Promise<T>, away?: () => void) => Promise<T | undefined>;

/**
 * For whatever hands an account to somebody: the server wants to have seen a passkey just before. `fresh` does it, and when the server
 * asks for one, shows the dialog and does it once more. Undefined: they would not, and nothing was done. `dialog` stands on the page.
 * `account`: of whom the page is. `back`: what has the focus after it.
 */
export function usePasskeyAgain(account: number, back: () => Element | null) {
  const [open, setOpen] = useState(false), answer = useRef<(shown: boolean) => void>(undefined), { press, busy, waits, notice, restart } = usePress();

  const fresh: Fresh = async (work, away) => {
    try {
      return await work();
    } catch (error) {
      if (!(error instanceof ApiError && error.field === "session")) throw error;
    }
    away?.();
    restart();
    setOpen(true);
    const shown = await new Promise<boolean>((resolve) => { answer.current = resolve; });
    return shown ? work() : undefined;
  };
  const end = (shown: boolean) => { setOpen(false); answer.current?.(shown); };
  const use = async () => {
    const shown = await press(async (asking) => {
      const { id } = await call("auth.finish", await asking(showPasskey(await call("auth.start", {}))));
      if (id !== account) { location.reload(); await new Promise(() => {}); } // it was the passkey of somebody else: nothing goes out in their name
    });
    if (shown) end(true);
  };

  const dialog = (
    <Dialog
      kind="confirm"
      title="Use your passkey again"
      text="So that nobody else can do this while you are away from your screen."
      open={open}
      onOpenChange={() => end(false)}
      back={back}
      buttons={<><DialogClose /><Button variant="primary" loading={busy !== undefined} disabled={waits} onClick={() => void use()}>{busy === "browser" ? "Look at your browser…" : "Use passkey"}</Button></>}
    >
      {notice}
    </Dialog>
  );
  return { fresh, dialog };
}
