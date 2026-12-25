import { useEffect, useRef } from "react";
import { say, useSaid } from "@/lib/say";
import { type Connection } from "./connection";

/** What only a screen reader has: the two regions that `say` speaks through. Here once, and always: one that comes with its text is not read. */
export function Voice({ connection: { trouble } }: { connection: Connection }) {
  const said = useSaid(), lost = trouble !== undefined, was = useRef(lost);
  useEffect(() => {
    if (was.current === lost) return;
    was.current = lost;
    say(lost ? "Connection lost" : "Connected", { now: true });
  }, [lost]);
  return [false, true].map((now) => (
    <div key={String(now)} aria-live={now ? "assertive" : "polite"} data-slot="voice" className="sr-only">
      {said.filter((one) => one.now === now).map(({ id, text }) => <p key={id}>{text}</p>)}
    </div>
  ));
}
