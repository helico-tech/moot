import { useEffect, useRef } from "react";
import { useLocation, useNavigationType } from "react-router";
import { focusPage, inFront } from "@/lib/focus";
import { useNarrow, usePhone } from "@/lib/phone";

/** Whether what had the focus is gone. */
function lost() {
  const { activeElement: on, body } = document;
  return on === body || !on?.checkVisibility({ visibilityProperty: true });
}

/** For the frame around pages: a new page takes the focus with it, or it would be lost with what was pressed. Unless the page has put it somewhere itself. */
export function usePageFocus() {
  const { pathname } = useLocation(), how = useNavigationType(), phone = usePhone(), narrow = useNarrow();
  const at = useRef<string>(undefined), moved = useRef(false);
  useEffect(() => {
    if (at.current === pathname) return;
    const first = at.current === undefined;
    if (first && ["/", "/settings"].includes(pathname) && !phone) return; // it goes on to a conversation, or to the first page of settings, and nobody has pressed anything
    at.current = pathname;
    if (!first && how !== "REPLACE") moved.current = true;
    const page = inFront();
    if (first || !page) return;
    // When an address gives way to another one, as a channel's name does to its id, nobody has gone anywhere.
    const takes = moved.current || lost();
    moved.current = false;
    if (!takes) return;
    // Never behind an open dialog: what one types would go there unseen. One that closes gives the focus to the page itself.
    const give = () => { if (!page.contains(document.activeElement) && !document.querySelector(":is([data-slot=dialog], [data-slot=image-viewer])[data-open]")) focusPage(page); };
    give();
    queueMicrotask(give); // what led here can be in a sheet that closes with it, and until it has the page takes no focus
  }, [pathname, how, phone]);

  // What had the focus can be gone when the window crosses to another layout, such as the way back. The other way back is the first thing in front.
  const layout = `${phone} ${narrow}`, was = useRef(layout);
  useEffect(() => {
    if (was.current === layout) return;
    was.current = layout;
    if (lost()) inFront()?.focus();
  }, [layout]);
}
