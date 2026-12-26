import { type ComponentProps, createContext, type RefObject, useEffect, useEffectEvent, useLayoutEffect, useRef } from "react";
import { useLocation, useNavigationType } from "react-router";
import { front, giveBack, inFront } from "@/lib/focus";
import { cn } from "@/lib/utils";

/** Where everything that opens is put: at the end of the page, as nothing says otherwise. The kit gives it a box, to show open things side by side. */
export const Layer = createContext<HTMLElement | null | undefined>(undefined);

/** Whether this is in a dialog, which is a sheet on a phone: one that is still coming in, or one that stands where it stays. */
export const InDialog = createContext<false | "coming" | "here">(false);

/** What menus, lists and popovers look like: a small card beside what opened it. With `max-sm:sheet` it is a sheet on a phone. */
export const card =
  "max-h-(--available-height) overflow-y-auto overscroll-contain rounded-lg border bg-popover text-sm shadow-md outline-none transition-[opacity,translate] duration-(--base) data-ending-style:opacity-0 data-ending-style:duration-(--fast) data-starting-style:-translate-y-1 data-starting-style:opacity-0";

/** A row in one of them. The highlight is the mouse, or the focus of the keyboard, which has the ring as well. One that is off fades, its ring does not. */
export const item =
  "flex h-8 items-center gap-2 rounded-md px-2 select-none focus-visible:outline-offset-0 data-disabled:*:opacity-50 data-highlighted:bg-accent max-sm:h-12 max-sm:gap-3 max-sm:px-3";

/** Behind a dialog or a sheet. */
export const scrim = "fixed inset-0 bg-scrim transition-opacity duration-(--base) data-ending-style:opacity-0 data-ending-style:duration-(--fast) data-starting-style:opacity-0";

function Alone({ open, children, ...props }: ComponentProps<"div"> & { open: boolean }) {
  const here = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    if (!open) return; // and not only when it is gone: what closes it may give the focus to the page
    const stay = [here.current!.closest("[data-base-ui-portal]")!, ...document.querySelectorAll("[aria-live]:not([aria-live=off])")];
    const still: Element[] = [];
    const walk = (parent: Element) => {
      for (const el of parent.children) {
        if (stay.includes(el) || el.hasAttribute("inert")) continue;
        if (stay.some((one) => el.contains(one))) walk(el);
        else { el.setAttribute("inert", ""); still.push(el); }
      }
    };
    walk(document.body);
    return () => { for (const el of still) el.removeAttribute("inert"); };
  }, [open]);
  return <div {...props}><span ref={here} hidden />{children}</div>;
}

/**
 * The `render` of a dialog that the page waits for. While it is open the page gets neither the focus nor a press, however one
 * comes to it, also from the address bar. Only what speaks by itself goes on: a toast shows over a dialog, and can be closed.
 */
export const alone = (props: ComponentProps<"div">, { open }: { open: boolean }) => <Alone {...props} open={open} />;

/** In everything that the browser's Back closes (app/back.ts). On the first page of a visit it gives Back a step to take away, or that would leave moot. */
export function Step() {
  useEffect(() => { if (history.state?.idx === 0 && !history.state.step) history.pushState({ ...history.state, step: true }, ""); }, []);
  return null;
}

/**
 * Closes a dialog, a sheet, a menu or a popover when somebody goes to another page, such as with the button of a toast above
 * it: what one types next is for that page. Not when an address gives way to another one: nobody has gone anywhere. What it
 * returns is for its `finalFocus`, and takes what has the focus after any other close: that page has it now. One that closes
 * already, as a menu does by the press on the toast, gives the focus back only when it has faded away, so it counts for as long
 * as it is there.
 */
export function useLeaves(popup: RefObject<HTMLElement | null>, close: () => void) {
  const { pathname } = useLocation(), how = useNavigationType(), at = useRef(pathname), left = useRef(false);
  const moved = useEffectEvent(() => {
    if (at.current === pathname) return;
    at.current = pathname;
    left.current = popup.current !== null && how !== "REPLACE";
    if (left.current && popup.current?.hasAttribute("data-open")) close();
  });
  useEffect(() => moved(), [pathname]);
  return (back: Element | null | boolean) => {
    const page = inFront(), to = !left.current ? back : page?.contains(document.activeElement) ? false : front(page);
    left.current = false;
    return giveBack(to as HTMLElement | null | boolean);
  };
}

/** The bar at the top of a sheet. It shows that this is one; a press beside the sheet closes it. */
export const Grab = ({ className }: { className?: string }) => <span aria-hidden="true" className={cn("mx-auto my-2 block h-1 w-9 shrink-0 rounded-full bg-input sm:hidden", className)} />;

/** A row of a list that is moved through while a field keeps the focus: only its ground shows where one is. */
export const found =
  "flex h-9 items-center gap-2 rounded-md px-2 select-none data-highlighted:bg-selected data-highlighted:-outline-offset-2 data-highlighted:outline-hidden max-sm:h-11";

const place = (text: string, match: string) => (match ? text.toLowerCase().indexOf(match.toLowerCase()) : -1);

/** The letters that were typed, bold. */
function Matched({ text, match }: { text: string; match: string }) {
  const at = place(text, match), end = at + match.length;
  if (at < 0) return text;
  return <>{text.slice(0, at)}<b className="font-semibold">{text.slice(at, end)}</b>{text.slice(end)}</>;
}

/**
 * The words in such a row: a name, and beside it a handle. Where there is no room for both the handle is cut, and with less
 * than 48 px of it, which says nothing, it is gone: it goes to a second line, which nobody sees. Only then the name is cut.
 */
export const Found = ({ name, note, match }: { name: string; note?: string; match: string }) => (
  <span className="flex h-lh min-w-0 flex-1 flex-wrap items-center gap-x-2 overflow-hidden">
    <span title={name} className="max-w-full truncate"><Matched text={name} match={match} /></span>
    {note && <span title={note} className="max-w-max min-w-0 flex-1 basis-12 truncate text-xs text-muted-foreground *:font-medium *:text-foreground"><Matched text={note} match={place(name, match) < 0 ? match : ""} /></span>}
  </span>
);
