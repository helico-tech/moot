import { Switch as Base } from "@base-ui/react/switch";
import { cn } from "@/lib/utils";
import { Choice, halo } from "./choice";

type Props = Omit<Base.Root.Props, "className" | "children"> & { label: string; hint?: string };

/** On or off, at once: what waits for a "Save" is a check box. */
export function Switch({ label, hint, ...props }: Props) {
  return (
    // On a phone its 44 px reach into the gap above, or it would stand further from a field there than fields do.
    <Choice label={label} hint={hint} indent="pl-10 max-sm:pl-13" className="max-sm:-mt-2.5">
      {(names) => (
        <Base.Root
          data-slot="switch"
          className={cn("flex h-5 w-8 shrink-0 items-center rounded-full border border-transparent bg-control p-px data-checked:bg-brand max-sm:h-6 max-sm:w-10", halo)}
          {...names}
          {...props}
        >
          <Base.Thumb className="size-4 rounded-full bg-primary-foreground transition-transform data-checked:translate-x-3 forced-colors:bg-[CanvasText] max-sm:size-5 max-sm:data-checked:translate-x-4" />
        </Base.Root>
      )}
    </Choice>
  );
}
