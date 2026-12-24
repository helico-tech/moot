import { shortcut } from "@/lib/keys";
import { cn } from "@/lib/utils";

/** A shortcut, written for this system: `keys="Mod+K"` is ⌘K or Ctrl K. */
export function Kbd({ keys, className }: { keys: string; className?: string }) {
  return <kbd data-slot="kbd" className={cn("font-sans text-tag text-faint", className)}>{shortcut(keys)}</kbd>;
}
