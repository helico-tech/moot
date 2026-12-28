import { type ReactNode, useEffect, useState } from "react";
import { ApiError } from "@/api/client";
import { said } from "@/api/failed";
import { FormNotice } from "@/components/ui/form-notice";

/** What a press waits for: the server, the person at the browser's own window, or the browser on its way to the login provider. */
export type Busy = "server" | "browser" | "provider";
/** Around what is asked of the browser. */
type Asking = <T>(answer: Promise<T>) => Promise<T>;

/** The way of one press on these pages: to the server, mostly to the browser's own window, and back to the server. And what went wrong with it. */
export function usePress() {
  const [busy, setBusy] = useState<Busy>(), [wait, setWait] = useState<number>();
  const [failure, setFailure] = useState<{ text: ReactNode; times: number }>(); // `times`: the same words again are said again
  const forget = () => setFailure(undefined), say = (text: ReactNode) => setFailure((before) => ({ text, times: (before?.times ?? 0) + 1 }));

  useEffect(() => {
    if (!wait) return;
    const over = setTimeout(() => { setWait(undefined); forget(); }, wait * 1000);
    return () => clearTimeout(over);
  }, [wait]);

  const asking: Asking = async (answer) => {
    setBusy("browser");
    const given = await answer;
    setBusy("server");
    return given;
  };
  /** Says whether all of it was done. After that the button stays busy, for the page goes. `elsewhere`: whether something else on the page says it. `as`: what it waits for first. */
  const press = async (work: (asking: Asking) => Promise<void>, elsewhere?: (error: unknown) => boolean, as: Busy = "server") => {
    if (wait) return false;
    setBusy(as);
    try {
      await work(asking);
      return true;
    } catch (error) {
      setBusy(undefined);
      if (elsewhere?.(error)) forget();
      else say(said(error));
      if (error instanceof ApiError && error.retryAfter) setWait(error.retryAfter);
      return false;
    }
  };
  const notice: ReactNode = failure && <FormNotice key={failure.times} kind="error">{failure.text}</FormNotice>;
  /** As if nothing was pressed yet. */
  const restart = () => { setBusy(undefined); forget(); };
  return { press, busy, waits: wait !== undefined, notice, say, forget, restart };
}
