import { onTouch } from "./phone";

/** Gives the focus to a page: to the text one writes there, or to all of it. On a touch screen the text would open the keyboard. */
export const focusPage = (page: Element | null | undefined) =>
  ((!onTouch() && page?.querySelector<HTMLElement>("[data-slot=composer] textarea")) || page as HTMLElement | null)?.focus();
