import { Field } from "@base-ui/react/field";
import type { ComponentProps } from "react";
import { cn } from "@/lib/utils";

/** The text in the composer. That has the border and the ground, and says by its border that it has the focus. Its lines are as wide as those of a message. Lines that scroll end 4 px before the border; on a phone the 44 px of a press go up to it, and a mask keeps the 4 px free. */
export const BareTextarea = (props: Omit<ComponentProps<"textarea">, "className">) => (
  <textarea
    rows={1}
    className="field-sizing-content block min-h-0 w-full resize-none bg-transparent pr-[max(--spacing(3),calc(100%-(--spacing(173))))] pl-3 text-base wrap-anywhere outline-none placeholder:truncate placeholder:text-faint placeholder-shown:text-ellipsis sm:my-1 sm:py-1 max-sm:max-h-[40dvh] max-sm:py-2.5 max-sm:pr-0 max-sm:pl-4 max-sm:mask-[linear-gradient(transparent_4px,black_4px_calc(100%-4px),transparent_0)]"
    {...props}
  />
);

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
