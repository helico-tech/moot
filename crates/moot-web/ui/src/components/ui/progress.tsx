import { Progress as Base } from "@base-ui/react/progress";
import { cn } from "@/lib/utils";

/** How much of a known amount is done: a thin line, 0 to 100. */
export function Progress({ value, label, className }: { value: number; label: string; className?: string }) {
  return (
    <Base.Root data-slot="progress" value={value} aria-label={label} className={cn("w-full", className)}>
      <Base.Track className="h-0.5 overflow-hidden rounded-full bg-border forced-colors:bg-[GrayText]">
        <Base.Indicator className="bg-brand transition-[width] forced-colors:bg-[CanvasText]" />
      </Base.Track>
    </Base.Root>
  );
}
