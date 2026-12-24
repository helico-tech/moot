import { Field as Base } from "@base-ui/react/field";
import type { MouseEvent, ReactNode } from "react";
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

/**
 * A press on the label gives the control the focus, and no more. The browser would press the control too: that opens the
 * list of a select, and picks the first of a radio group.
 */
function focusControl(event: MouseEvent<HTMLElement>) {
  event.preventDefault();
  event.currentTarget.parentElement?.querySelector<HTMLElement>("input:not([aria-hidden=true]), textarea, [tabindex='0']")?.focus();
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
