import { type ReactNode, useLayoutEffect, useState } from "react";
import { flushSync } from "react-dom";
import { Router as Base, UNSAFE_createBrowserHistory as createBrowserHistory } from "react-router";
import { onPhone } from "@/lib/phone";
import { leave, slideOf } from "@/lib/slide";
import { acceptedPosition } from "./back";

let shown = false; // the browser has shown this Back already, under the finger that swiped
window.addEventListener("popstate", (event) => { shown = event.hasUAVisualTransition; }, { capture: true });

let last: ViewTransition | undefined;

/** Has the browser draw the change from one page to the next. One that cannot shows the next one at once. */
function slide(way: "in" | "out", change: () => void) {
  const { dataset } = document.documentElement;
  dataset.slide = way;
  leave(true);
  const mine = (last = document.startViewTransition(() => { leave(false); change(); }));
  mine.ready.catch(() => {}); // another one has come in its place, or nobody sees the page: the change is made all the same
  void mine.finished.finally(() => { if (last === mine) delete dataset.slide; });
}

/**
 * React Router's `BrowserRouter`, whose pages slide on a phone. It has no word for that: its own way needs the data router.
 * Not in one of React's transitions: until React comes to it the page that somebody has left stays, and what comes in there counts as read.
 */
export function Router({ basename, children }: { basename: string; children: ReactNode }) {
  const [history] = useState(() => createBrowserHistory({ window, v5Compat: true }));
  const [{ action, location }, setPage] = useState({ action: history.action, location: history.location });
  useLayoutEffect(() => {
    let from = history.location.pathname, at = window.history.state?.idx ?? 0, newest = { action: history.action, location: history.location };
    const change = () => setPage(newest); // another one can have come while the browser drew this one
    return history.listen((page) => {
      const { action, location } = page, now = window.history.state?.idx ?? 0, way = slideOf(from, location.pathname, action === "REPLACE" ? 0 : now - at), swiped = action === "POP" && shown;
      from = location.pathname;
      at = now;
      acceptedPosition(now);
      newest = page;
      if (!way || swiped || !onPhone() || !("startViewTransition" in document)) change();
      else slide(way, () => flushSync(change));
    });
  }, [history]);
  return <Base basename={basename} location={location} navigationType={action} navigator={history} useTransitions={false}>{children}</Base>;
}
