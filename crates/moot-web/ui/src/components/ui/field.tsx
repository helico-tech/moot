import { Field as Base } from "@base-ui/react/field";
import { type MouseEvent, type ReactNode, useEffect, useRef } from "react";
import { cn } from "@/lib/utils";

type Props = {
  label?: string;
  /** Below the control. An error takes its place. */
  hint?: ReactNode;
  error?: string;
  disabled?: boolean;
  className?: string;
  /** One control. It takes its name, its description and its error from here. */
  children: ReactNode;
};

/** What gets the focus in a field, or in a dialog that opens: the first control in it. */
export const firstControl = (of?: Element | null) => of?.querySelector<HTMLElement>("input:not([aria-hidden=true]), textarea, [tabindex='0']");

/**
 * A press on the label gives the control the focus, and no more. The browser would press the control too: that opens the
 * list of a select, and picks the first of a radio group.
 */
function focusControl(event: MouseEvent<HTMLElement>) {
  event.preventDefault();
  firstControl(event.currentTarget.parentElement)?.focus();
}

/** A control with its label, and a hint or an error below it. */
export function Field({ label, hint, error, disabled, className, children }: Props) {
  return (
    <Base.Root data-slot="field" invalid={!!error} disabled={disabled} className={cn("flex min-w-0 flex-col gap-1", className)}>
      {label && <Base.Label onClick={focusControl} className="self-start text-xs font-medium">{label}</Base.Label>}
      {children}
      {error ? <Base.Error match className="text-xs text-destructive">{error}</Base.Error>
        : hint && <Base.Description className="text-xs text-faint">{hint}</Base.Description>}
    </Base.Root>
  );
}

/** Around fields: what Enter and the button of `type="submit"` do. After an error the first wrong field has the focus, also when the answer takes a while. */
export function Form({ onSubmit, className, children }: { onSubmit: () => void; className?: string; children: ReactNode }) {
  const form = useRef<HTMLFormElement>(null), sent = useRef(false);
  const focusWrong = () => {
    const wrong = firstControl(form.current?.querySelector("[data-slot=field][data-invalid]"));
    wrong?.focus();
    return !!wrong;
  };
  useEffect(() => { if (sent.current && focusWrong()) sent.current = false; });
  const goesOn = () => { sent.current = false; }; // who types or presses again is not moved any more
  return (
    <form
      ref={form}
      noValidate
      className={className}
      onKeyDownCapture={goesOn}
      onPointerDownCapture={goesOn}
      onSubmit={(event) => {
        event.preventDefault();
        sent.current = true;
        onSubmit();
        focusWrong(); // the same error again draws nothing new
      }}
    >
      {children}
    </form>
  );
}
