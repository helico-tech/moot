import { Toast as Base } from "@base-ui/react/toast";
import { type FocusEvent, type ReactNode, useLayoutEffect, useRef, useState } from "react";
import { cn } from "@/lib/utils";
import { Button } from "./button";
import { Icon } from "./icon";
import { IconButton } from "./icon-button";
import { RequestNumber } from "./request-number";

type Data = { action?: { label: string; run: () => void }; number?: string; nth?: number };
type Manager = ReturnType<typeof Base.createToastManager<Data>>;

type Options = Pick<Data, "action"> & {
  /** Of the request that went wrong. It shows below the words, and there is more time to take it along. */
  number?: string;
  kind?: "info" | "error";
  /** What an error is about, when the same words can be about something else: where its action leads. */
  about?: string;
};

export const newToaster = () => Base.createToastManager<Data>();
const app = newToaster();
let nth = 0;

/** Says that something is done, or went wrong, from anywhere in the app: `toast("Saved.")`. 5 seconds; an error 10, or 20 with a number, and it can be closed. The same error again takes the place of the first one. */
export function toast(text: string, { kind = "info", action, about = "", number }: Options = {}) {
  const id = kind === "error" ? `${text} ${about}` : undefined;
  if (id) app.close(id); // and not only changed: it comes in on top, and is said again
  app.add({ id, title: text, type: kind, timeout: number ? 20_000 : kind === "error" ? 10_000 : 5_000, data: { action, number, nth: ++nth } });
}

/** Around the app once. The shell puts `Toasts` in it. */
export const ToastProvider = ({ toaster = app, children }: { toaster?: Manager; children: ReactNode }) => (
  <Base.Provider toastManager={toaster} limit={3}>{children}</Base.Provider>
);

/** F6 gives the focus to the area. What one can see and use is in it: the button of the newest toast, first that of its action, or that toast when it has none. */
function enter({ target, currentTarget: area, relatedTarget }: FocusEvent<HTMLElement>) {
  if (target !== area) return;
  const newest = area.querySelector<HTMLElement>("[data-slot=toast]:not([data-limited], [data-ending-style])");
  const to = newest?.querySelector<HTMLElement>("[data-action]") ?? newest?.querySelector<HTMLElement>("button") ?? newest ?? (relatedTarget as HTMLElement | null);
  to?.focus({ preventScroll: true });
}

/** What is open leaves them free. */
function makeRoom({ offsetHeight }: HTMLElement) {
  const { style } = document.documentElement;
  if (offsetHeight) style.setProperty("--toasts", `calc(${offsetHeight + 16}px + env(safe-area-inset-top))`);
  else style.removeProperty("--toasts");
}

/**
 * Where they show: the newest on top, three at most. `className` gives the place, 8 px under the header, in the middle of the
 * main area. While a dialog is open they are at the top of the window, and what is open makes room for them (`--toasts` in index.css).
 */
export function Toasts({ className }: { className?: string }) {
  const { toasts, close } = Base.useToastManager<Data>();
  // Tab comes past the buttons only for who is there already.
  const [inside, setInside] = useState(false), tabIndex = inside ? 0 : -1;
  const area = useRef<HTMLDivElement>(null);
  // Before the browser draws them: a dialog that only gets lower once the observer tells it does that while sizes are told, and the browser calls that a loop.
  useLayoutEffect(() => makeRoom(area.current!), [toasts]);
  useLayoutEffect(() => {
    const el = area.current!, look = new ResizeObserver(() => makeRoom(el)); // the window gets narrower, and the words go on in a second line
    look.observe(el);
    return () => { look.disconnect(); document.documentElement.style.removeProperty("--toasts"); };
  }, []);
  return (
    <Base.Viewport
      ref={area}
      data-slot="toasts"
      onFocus={(event) => { setInside(true); enter(event); }}
      onBlur={({ currentTarget, relatedTarget }) => { if (!currentTarget.contains(relatedTarget)) setInside(false); }}
      className={cn("pointer-events-none z-70 flex flex-col items-center gap-2 px-(--gutter) outline-none with-dialog:fixed with-dialog:inset-x-0 with-dialog:top-[calc(8px+env(safe-area-inset-top))]", className)}
    >
      {toasts.map((toast) => {
        const error = toast.type === "error", { action, number } = toast.data ?? {};
        return (
          <Base.Root
            key={toast.data?.nth ?? toast.id}
            toast={toast}
            swipeDirection={[]}
            // Not the dialog that Base UI makes of it: it is something said. An error is said at once.
            role={error ? "alert" : "status"}
            aria-modal={undefined}
            tabIndex={-1}
            data-slot="toast"
            // Before the tooltip of its button and the dialog behind it can take this Esc for theirs.
            onKeyDownCapture={(event) => {
              if (event.key !== "Escape") return;
              event.stopPropagation();
              close(toast.id);
            }}
            className={cn(
              "pointer-events-auto flex max-w-120 min-w-60 items-center gap-2 rounded-lg border bg-popover px-4 py-3 text-sm shadow-md transition-[opacity,translate] duration-(--base) data-ending-style:opacity-0 data-ending-style:duration-(--fast) data-limited:hidden data-starting-style:-translate-y-1 data-starting-style:opacity-0 max-sm:max-w-full",
            )}
          >
            {error && <Icon name="warning" className="mt-0.5 self-start text-destructive max-sm:mt-[3px]" />}
            {/* Not the heading that Base UI makes of it: it is no part of the page. */}
            <div className="min-w-0 flex-1">
              <Base.Title render={<p />} className="text-pretty wrap-anywhere">{toast.title}</Base.Title>
              {number && <RequestNumber number={number} tabIndex={tabIndex} />}
            </div>
            {action && <Button data-action tabIndex={tabIndex} variant="ghost" size="sm" className={cn("-my-1 -mr-2 text-link max-sm:-my-3", !error && "max-sm:-mr-4")} onClick={() => { close(toast.id); action.run(); }}>{action.label}</Button>}
            {error && <IconButton tabIndex={tabIndex} icon="close" label="Close notice" size="sm" className="-my-1 -mr-2 max-sm:-my-3 max-sm:-mr-3.5" onClick={() => close(toast.id)} />}
          </Base.Root>
        );
      })}
    </Base.Viewport>
  );
}
