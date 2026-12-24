import { Radio } from "@base-ui/react/radio";
import { RadioGroup } from "@base-ui/react/radio-group";
import { cn } from "@/lib/utils";
import { Icon, type IconName } from "./icon";
import type { Option } from "./select";

type Props<T extends string> = Omit<RadioGroup.Props<T>, "className" | "children" | "onValueChange"> & {
  /** Two or three. */
  options: (Option<T> & { icon?: IconName })[];
  onValueChange?: (value: T) => void;
  className?: string;
};

/** One of two or three short words, side by side: a radio group in the shape of a button. */
export function Segmented<T extends string>({ options, onValueChange, className, ...props }: Props<T>) {
  return (
    <RadioGroup
      data-slot="segmented"
      onValueChange={(value: T) => onValueChange?.(value)}
      className={cn("inline-grid h-8 auto-cols-fr grid-flow-col gap-0.5 self-start max-sm:self-stretch rounded-md border border-input bg-card p-0.5 data-disabled:opacity-50 data-invalid:border-destructive max-sm:h-11", className)}
      {...props}
    >
      {options.map(({ value, label, icon, disabled }) => (
        <Radio.Root
          key={value}
          value={value}
          disabled={disabled}
          aria-label={label} // or it would take the name of the `Field` around them all
          className="relative flex items-center justify-center gap-1 rounded-sm px-3 text-sm font-medium text-muted-foreground focus-visible:outline-offset-0 transition-colors select-none before:absolute before:-inset-y-[3px] before:inset-x-0 hover:bg-accent active:bg-pressed data-checked:bg-selected data-checked:text-foreground data-checked:after:absolute data-checked:after:inset-0 data-checked:after:rounded-sm data-checked:after:border-2 data-checked:after:border-transparent"
        >
          {icon && <Icon name={icon} className="max-sm:size-5" />}
          {label}
        </Radio.Root>
      ))}
    </RadioGroup>
  );
}
