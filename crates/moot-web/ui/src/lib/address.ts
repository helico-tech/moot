import { letGo } from "./unsaved";

/* Where a page is: ui.md, section 3, "Routes". A page belongs to one workspace, or to the server, from its load to its end. */

/** The first part of the server's own pages. What else stands there is the address of a workspace. */
const PAGES = ["", "setup", "login", "link", "account", "server", "kit"];

/** The workspace that a path is in: `/harbour-bikes`, or nothing on a page of the server. */
export function baseOf(path: string) {
  const first = path.split("/")[1]!.toLowerCase();
  return PAGES.includes(first) ? "" : `/${first}`;
}

let loaded: string | undefined;
/** The workspace of this page. Not of the address: that can be another one already while this page still runs, and then nothing of it may go there. */
export const base = () => (loaded ??= baseOf(location.pathname));

/** The part of a path behind the workspace of this page: `/c/7` of `/harbour-bikes/c/7`. Nothing when it is not in there. */
export function within(path: string) {
  const here = base();
  return here && `${path}/`.toLowerCase().startsWith(`${here}/`) ? path.slice(here.length) || "/" : undefined;
}

/** Whether only this computer can open it. */
export const isLocal = (url: string) => ["localhost", "127.0.0.1", "[::1]"].includes(new URL(url).hostname);

/** Where somebody was going, as the server takes it for the way to the login provider and back. One that it would refuse stops nobody: then it is `/`. */
export function pathFor(from = "") {
  const path = from.split("#")[0]!;
  return path.length <= 1000 && /^\/(?!\/)[!-[\]-~]*$/.test(path) ? path : "/";
}

/**
 * To a page of the server from one of a workspace, or the other way: the browser loads it, so nothing of the one stays for the
 * other. It takes the place of this page, or comes `after` it for the browser's Back. It finds `state` in its `useLocation()`: the
 * router keeps it under `usr`, and in `idx` the place in the history.
 */
export function goTo(path: string, state: unknown = null, after = false) {
  const idx = history.state?.idx;
  if (after) history.pushState({ usr: state, idx: idx + 1 }, "", path);
  else history.replaceState({ usr: state, idx }, "", path);
  letGo(); // the address is the other one already
  location.reload();
}

/**
 * The same for the browser's Back and Forward. To the browser the pages on both sides of `goTo` are one, so by itself it only changes the address.
 * And a page that one has left it can keep, and show again as it was: what was on its way there would never end. Before the router hears of it.
 */
export function loadOnBack() {
  const here = base(); // before anything can change the address
  window.addEventListener("popstate", (event) => {
    if (baseOf(location.pathname) === here) return;
    event.stopImmediatePropagation();
    location.reload();
  }, { capture: true });
  window.addEventListener("pageshow", ({ persisted }) => {
    if (!persisted) return;
    document.body.style.visibility = "hidden"; // what it shows is over, and the new page can take a while to come. The background stays
    location.reload();
  });
}
