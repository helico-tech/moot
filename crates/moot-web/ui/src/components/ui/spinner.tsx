import { cn } from "@/lib/utils";

/** Something is on its way. Decoration: what it stands in says so with `aria-busy`. With reduced motion it stands still. */
export function Spinner({ size = 14, className }: { size?: 14 | 20; className?: string }) {
  return (
    <svg
      data-slot="spinner"
      className={cn("shrink-0 animate-spin motion-reduce:animate-none", className)}
      width={size}
      height={size}
      viewBox="0 0 14 14"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.5}
      strokeLinecap="round"
      aria-hidden="true"
    >
      <path d="M7 1.25a5.75 5.75 0 1 1-5.75 5.75" />
    </svg>
  );
}
