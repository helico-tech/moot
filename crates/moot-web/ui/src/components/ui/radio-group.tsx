import { Radio } from "@base-ui/react/radio";
import { RadioGroup as Base } from "@base-ui/react/radio-group";
import { cn } from "@/lib/utils";
import { Choice, halo } from "./choice";
import type { Option } from "./select";

type Props<T extends string> = Omit<Base.Props<T>, "className" | "children" | "onValueChange"> & {
  options: (Option<T> & { hint?: string })[];
  onValueChange?: (value: T) => void;
  className?: string;
};

/** One of a few, all in sight. Tab goes to the chosen one, the arrows choose. */
export function RadioGroup<T extends string>({ options, onValueChange, className, ...props }: Props<T>) {
  return (
    <Base data-slot="radio-group" onValueChange={(value: T) => onValueChange?.(value)} className={cn("flex flex-col gap-1 max-sm:gap-0", className)} {...props}>
      {options.map(({ value, label, hint, disabled }) => (
        <Choice key={value} label={label} hint={hint} indent="pl-6 max-sm:pl-8">
          {(names) => (
            <Radio.Root
              value={value}
              disabled={disabled}
              className={cn(
                "grid size-4 shrink-0 place-items-center rounded-full border border-control bg-card data-checked:border-brand data-checked:bg-brand data-invalid:border-destructive max-sm:size-5",
                halo,
              )}
              {...names}
            >
              <Radio.Indicator className="size-1.5 rounded-full bg-primary-foreground forced-colors:bg-[CanvasText] max-sm:size-2" />
            </Radio.Root>
          )}
        </Choice>
      ))}
    </Base>
  );
}
