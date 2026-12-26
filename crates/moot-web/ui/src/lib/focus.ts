import { createContext } from "react";
import { onTouch } from "./phone";

/** Whether Tab stops at what stands in here. The list of messages is one stop: the links of a message are none until the focus is in it. */
export const Reach = createContext(true);

/** The page that something is on, or the right pane. */
export const pageOf = (el: Element | null | undefined) => el?.closest<HTMLElement>("main, aside") ?? null;

/** What is in front: a right pane, or the page. */
export const inFront = () => document.querySelector<HTMLElement>("aside") ?? document.querySelector<HTMLElement>("main");

/** What has the focus of a page: the text one writes there, or all of it. On a touch screen the text would open the keyboard. The last box: one in a message that is edited comes before it. */
export const front = (page: Element | null | undefined) =>
  ((!onTouch() && [...page?.querySelectorAll<HTMLElement>("[data-slot=composer] textarea") ?? []].at(-1)) || page || null) as HTMLElement | null;

/** What has the focus again when that closes which it opened. Nothing had it: what is in front. `null`: it is gone, as a row of a menu is. */
export const openedFrom = (opener: Element | null) => (opener === document.body ? front(inFront()) : opener?.isConnected ? opener : null);

/** For the `finalFocus` of a dialog, a menu and the palette. Base UI goes on to the first control inside of what it is given, and a page, a pane or a message takes the focus as a whole. */
export function giveBack<T>(to: T) {
  if (!(to instanceof HTMLElement && to.matches("main, aside, article"))) return to;
  queueMicrotask(() => to.focus({ preventScroll: true })); // until it has closed they take none
  return false;
}

/** Gives the focus to a page. */
export const focusPage = (page: Element | null | undefined) => front(page)?.focus();
