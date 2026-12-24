import { Checkbox as Base } from "@base-ui/react/checkbox";
import { cn } from "@/lib/utils";
import { Choice, halo } from "./choice";
import { Icon } from "./icon";

type Props = Omit<Base.Root.Props, "className" | "children"> & { label: string; hint?: string };

export function Checkbox({ label, hint, ...props }: Props) {
  return (
    <Choice label={label} hint={hint} indent="pl-6 max-sm:pl-8">
      {(names) => (
        <Base.Root
          data-slot="checkbox"
          className={cn(
            "grid size-4 shrink-0 place-items-center rounded-sm border border-control bg-card text-primary-foreground data-checked:border-brand data-checked:bg-brand data-invalid:border-destructive max-sm:size-5",
            halo,
          )}
          {...names}
          {...props}
        >
          <Base.Indicator><Icon name="check" className="size-3.5 max-sm:size-4" /></Base.Indicator>
        </Base.Root>
      )}
    </Choice>
  );
}
