import { Dialog as Base } from "@base-ui/react/dialog";
import { type ReactElement, type ReactNode, use, useRef } from "react";
import { cn } from "@/lib/utils";
import { alone, Grab, Layer, scrim, Step, useLeaves } from "./layer";

type Props = Omit<Base.Root.Props, "children"> & {
  /** Its name, for screen readers. */
  label: string;
  /** The button that opens it; without one, `open` does. */
  trigger?: ReactElement;
  className?: string;
  children: ReactNode;
};

/** For what only a phone has, such as the sheet of a pressed message. A menu, a dialog and a popover become one by themselves. Going to another page closes it. */
export function Sheet({ label, trigger, className, children, ...props }: Props) {
  const popup = useRef<HTMLDivElement>(null), actions = useRef<Base.Root.Actions>(null), left = useLeaves(popup, () => actions.current?.close());
  return (
    <Base.Root actionsRef={actions} {...props}>
      {trigger && <Base.Trigger render={trigger} />}
      <Base.Portal container={use(Layer)}>
        <Base.Backdrop className={cn(scrim, "z-40")} />
        <Base.Popup ref={popup} finalFocus={() => left(true)} render={props.modal === false ? undefined : alone} data-slot="sheet" aria-label={label} className={cn("fixed inset-x-0 bottom-0 z-40 sheet overflow-y-auto overscroll-contain bg-popover px-4 text-sm outline-none sm:mx-auto sm:max-w-120", className)}>
          <Step />
          <Grab className="mb-3 sm:block" />
          {children}
        </Base.Popup>
      </Base.Portal>
    </Base.Root>
  );
}
