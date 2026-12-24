import { Select as Base } from "@base-ui/react/select";
import { cn } from "@/lib/utils";
import { Icon } from "./icon";

export type Option<T extends string> = { value: T; label: string; disabled?: boolean };

type Props<T extends string> = Omit<Base.Root.Props<T>, "items" | "value" | "onValueChange" | "children" | "multiple"> & {
  options: Option<T>[];
  value: T | null;
  onValueChange: (value: T) => void;
  placeholder?: string;
  className?: string;
  "aria-label"?: string;
};

/** One of a list. The list is as wide as the control. */
export function Select<T extends string>({ options, value, onValueChange, placeholder, className, "aria-label": name, ...props }: Props<T>) {
  return (
    <Base.Root items={options} value={value} onValueChange={(next) => { if (next !== null) onValueChange(next); }} {...props}>
      <Base.Trigger
        data-slot="select"
        aria-label={name}
        className={cn(
          "flex h-8 w-full items-center justify-between gap-2 rounded-md border border-input bg-card px-2 text-left text-sm transition-colors select-none hover:bg-accent active:bg-pressed data-placeholder:text-faint data-placeholder:active:text-muted-foreground data-disabled:opacity-50 data-invalid:border-destructive max-sm:h-11 max-sm:px-3",
          className,
        )}
      >
        <Base.Value placeholder={placeholder} className="truncate" />
        <Icon name="chevron-down" className="text-muted-foreground max-sm:size-5" />
      </Base.Trigger>
      <Base.Portal>
        <Base.Positioner alignItemWithTrigger={false} sideOffset={4} className="z-60">
          <Base.Popup className="max-h-(--available-height) w-(--anchor-width) overflow-y-auto rounded-lg border bg-popover p-1 text-sm shadow-md transition-[opacity,translate] duration-(--base) data-ending-style:opacity-0 data-ending-style:duration-(--fast) data-starting-style:-translate-y-1 data-starting-style:opacity-0">
            <Base.List>
              {options.map((option) => (
                <Base.Item
                  key={option.value}
                  value={option.value}
                  disabled={option.disabled}
                  className="flex h-8 items-center gap-2 rounded-md px-2 select-none focus-visible:outline-offset-0 data-disabled:opacity-50 data-highlighted:bg-accent max-sm:h-11"
                >
                  <Base.ItemText className="flex-1 truncate">{option.label}</Base.ItemText>
                  <Base.ItemIndicator><Icon name="check" /></Base.ItemIndicator>
                </Base.Item>
              ))}
            </Base.List>
          </Base.Popup>
        </Base.Positioner>
      </Base.Portal>
    </Base.Root>
  );
}
