import { Tooltip as Base } from "@base-ui/react/tooltip";
import type { ReactElement, ReactNode } from "react";
import { onTouch } from "@/lib/phone";
import { Kbd } from "./kbd";

/** Around the app once: a tooltip comes after 400 ms, and at once when the mouse moves on from another one. */
export const TooltipProvider = ({ children }: { children: ReactNode }) => <Base.Provider delay={400}>{children}</Base.Provider>;

/** Whether a text in it ends in "…". */
const isCut = (el: Element | undefined) => [...(el?.querySelectorAll(".truncate") ?? [])].some((text) => text.scrollWidth > text.clientWidth);

type Props = Pick<Base.Root.Props, "open"> & Pick<Base.Positioner.Props, "side"> & {
  text: string;
  /** The shortcut that does the same: `Mod+K`. */
  keys?: string;
  /** For the whole of a name that may end in "…": comes only when it does. */
  whenCut?: boolean;
  /** What it is about: one control. */
  children: ReactElement;
};

/** For the mouse and the keyboard, not for touch and not for screen readers: the control has a name of its own. */
export function Tooltip({ text, keys, open, side, whenCut = false, children }: Props) {
  return (
    <Base.Root
      open={open}
      onOpenChange={(opens, event) => {
        if (opens && ((whenCut && !isCut(event.trigger)) || (event.reason === "trigger-focus" && onTouch()))) event.cancel();
        if (event.reason === "escape-key") event.allowPropagation(); // nobody opened it, so the Esc is for what is below it too
      }}
    >
      <Base.Trigger render={children} />
      <Base.Portal>
        <Base.Positioner side={side} sideOffset={8} className="z-80">
          <Base.Popup
            data-slot="tooltip"
            className="flex max-w-xs items-center gap-2 rounded-md bg-foreground px-2 py-1 text-xs text-background transition-opacity forced-colors:border data-ending-style:opacity-0 data-instant:transition-none data-starting-style:opacity-0"
          >
            {text}
            {keys && <Kbd keys={keys} className="text-background" />}
          </Base.Popup>
        </Base.Positioner>
      </Base.Portal>
    </Base.Root>
  );
}
