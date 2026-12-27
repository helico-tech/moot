import { AlertDialog } from "@base-ui/react/alert-dialog";
import { Dialog as Base } from "@base-ui/react/dialog";
import { type ReactElement, type ReactNode, use, useCallback, useRef, useState } from "react";
import { onTouch } from "@/lib/phone";
import { cn } from "@/lib/utils";
import { Button } from "./button";
import { firstControl, Form, type OnSubmit } from "./field";
import { alone, Grab, InDialog, Layer, scrim, Step, useLeaves } from "./layer";
import { IconButton } from "./icon-button";

type Props = {
  title: string;
  /** `confirm` asks before something that cannot be taken back: a press beside it does not close it. */
  kind?: "form" | "confirm";
  /** Below the title, and read out with it: what will happen. */
  text?: ReactNode;
  /** The button that opens it; without one, `open` does. */
  trigger?: ReactElement;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  /** What it shows now is never shown again: a press beside it does not close it. */
  once?: boolean;
  /** What has the focus when it closes: a control, or a page as a whole. `null`: what had it before, which it also is without this. Safari gives a button that is pressed no focus. `false`: another page has it by then. */
  back?: () => Element | null | false;
  /** Makes it a form: what Enter and the button of `type="submit"` do. */
  onSubmit?: OnSubmit;
  /** The primary one last. To leave without doing it: `DialogClose`. */
  buttons?: ReactNode;
  children?: ReactNode;
};

/** On top of the page, which waits. On a phone a sheet. What is in it scrolls between its title and its buttons, and where there is no room for that, all of it does. A press beside it closes it, unless it asks something, was typed in, or shows what is shown once. Going to another page closes it. */
export function Dialog({ title, kind = "form", text, trigger, open, onOpenChange, once = false, back, onSubmit, buttons, children }: Props) {
  const body = useRef<HTMLDivElement>(null), popup = useRef<HTMLDivElement>(null);
  const left = useLeaves(popup, () => onOpenChange?.(false));
  const Root = kind === "confirm" ? AlertDialog.Root : Base.Root;
  const [here, setHere] = useState(false), [scrolls, setScrolls] = useState(false);
  // Where nothing in it takes the focus, Tab stops at what scrolls as a whole, so that the arrow keys can scroll it.
  const watched = useCallback((el: HTMLDivElement) => {
    body.current = el;
    const look = new ResizeObserver(() => setScrolls(el.scrollHeight > el.clientHeight && !firstControl(el)));
    look.observe(el);
    return () => { look.disconnect(); body.current = null; };
  }, []);
  // A press beside it is easily made on a phone, and must not cost what somebody typed, or has not copied yet.
  const change = (opens: boolean, details: Base.Root.ChangeEventDetails | AlertDialog.Root.ChangeEventDetails) => {
    if (details.reason === "outside-press" && (once || body.current?.dataset.typed)) details.cancel();
    else onOpenChange?.(opens);
  };
  // Whatever `back` says: when what opened it is gone by now, the page has the focus, and not nobody.
  const changed = (opens: boolean) => {
    setHere(opens);
    if (!opens) setTimeout(() => { if (document.activeElement === document.body) document.querySelector("main")?.focus({ preventScroll: true }); }); // the dialog is still there
  };
  const content = (
    <>
      <Grab className="absolute inset-x-0 top-0" />
      <div className="flex items-start justify-between gap-4 px-6">
        <Base.Title className="text-title text-balance wrap-anywhere">{title}</Base.Title>
        {kind === "form" && <Base.Close render={<IconButton icon="close" label="Close" size="sm" className="-my-0.5 -mr-1.5 max-sm:-my-2.5 max-sm:-mr-3" />} />}
      </div>
      {(text || children) && (
        <div ref={watched} tabIndex={scrolls ? 0 : undefined} onInput={(event) => { event.currentTarget.dataset.typed = "yes"; }} className="mt-3 flex min-h-0 flex-col gap-4 overflow-y-auto overscroll-contain px-6 py-1 -outline-offset-2">
          {text && <Base.Description className="text-muted-foreground">{text}</Base.Description>}
          {children}
        </div>
      )}
      {buttons && <div className="mt-5 flex justify-end gap-2 px-6 max-sm:flex-col-reverse">{buttons}</div>}
    </>
  );
  return (
    <Root open={open} onOpenChange={change} onOpenChangeComplete={changed}>
      {trigger && <Base.Trigger render={trigger} />}
      <Base.Portal container={use(Layer)}>
        {/* Where a press does not close it, it does not take the focus either. `forceRender`: it is there over another dialog too. */}
        <Base.Backdrop forceRender onMouseDown={(event) => event.preventDefault()} className={cn(scrim, "z-50")} />
        <Base.Popup
          ref={popup}
          render={alone}
          data-slot="dialog"
          // The first field, and never the ✕, which comes before it: its tooltip would show unasked. Without a field, all of it. What asks something starts at its first button; but a finger has no use for the ring that it may get.
          initialFocus={() => firstControl(body.current) ?? (kind === "form" || onTouch() ? popup.current : true)}
          finalFocus={back && (() => left(back()))}
          className={cn(
            "fixed inset-x-0 top-(--dialog-top) z-50 mx-auto flex max-h-(--dialog-height) flex-col rounded-xl border bg-popover py-6 text-sm shadow-lg outline-none transition-[opacity,translate] duration-(--base) data-ending-style:opacity-0 data-ending-style:duration-(--fast) data-starting-style:-translate-y-1 data-starting-style:opacity-0 max-sm:top-auto max-sm:bottom-(--keyboard) max-sm:sheet max-sm:pb-[max(24px,var(--safe-bottom))] low:block low:scroll-py-2 low:overflow-y-auto",
            kind === "confirm" ? "w-100" : "w-120",
          )}
        >
          <Step />
          <InDialog value={here ? "here" : "coming"}>{onSubmit ? <Form className="contents" onSubmit={onSubmit}>{content}</Form> : content}</InDialog>
        </Base.Popup>
      </Base.Portal>
    </Root>
  );
}

/** A button of a dialog that closes it and does nothing else. */
export const DialogClose = ({ children = "Cancel" }: { children?: string | undefined }) => <Base.Close render={<Button>{children}</Button>} />;
