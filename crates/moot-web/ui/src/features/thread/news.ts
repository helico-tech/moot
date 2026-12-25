import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useLayoutEffect, useRef } from "react";
import type { Channel } from "@/features/conversation/channels";

const NONE: number[] = [];

/**
 * The threads of an open channel with replies for you that you have not seen, the oldest first: until you open the thread, or load the
 * page again. The server forgets them as soon as the channel is read (contract.md, section 6). `open`: the thread that is open.
 */
// shortcut: a thread that you open and close while the channel stays unread is not named again for its next reply; keep a mark per thread when somebody misses it
export function useNews({ id, me }: Channel, open: number | undefined): number[] {
  const qc = useQueryClient(), told = me?.unread_thread_ids ?? NONE, before = useRef(NONE);
  const queryKey = ["thread.news", id];
  // Nobody else has them to read. In the cache they stay while one looks at another channel, and go with whoever signs out.
  const { data } = useQuery({ queryKey, enabled: false, initialData: NONE, gcTime: Infinity });
  const set = useCallback((to: (all: number[]) => number[]) => {
    qc.setQueryData<number[]>(["thread.news", id], (all = NONE) => { const now = to(all); return String(now) === String(all) ? all : now; });
  }, [qc, id]);
  useLayoutEffect(() => {
    const more = told.filter((thread) => !before.current.includes(thread));
    before.current = told;
    set((all) => [...new Set([...all, ...more])].filter((thread) => thread !== open).sort((a, b) => a - b));
  }, [told, open, set]);
  return data;
}
