import { useEffect, useRef, useState } from "react";
import { copy, copyYourself } from "@/lib/copy";
import { Icon } from "./icon";

/** The number of a request that went wrong, small under what is said about it: whoever runs the server finds with it what happened. A press copies it. */
export function RequestNumber({ number, tabIndex }: { number: string; tabIndex?: number }) {
  const text = useRef<HTMLSpanElement>(null), [last, setLast] = useState<{ done: boolean }>(); // an object, so that each press starts the 2 seconds again
  useEffect(() => {
    if (!last?.done) return;
    const timer = setTimeout(() => setLast(undefined), 2000);
    return () => clearTimeout(timer);
  }, [last]);
  const press = async () => {
    const done = await copy(number);
    if (!done) getSelection()?.selectAllChildren(text.current!); // for the person, who then presses the keys
    setLast({ done });
  };
  return (
    <span className="mt-0.5 block">
      <button
        type="button"
        tabIndex={tabIndex}
        data-slot="request-number"
        title="Copy this for the person who runs the server"
        onClick={() => void press()}
        // It takes the mouse in 24 px, on a phone a finger in 44, and no more room than its line.
        className="relative cursor-pointer rounded-sm [text-align:inherit] text-xs text-muted-foreground select-text hover:text-foreground after:absolute after:-inset-x-1 after:-inset-y-1 max-sm:after:-inset-x-2 max-sm:after:-inset-y-[13px]"
      >
        Number <span ref={text}>{number}</span>
        <Icon name="copy" className="ml-1 inline size-3 align-[-0.125em]" />
        <span aria-live="polite">{last && ` · ${last.done ? "Copied" : copyYourself()}`}</span>
      </button>
    </span>
  );
}
