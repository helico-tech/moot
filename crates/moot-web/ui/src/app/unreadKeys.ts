import { useEffect, useEffectEvent } from "react";
import { useLocation, useMatch, useNavigate } from "react-router";
import type { Boot } from "@/api/events";
import { conversations, nextUnread } from "@/features/conversation/channels";

/** Alt+Shift+Up and Down go to the previous and the next conversation with something new. Not from behind a dialog or a menu: the page is held still there. */
export function useUnreadKeys(boot: Boot | undefined) {
  const navigate = useNavigate(), { pathname } = useLocation(), open = Number(useMatch("/c/:channel/*")?.params.channel);
  const onKey = useEffectEvent((event: KeyboardEvent) => {
    const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : undefined;
    if (!boot || !step || !event.altKey || !event.shiftKey || event.ctrlKey || event.metaKey || document.querySelector("[role=dialog], [role=alertdialog], [role=menu]")) return;
    event.preventDefault(); // it would select text
    const next = nextUnread(conversations(boot), open, step);
    if (next) navigate(`/c/${next.id}`, { state: { from: pathname } });
  });
  useEffect(() => {
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}
