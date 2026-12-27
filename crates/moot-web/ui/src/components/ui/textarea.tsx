import { Field } from "@base-ui/react/field";
import { type ComponentProps, useEffect, useRef } from "react";
import { cn } from "@/lib/utils";

type BareProps = Omit<ComponentProps<"textarea">, "className" | "value"> & { value: string };

/** Scrolls a text so far that the line with the caret is in sight. No browser says where the caret is: a copy with the text up to there is as high as that. */
function showCaret(field: HTMLTextAreaElement) {
  const copy = field.cloneNode() as HTMLTextAreaElement, style = getComputedStyle(field), room = parseFloat(style.paddingBottom);
  copy.value = field.value.slice(0, field.selectionEnd);
  copy.style.cssText = "max-height: none; visibility: hidden";
  field.after(copy);
  const end = copy.scrollHeight, start = end - 2 * room - parseFloat(style.lineHeight);
  copy.remove();
  field.scrollTop = Math.min(start, Math.max(field.scrollTop, end - field.clientHeight));
}

/**
 * The text in the composer. That has the border and the ground, and says by its border that it has the focus. Its lines are as
 * wide as those of a message. Up to 40 % of the window, of which it leaves 52 px to what is around it, and in whole lines: the
 * tails of one above the first look like dirt. A mask keeps lines that scroll out of its outer 4 px, which are there for a
 * press; on a phone out of the 10 px above and below, where the 44 px of a press go up to the border. The line that is typed
 * stays out of them too, with the 2 px that a caret is shorter than its line at each end. The placeholder is a text
 * of its own that lies over it: in a box of more than one line no browser ends one in "…".
 */
export function BareTextarea({ placeholder, ...props }: BareProps) {
  const box = useRef<HTMLDivElement>(null);
  // A keyboard that opens makes the box lower, and the browser leaves the text where it was.
  useEffect(() => {
    const field = box.current!.querySelector("textarea")!;
    let height = field.clientHeight;
    const look = new ResizeObserver(() => {
      if (field.clientHeight < height && document.activeElement === field) showCaret(field);
      height = field.clientHeight;
    });
    look.observe(field);
    return () => look.disconnect();
  }, []);
  return (
    <div ref={box} className="grid w-full min-w-0 *:col-start-1 *:row-start-1">
      <textarea
        rows={1}
        className="field-sizing-content block min-h-0 w-full resize-none bg-transparent pr-[max(--spacing(3),calc(100%-(--spacing(173))))] pl-3 text-base wrap-anywhere outline-none mask-[linear-gradient(transparent_4px,black_4px_calc(100%-4px),transparent_0)] sm:my-1 sm:scroll-py-1.5 sm:max-h-[calc(max(1lh,round(down,var(--screen)*.4-52px,1lh))+8px)] sm:py-1 max-sm:max-h-[calc(max(1lh,round(down,var(--screen)*.4-20px,1lh))+20px)] max-sm:mask-[linear-gradient(transparent_10px,black_10px_calc(100%-10px),transparent_0)] max-sm:scroll-py-3 max-sm:py-2.5 max-sm:pr-0 max-sm:pl-4"
        {...props}
      />
      {placeholder && !props.value && <span aria-hidden="true" className="pointer-events-none truncate px-3 text-base text-faint sm:my-2 max-sm:py-2.5 max-sm:pr-0 max-sm:pl-4">{placeholder}</span>}
    </div>
  );
}

/** Text of more than one line. It grows with what is in it. */
export function Textarea({ className, ...props }: ComponentProps<"textarea">) {
  return (
    <Field.Control
      data-slot="textarea"
      className={cn(
        "field-sizing-content block min-h-16 w-full resize-none rounded-md border border-input bg-card px-2 py-1.5 text-sm transition-colors placeholder:text-faint hover:bg-accent disabled:opacity-50 data-invalid:border-destructive max-sm:min-h-20 max-sm:px-3 max-sm:py-2.5",
        className,
      )}
      render={<textarea {...props} />}
    />
  );
}
