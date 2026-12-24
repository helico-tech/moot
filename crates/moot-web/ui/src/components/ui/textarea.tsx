import { Field } from "@base-ui/react/field";
import type { ComponentProps } from "react";
import { cn } from "@/lib/utils";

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
