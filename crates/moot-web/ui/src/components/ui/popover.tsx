import { Popover as Base } from "@base-ui/react/popover";
import { type ReactElement, type ReactNode, use } from "react";
import { cn } from "@/lib/utils";
import { card, Grab, Layer, scrim } from "./layer";

type Props = Omit<Base.Root.Props, "children"> & {
  /** The button that opens it. */
  trigger: ReactElement;
  /** Its name, for screen readers. */
  label: string;
  align?: "start" | "center" | "end";
  className?: string;
  children: ReactNode;
};

/** Anything small beside the button that opened it. On a phone a sheet. */
export function Popover({ trigger, label, align = "center", className, children, ...props }: Props) {
  return (
    <Base.Root {...props}>
      <Base.Trigger render={trigger} />
      <Base.Portal container={use(Layer)}>
        <Base.Backdrop className={cn(scrim, "z-60 sm:hidden")} />
        <Base.Positioner align={align} sideOffset={8} className="z-60 max-sm:sheet-place!">
          <Base.Popup data-slot="popover" aria-label={label} className={cn(card, "p-4 max-sm:sheet max-sm:pt-0 max-sm:pb-[max(16px,env(safe-area-inset-bottom))]", className)}>
            <Grab className="mb-3" />
            {children}
          </Base.Popup>
        </Base.Positioner>
      </Base.Portal>
    </Base.Root>
  );
}
