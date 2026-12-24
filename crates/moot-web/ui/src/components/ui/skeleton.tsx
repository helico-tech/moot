import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

const SHAPE = { line: "h-3 rounded-sm", circle: "rounded-full", block: "rounded-md" };

/** One piece of what is on its way; `className` gives its size. A `Loading` holds the pieces, in the shape of what comes. */
export function Skeleton({ shape = "line", className }: { shape?: keyof typeof SHAPE; className?: string }) {
  return <span data-slot="skeleton" className={cn("block animate-skeleton bg-accent motion-reduce:animate-appear forced-colors:border", SHAPE[shape], className)} />;
}

/** Holds skeletons, and tells a screen reader. What is quick shows none: they come after 150 ms. */
export function Loading({ className, children }: { className?: string; children: ReactNode }) {
  return <div role="status" aria-busy="true" aria-label="Loading" className={className}>{children}</div>;
}
