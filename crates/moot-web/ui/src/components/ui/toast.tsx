import { Toast as Base } from "@base-ui/react/toast";
import type { ReactNode } from "react";
import { cn } from "@/lib/utils";
import { Button } from "./button";
import { Icon } from "./icon";
import { IconButton } from "./icon-button";

type Data = { action?: { label: string; run: () => void } };
type Manager = ReturnType<typeof Base.createToastManager<Data>>;

type Options = Data & {
  kind?: "info" | "error";
  /** Never goes by itself. Only for the kit. */
  stays?: boolean;
};

export const newToaster = () => Base.createToastManager<Data>();
const app = newToaster();

/** Says that something is done, or went wrong, from anywhere in the app: `toast("Saved.")`. 5 seconds; an error 10, and it can be closed. */
export function toast(text: string, { kind = "info", stays = false, action }: Options = {}, toaster: Manager = app) {
  toaster.add({ id: stays ? text : undefined, title: text, type: kind, timeout: stays ? 0 : kind === "error" ? 10_000 : 5_000, data: { action } });
}

/** Around the app once. The shell puts `Toasts` in it. */
export const ToastProvider = ({ toaster = app, children }: { toaster?: Manager; children: ReactNode }) => (
  <Base.Provider toastManager={toaster} limit={3}>{children}</Base.Provider>
);

/** Where they show: the newest on top, three at most. `className` gives the place, 8 px under the header, in the middle of the main area. */
export function Toasts({ className }: { className?: string }) {
  const { toasts, close } = Base.useToastManager<Data>();
  return (
    <Base.Viewport className={cn("pointer-events-none z-80 flex flex-col items-center gap-2 px-(--gutter)", className)}>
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
            className={cn(
              "pointer-events-auto flex max-w-120 min-w-60 items-center gap-2 rounded-lg border bg-popover px-4 py-3 text-sm shadow-md transition-[opacity,translate] duration-(--base) data-ending-style:opacity-0 data-ending-style:duration-(--fast) data-limited:hidden data-starting-style:-translate-y-1 data-starting-style:opacity-0 max-sm:max-w-full",
            )}
          >
            {error && <Icon name="warning" className="text-destructive max-sm:size-5" />}
            <Base.Title className="min-w-0 flex-1 wrap-anywhere">{toast.title}</Base.Title>
            {action && <Button variant="ghost" size="sm" className="-my-1 -mr-2 text-link max-sm:-my-3" onClick={() => { close(toast.id); action.run(); }}>{action.label}</Button>}
            {error && <IconButton icon="close" label="Close" size="sm" className="-my-1 -mr-2 max-sm:-my-3" onClick={() => close(toast.id)} />}
          </Base.Root>
        );
      })}
    </Base.Viewport>
  );
}
