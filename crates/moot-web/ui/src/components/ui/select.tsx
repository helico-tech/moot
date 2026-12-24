import { Select as Base } from "@base-ui/react/select";
import { use } from "react";
import { cn } from "@/lib/utils";
import { Icon } from "./icon";
import { card, Grab, item, Layer, scrim } from "./layer";

export type Option<T extends string> = { value: T; label: string; disabled?: boolean };

type Props<T extends string> = Omit<Base.Root.Props<T>, "items" | "value" | "onValueChange" | "children" | "multiple"> & {
  options: Option<T>[];
  value: T | null;
  onValueChange: (value: T) => void;
  placeholder?: string;
  className?: string;
  "aria-label"?: string;
};

/** One of a list. The list is as wide as the control; on a phone it is a sheet. */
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
      <Base.Portal container={use(Layer)}>
        <Base.Backdrop className={cn(scrim, "z-60 sm:hidden")} />
        <Base.Positioner alignItemWithTrigger={false} sideOffset={4} className="z-60 max-sm:sheet-place!">
          <Base.Popup className={cn(card, "w-(--anchor-width) p-1 max-sm:sheet max-sm:pt-0")}>
            <Grab />
            <Base.List>
              {options.map((option) => (
                <Base.Item key={option.value} value={option.value} disabled={option.disabled} className={item}>
                  <Base.ItemText className="flex-1 truncate">{option.label}</Base.ItemText>
                  <Base.ItemIndicator><Icon name="check" className="max-sm:size-5" /></Base.ItemIndicator>
                </Base.Item>
              ))}
            </Base.List>
          </Base.Popup>
        </Base.Positioner>
      </Base.Portal>
    </Base.Root>
  );
}
