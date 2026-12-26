import { type ReactNode, useEffect, useState } from "react";
import { ApiError, words } from "@/api/client";
import { FormNotice } from "@/components/ui/form-notice";

/** What a press waits for: the server, or the person at the browser's own window. */
export type Busy = "server" | "browser";
/** Around what is asked of the browser. */
type Asking = <T>(answer: Promise<T>) => Promise<T>;

/** The way of one press on these pages: to the server, mostly to the browser's own window, and back to the server. And what went wrong with it. */
export function usePress() {
  const [busy, setBusy] = useState<Busy>(), [wait, setWait] = useState<number>();
  const [failure, setFailure] = useState<{ text: string; times: number }>(); // `times`: the same words again are said again
  const forget = () => setFailure(undefined);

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
  /** Says whether all of it was done. After that the button stays busy, for the page goes. `elsewhere`: whether something else on the page says it. */
  const press = async (work: (asking: Asking) => Promise<void>, elsewhere?: (error: unknown) => boolean) => {
    if (wait) return false;
    setBusy("server");
    try {
      await work(asking);
      return true;
    } catch (error) {
      setBusy(undefined);
      if (elsewhere?.(error)) forget();
      else setFailure((before) => ({ text: words(error), times: (before?.times ?? 0) + 1 }));
      if (error instanceof ApiError && error.retryAfter) setWait(error.retryAfter);
      return false;
    }
  };
  const notice: ReactNode = failure && <FormNotice key={failure.times} kind="error">{failure.text}</FormNotice>;
  /** As if nothing was pressed yet. */
  const restart = () => { setBusy(undefined); forget(); };
  return { press, busy, waits: wait !== undefined, notice, forget, restart };
}
