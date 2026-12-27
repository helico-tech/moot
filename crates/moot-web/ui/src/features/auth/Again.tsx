import { useRef, useState } from "react";
import { ApiError, call } from "@/api/client";
import { showPasskey } from "@/api/passkey";
import { LAYERS } from "@/app/back";
import { useServer } from "@/app/server";
import { Button } from "@/components/ui/button";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { toast } from "@/components/ui/toast";
import { useStill } from "@/lib/still";
import { usePress } from "./press";
import { leaveFor, useCameBack } from "./provider";

/**
 * What a press on a page wants done, whether somebody `still` waits for it, and what goes when a passkey is asked for first: the
 * dialog that it came from. Undefined: they would not, or nobody waits for it any more. What has to follow in any case is part of the work.
 */
type Fresh = <T>(work: () => Promise<T>, still: () => boolean, away?: () => void) => Promise<T | undefined>;

/** `still` for what a button of the page asks: nothing may open over what somebody has opened since. */
export const nothingOver = () => !document.querySelector(LAYERS);

/**
 * For whatever hands an account to somebody: the server wants to have seen a passkey just before. `fresh` does it, and when the server
 * asks for one, shows the dialog and does it once more. That stays until it is done. `dialog` stands on the page.
 * For who has no passkey but the login provider, the browser leaves the page, and they press once more when they are back.
 * `account`: of whom the page is. `back`: what has the focus after it.
 */
export function usePasskeyAgain(account: number, back: () => Element | null) {
  const [open, setOpen] = useState(false), answer = useRef<(shown: boolean) => void>(undefined), { press, busy, waits, notice, restart } = usePress(), asks = useStill(open);
  const { provider = "" } = useServer(), [there, setThere] = useState(false);
  useCameBack((why) => toast(why, { kind: "error" }));

  const fresh: Fresh = async (work, still, away) => {
    try {
      const done = await work();
      return still() ? done : undefined;
    } catch (error) {
      if (!(error instanceof ApiError && error.prove)) throw error;
      setThere(error.prove === "provider");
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
  const go = () => press(async () => leaveFor(await call("provider.again", { to: location.pathname })), undefined, "provider");

  const why = "So that nobody else can do this while you are away from your screen.";
  const dialog = (
    <Dialog
      kind="confirm"
      title={there ? `Sign in with ${provider} again` : "Use your passkey again"}
      text={there ? `${why} You come back to this page. Then do it once more.` : why}
      open={open}
      onOpenChange={() => { setOpen(false); answer.current?.(false); }}
      back={back}
      buttons={<><DialogClose />{there ? <Button variant="primary" wraps loading={busy !== undefined} disabled={waits} onClick={() => void go()}>Go to {provider}</Button> : <Button variant="primary" loading={busy !== undefined} disabled={waits} onClick={() => void use()}>{busy === "browser" ? "Look at your browser…" : "Use passkey"}</Button>}</>}
    >
      {notice}
    </Dialog>
  );
  return { fresh, dialog };
}
