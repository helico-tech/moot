import { Toast as Base } from "@base-ui/react/toast";
import { type FocusEvent, type ReactNode, useState } from "react";
import { cn } from "@/lib/utils";
import { Button } from "./button";
import { Icon } from "./icon";
import { IconButton } from "./icon-button";

type Data = { action?: { label: string; run: () => void } };
type Manager = ReturnType<typeof Base.createToastManager<Data>>;

type Options = Data & { kind?: "info" | "error" };

export const newToaster = () => Base.createToastManager<Data>();
const app = newToaster();

/** Says that something is done, or went wrong, from anywhere in the app: `toast("Saved.")`. 5 seconds; an error 10, and it can be closed. */
export function toast(text: string, { kind = "info", action }: Options = {}) {
  app.add({ title: text, type: kind, timeout: kind === "error" ? 10_000 : 5_000, data: { action } });
}

/** Around the app once. The shell puts `Toasts` in it. */
export const ToastProvider = ({ toaster = app, children }: { toaster?: Manager; children: ReactNode }) => (
  <Base.Provider toastManager={toaster} limit={3}>{children}</Base.Provider>
);

/** F6 gives the focus to the area. What one can see and use is in it: the button of the newest toast, or that toast when it has none. */
function enter({ target, currentTarget: area, relatedTarget }: FocusEvent<HTMLElement>) {
  if (target !== area) return;
  const newest = area.querySelector<HTMLElement>("[data-slot=toast]:not([data-limited], [data-ending-style])");
  const to = newest?.querySelector<HTMLElement>("button") ?? newest ?? (relatedTarget as HTMLElement | null);
  to?.focus({ preventScroll: true });
}

/** Where they show: the newest on top, three at most. `className` gives the place, 8 px under the header, in the middle of the main area. */
export function Toasts({ className }: { className?: string }) {
  const { toasts, close } = Base.useToastManager<Data>();
  // Tab comes past the buttons only for who is there already.
  const [inside, setInside] = useState(false), tabIndex = inside ? 0 : -1;
  return (
    <Base.Viewport
      onFocus={(event) => { setInside(true); enter(event); }}
      onBlur={({ currentTarget, relatedTarget }) => { if (!currentTarget.contains(relatedTarget)) setInside(false); }}
      className={cn("pointer-events-none z-70 flex flex-col items-center gap-2 px-(--gutter) outline-none", className)}
    >
      {toasts.map((toast) => {
        const error = toast.type === "error", action = toast.data?.action;
        return (
          <Base.Root
            key={toast.id}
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
            <Base.Title render={<p />} className="min-w-0 flex-1 text-pretty wrap-anywhere">{toast.title}</Base.Title>
            {action && <Button tabIndex={tabIndex} variant="ghost" size="sm" className="-my-1 -mr-2 text-link max-sm:-my-3 max-sm:-mr-4" onClick={() => { close(toast.id); action.run(); }}>{action.label}</Button>}
            {error && <IconButton tabIndex={tabIndex} icon="close" label="Close" size="sm" className="-my-1 -mr-2 max-sm:-my-3 max-sm:-mr-3.5" onClick={() => close(toast.id)} />}
          </Base.Root>
        );
      })}
    </Base.Viewport>
  );
}
