import { createContext, useEffect } from "react";
import { count } from "@/lib/format";

/** How many messages are for you. The browser's tab says it on every page: "(3) #general · Stroopwafel Software". */
export const ForYou = createContext(0);
export const titled = (title: string, forYou: number) => (forYou > 0 ? `(${count(forYou)}) ${title}` : title);

/** What the workspace is called, on each of its pages. moot's own name until the server has said it. */
export const WorkspaceName = createContext("moot");

/** The mark in the browser's tab has a dot while there are any. */
export function useDot(some: boolean) {
  useEffect(() => {
    const icon = document.querySelector<HTMLLinkElement>("link[rel=icon]");
    if (!icon || !some) return;
    icon.href = "/favicon-dot.svg";
    return () => { icon.href = "/favicon.svg"; };
  }, [some]);
}
