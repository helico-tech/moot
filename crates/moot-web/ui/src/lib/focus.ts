import { onTouch } from "./phone";

/** What has the focus of a page: the text one writes there, or all of it. On a touch screen the text would open the keyboard. The last box: one in a message that is edited comes before it. */
export const front = (page: Element | null | undefined) =>
  ((!onTouch() && [...page?.querySelectorAll<HTMLElement>("[data-slot=composer] textarea") ?? []].at(-1)) || page || null) as HTMLElement | null;

/** Gives the focus to a page. */
export const focusPage = (page: Element | null | undefined) => front(page)?.focus();
