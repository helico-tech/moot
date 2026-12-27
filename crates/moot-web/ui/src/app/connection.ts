import { createContext, use, useEffect, useEffectEvent, useRef, useState } from "react";

const SHORT = 3_000, LONG = 30_000; // ms

/** What the bar says of the stream of events: ui.md, 5.14. */
export type Connection = {
  /** It is lost, and for so long that one has to know. */
  trouble: "reconnecting" | "unreachable" | undefined;
  /** When it is tried again. */
  retryAt: number | undefined;
  /** The server has another version than this page. */
  outdated: boolean;
  tryNow: () => void;
};

export const ConnectionContext = createContext<Connection | undefined>(undefined);

/** Whether there is a bar. */
export const hasBar = (connection: Connection | undefined) => !!connection && (connection.trouble !== undefined || connection.outdated);
export const useConnection = () => use(ConnectionContext);

/** Calls this when the connection is back: what did not load then can be asked for once more. */
export function useBack(again: () => void) {
  const trouble = useConnection()?.trouble !== undefined, was = useRef(trouble), run = useEffectEvent(again);
  useEffect(() => {
    if (was.current && !trouble) run();
    was.current = trouble;
  }, [trouble]);
  // A short break makes no trouble.
  useEffect(() => {
    const online = () => run();
    window.addEventListener("online", online);
    return () => window.removeEventListener("online", online);
  }, []);
}

export function useTrouble(lost: boolean) {
  const [trouble, setTrouble] = useState<Connection["trouble"]>();
  useEffect(() => {
    if (!lost) return;
    const timers = [setTimeout(() => setTrouble("reconnecting"), SHORT), setTimeout(() => setTrouble("unreachable"), LONG)];
    return () => {
      timers.forEach(clearTimeout);
      setTrouble(undefined);
    };
  }, [lost]);
  return trouble;
}
