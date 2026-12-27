import { type KeyboardEvent, type MouseEvent, type ReactNode, type RefObject, useId } from "react";
import type { Boot } from "@/api/events";
import { BareTextarea } from "@/components/ui/textarea";
import { pastesFiles } from "@/lib/drop";
import { pressed } from "@/lib/keys";
import { onTouch } from "@/lib/phone";
import { block, length } from "@/lib/text";
import { cn } from "@/lib/utils";
import type { Completing } from "./useCompletions";

type Limit = Pick<Boot, "max_message">;

const NEAR = 500; // characters before the limit
const MARKS = [["Mod+B", "**"], ["Mod+I", "_"]] as const;

/** What the server will make of a text: how it shows, and how many characters are left. */
export function measure(text: string, boot: Limit) {
  const shown = block(text), left = boot.max_message - length(shown);
  return { shown, left, near: left <= NEAR };
}

type Props = {
  /** Its name, for screen readers. */
  label: string;
  placeholder?: string;
  text: string;
  onText: (text: string) => void;
  onSubmit: () => void;
  /** Files, when that is what somebody pastes. */
  onFiles?: (data: DataTransfer) => void;
  /** Before the box does anything with a key. */
  onKey?: (event: KeyboardEvent<HTMLTextAreaElement>) => void;
  /** What is offered while one writes a name. */
  completing?: Completing;
  /** Nobody types while it is on its way. */
  busy?: boolean;
  boot: Limit;
  box: RefObject<HTMLTextAreaElement | null>;
  className?: string;
  /** In the box, over the text. */
  above?: ReactNode;
  /** Its buttons. */
  children: ReactNode;
  /** On the line below it, on the left. */
  start?: ReactNode;
  /** What stands on that line. The counter takes its place when there are few characters left. */
  below?: ReactNode;
  /** Of that line. */
  lineClass?: string;
};

/** The box that one writes Markdown in: a new message, or one that is changed. */
export function WriteBox({ label, placeholder, text, onText, onSubmit, onFiles, onKey, completing, busy = false, boot, box, className, above, children, start, below, lineClass }: Props) {
  const told = useId(), { left, near } = measure(text, boot), over = -left;

  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    // While an input method is composing, the keys are its own. Safari ends that just before it tells of the Enter.
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    completing?.onKey(event);
    if (event.defaultPrevented) return;
    onKey?.(event);
    if (event.defaultPrevented) return;
    if (event.key === "Enter" && !event.shiftKey && !onTouch()) {
      event.preventDefault();
      return onSubmit();
    }
    const mark = MARKS.find(([keys]) => pressed(event, keys))?.[1];
    if (!mark) return;
    event.preventDefault();
    const { selectionStart: from, selectionEnd: to, value } = event.currentTarget;
    // As if it was typed: the browser's own undo takes it back.
    document.execCommand("insertText", false, mark + value.slice(from, to) + mark);
    box.current?.setSelectionRange(from + mark.length, to + mark.length);
  };

  // A press beside the text is one on the text, and one on a button leaves the focus where it is: on a phone the keyboard stays open.
  const onMouseDown = (event: MouseEvent) => {
    if (event.target === box.current || !event.currentTarget.contains(event.target as Element)) return; // what a button has opened lies elsewhere
    event.preventDefault();
    if (!(event.target as Element).closest("button")) box.current?.focus();
  };

  return (
    <>
      <div
        data-slot="composer"
        role="group"
        aria-label={label}
        onMouseDown={onMouseDown}
        className={cn("relative flex cursor-text flex-col rounded-lg border border-input bg-card transition-colors has-[textarea:focus]:border-control", className)}
      >
        {above}
        <BareTextarea
          ref={box}
          dir="auto"
          value={text}
          readOnly={busy}
          aria-label={label}
          aria-describedby={near ? told : undefined}
          placeholder={placeholder}
          onChange={(event) => { onText(event.target.value); completing?.look(true, (event.nativeEvent as InputEvent).data); }}
          onPaste={(event) => {
            if (busy || !onFiles || !pastesFiles(event.clipboardData)) return;
            event.preventDefault();
            onFiles(event.clipboardData);
          }}
          onSelect={() => completing?.look(false)}
          onBlur={completing?.close}
          {...completing?.aria}
          onKeyDown={onKeyDown}
        />
        {children}
      </div>
      {completing?.list}
      {(near || below !== undefined) && (
        <div className={cn("flex h-6 items-center justify-end gap-4 text-xs text-faint", !near && lineClass)}>
          {start}
          {near ? <p id={told} className={cn("shrink-0 tabular-nums", over > 0 && "text-destructive")}>{over > 0 ? `${over} ${over === 1 ? "character" : "characters"} too long` : `${left} ${left === 1 ? "character" : "characters"} left`}</p> : below}
        </div>
      )}
    </>
  );
}
