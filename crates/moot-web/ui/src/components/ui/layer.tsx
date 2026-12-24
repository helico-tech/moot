import { createContext } from "react";
import { cn } from "@/lib/utils";

/** Where everything that opens is put: at the end of the page, as nothing says otherwise. The kit gives it a box, to show open things side by side. */
export const Layer = createContext<HTMLElement | null | undefined>(undefined);

/** What menus, lists and popovers look like: a small card beside what opened it. With `max-sm:sheet` it is a sheet on a phone. */
export const card =
  "max-h-(--available-height) overflow-y-auto overscroll-contain rounded-lg border bg-popover text-sm shadow-md outline-none transition-[opacity,translate] duration-(--base) data-ending-style:opacity-0 data-ending-style:duration-(--fast) data-starting-style:-translate-y-1 data-starting-style:opacity-0";

/** A row in one of them. The highlight is the mouse, or the focus of the keyboard, which has the ring as well. */
export const item =
  "flex h-8 items-center gap-2 rounded-md px-2 select-none focus-visible:outline-offset-0 data-disabled:opacity-50 data-highlighted:bg-accent max-sm:h-12 max-sm:gap-3 max-sm:px-3";

/** Behind a dialog or a sheet. */
export const scrim = "fixed inset-0 bg-scrim transition-opacity duration-(--base) data-ending-style:opacity-0 data-ending-style:duration-(--fast) data-starting-style:opacity-0";

/** The bar at the top of a sheet. It shows that this is one; a press beside the sheet closes it. */
export const Grab = ({ className }: { className?: string }) => <span aria-hidden="true" className={cn("mx-auto my-2 block h-1 w-9 shrink-0 rounded-full bg-input sm:hidden", className)} />;

/** A row of a list that is moved through while a field keeps the focus: only its ground shows where one is. */
export const found =
  "flex h-9 items-center gap-2 rounded-md px-2 select-none data-highlighted:bg-selected data-highlighted:-outline-offset-2 data-highlighted:outline-hidden max-sm:h-11";

/** Beside the name in such a row: a handle. Where there is no room for both it is cut first, down to its first letters. */
export const foundNote = "min-w-16 shrink-999 truncate text-xs text-muted-foreground";
