import { Popover as Base } from "@base-ui/react/popover";
import { type ReactElement, type ReactNode, use, useRef } from "react";
import { cn } from "@/lib/utils";
import { card, Grab, Layer, scrim, Step, useLeaves } from "./layer";

type Props = Omit<Base.Root.Props, "children"> & {
  /** The button that opens it. */
  trigger: ReactElement;
  /** Its name, for screen readers. */
  label: string;
  align?: "start" | "center" | "end";
  /** What has the focus when it opens. Without it: its first control. */
  first?: Base.Popup.Props["initialFocus"];
  /** What has the focus when it closes, in place of its button: as for a `Menu`. */
  back?: () => HTMLElement | null | boolean;
  className?: string;
  children: ReactNode;
};

/** Anything small beside the button that opened it. On a phone a sheet. Going to another page closes it. */
export function Popover({ trigger, label, align = "center", first, back, className, children, ...props }: Props) {
  const popup = useRef<HTMLDivElement>(null), actions = useRef<Base.Root.Actions>(null), left = useLeaves(popup, () => actions.current?.close());
  return (
    <Base.Root actionsRef={actions} {...props}>
      <Base.Trigger render={trigger} />
      <Base.Portal container={use(Layer)}>
        <Base.Backdrop className={cn(scrim, "z-60 sm:hidden")} />
        <Base.Positioner align={align} sideOffset={8} className="z-60 max-sm:sheet-place!">
          <Base.Popup ref={popup} initialFocus={first} finalFocus={back && (() => left(back()))} data-slot="popover" aria-label={label} className={cn(card, "p-4 max-sm:sheet max-sm:pt-0 max-sm:pb-[max(16px,env(safe-area-inset-bottom))]", className)}>
            <Step />
            <Grab className="mb-3" />
            {children}
          </Base.Popup>
        </Base.Positioner>
      </Base.Portal>
    </Base.Root>
  );
}
