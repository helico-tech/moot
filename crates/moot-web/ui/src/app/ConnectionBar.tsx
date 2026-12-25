import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { PageBar } from "@/components/ui/page-bar";
import { cn } from "@/lib/utils";
import { type Connection, hasBar, useConnection } from "./connection";

/** Whole seconds until then, and 0 once it is past. */
function useSeconds(until: number) {
  const left = () => Math.max(0, Math.ceil((until - Date.now()) / 1000)), [seconds, setSeconds] = useState(left);
  useEffect(() => {
    setSeconds(left());
    const timer = setInterval(() => setSeconds(left()), 1000);
    return () => clearInterval(timer);
  }, [until]);
  return seconds;
}

/** Under the header of what is in front. `over`: it lies on what is there, and moves nothing. */
export function ConnectionBar({ over = false, className }: { over?: boolean; className?: string }) {
  const connection = useConnection();
  return connection && hasBar(connection) ? <div className={cn("shrink-0", over && "relative z-10 h-0", className)}><Bar {...connection} /></div> : null;
}

function Bar({ trouble, retryAt = 0, tryNow }: Connection) {
  const box = useRef<HTMLDivElement>(null), seconds = useSeconds(retryAt);
  // It goes by itself, and the focus would go with its button.
  useLayoutEffect(() => {
    const bar = box.current!;
    return () => { if (bar.contains(document.activeElement)) bar.closest<HTMLElement>("main, aside")?.focus(); };
  }, []);
  const action = { label: "Try now", run: tryNow };
  return (
    <div ref={box}>
      {trouble === undefined ? <PageBar action={{ label: "Reload", run: () => location.reload() }}>moot was updated.</PageBar>
        : trouble === "reconnecting" ? <PageBar kind="warn" busy>Reconnecting…</PageBar>
        // The button stays while it tries.
        : seconds === 0 ? <PageBar kind="warn" busy action={action}>Reconnecting…</PageBar>
        : <PageBar kind="warn" quiet action={action}>{`Can’t reach moot. Trying again in ${seconds} s.`}</PageBar>}
    </div>
  );
}
