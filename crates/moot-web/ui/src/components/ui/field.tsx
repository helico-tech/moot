import { Field as Base } from "@base-ui/react/field";
import { createContext, type MouseEvent, type ReactNode, use, useEffect, useRef, useState } from "react";
import { cn } from "@/lib/utils";

type Props = {
  label?: string;
  /** Below the control. An error takes its place. */
  hint?: ReactNode;
  error?: ReactNode;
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

/** How many times the form around it was sent. */
const Times = createContext(0);

/** For a control that knows by itself what is wrong with it: its field says so. */
export const SayError = createContext<(error: string) => void>(() => {});

/** A control with its label, and a hint or an error below it. The first letter that is typed takes the error away. */
export function Field({ label, hint, error: given, disabled, className, children }: Props) {
  // In the place of the error that was given: none after a letter, or what the control says. Until the form is sent again: an
  // answer that comes after the letter is about what stood there before. Without a form, until another one is given.
  const times = use(Times), [own, setOwn] = useState<{ error?: ReactNode; given?: ReactNode; times: number }>();
  const error = own?.times === times && (times > 0 || own.given === given) ? own.error : given;
  const say = (error?: ReactNode) => setOwn({ error, given, times });
  return (
    <Base.Root
      data-slot="field"
      invalid={!!error}
      disabled={disabled}
      onInput={() => { if (error || own?.times !== times) say(); }}
      className={cn("flex min-w-0 flex-col gap-1", className)}
    >
      {label && <Base.Label onClick={focusControl} className="self-start text-xs font-medium">{label}</Base.Label>}
      <SayError value={say}>{children}</SayError>
      {/* What is said stands in the room that a combobox asks for on a phone, right below the control, and is gone while the list is over it. 222 px of the sheet are the title, the label, the field and the button. */}
      <div className="-mt-1 not-empty:pt-1 peer-data-popup-open:peer-data-[popup-side=bottom]:opacity-0 max-sm:peer-data-room:min-h-[min(216px,var(--screen)*.9-222px)]">
        {error ? <Base.Error match className="text-xs text-destructive">{error}</Base.Error>
          : hint && <Base.Description className="text-xs wrap-anywhere text-faint">{hint}</Base.Description>}
      </div>
    </Base.Root>
  );
}

/** What a form does when it is sent, and whether that was the end of it. After a yes, and until there is an answer, it is not sent again. `by`: the button that sent it. */
export type OnSubmit = (by?: HTMLElement | null) => boolean | Promise<boolean>;

/** Around fields: what Enter and the button of `type="submit"` do. After an error the first wrong field has the focus, also when the answer takes a while. */
export function Form({ onSubmit, className, children }: { onSubmit: OnSubmit; className?: string; children: ReactNode }) {
  const form = useRef<HTMLFormElement>(null), sent = useRef(false), over = useRef(false), [times, setTimes] = useState(0);
  useEffect(() => {
    const wrong = sent.current && firstControl(form.current?.querySelector("[data-slot=field][data-invalid]"));
    if (!wrong) return;
    wrong.focus();
    if (wrong.inputMode === "numeric") (wrong as HTMLInputElement).select(); // it can have the focus already, and then the next digit would stand behind the wrong number
    wrong.closest("[data-slot=field]")?.scrollIntoView({ block: "nearest" }); // on a small phone the error below it can be out of view
    sent.current = false;
  });
  const goesOn = () => { sent.current = false; }; // who types or presses again is not moved any more
  return (
    <form
      ref={form}
      noValidate
      className={className}
      onKeyDownCapture={goesOn}
      onPointerDownCapture={({ target }) => { if (!(target as Element).closest("[aria-busy=true]")) goesOn(); }} // a double click goes nowhere
      onSubmit={async (event) => {
        event.preventDefault();
        if (over.current) return;
        over.current = sent.current = true;
        setTimes(times + 1); // so that the same error again is drawn again, and has the focus
        let done = false;
        try { done = await onSubmit((event.nativeEvent as SubmitEvent).submitter); } finally { over.current = done; }
      }}
    >
      <Times value={times}>{children}</Times>
    </form>
  );
}
