import { type ComponentProps, use } from "react";
import { Reach } from "@/lib/focus";
import { cn } from "@/lib/utils";
import { Icon } from "./icon";

/**
 * 24 px high, and on a phone 32 px in the 44 that take a press: the rows of a group of them are 12 px apart there. The 44 lie 1 px low:
 * the edge between two rows, at half a pixel, goes to the lower one.
 */
const chip =
  "relative inline-flex h-6 shrink-0 items-center justify-center gap-1 rounded-full border bg-card px-2 text-xs select-none transition-colors hover:border-input hover:bg-accent active:bg-pressed max-sm:h-8 max-sm:min-w-11 max-sm:before:absolute max-sm:before:inset-x-0 max-sm:before:-top-1.5 max-sm:before:-bottom-2";

/** For after the other props: Base UI makes the button that opens something a stop of Tab. */
const useStop = () => (use(Reach) ? undefined : { tabIndex: -1 });

type Props = Omit<ComponentProps<"button">, "children" | "className"> & {
  emoji: string;
  count: number;
  /** You are one of them. */
  mine: boolean;
};

/** An emoji below a message, and how many people reacted with it. */
export const Reaction = ({ emoji, count, mine, ...props }: Props) => (
  <button
    type="button"
    aria-pressed={mine}
    aria-label={`${emoji} ${count}${mine ? ", you reacted" : ""}`}
    className={cn(chip, "max-w-full", mine && "border-brand bg-brand-soft text-link hover:border-brand hover:bg-brand-soft in-data-for-you:bg-background")}
    {...props}
    {...useStop()}
  >
    <span className="truncate text-sm">{emoji}</span>{" "}
    <span className="tabular-nums">{count}</span>
  </button>
);

/** The last one of them: it adds another. */
export const AddReaction = ({ label, ...props }: Omit<ComponentProps<"button">, "children" | "className"> & { label: string }) => (
  <button type="button" aria-label={label} className={cn(chip, "text-muted-foreground aria-expanded:bg-accent")} {...props} {...useStop()}>
    <Icon name="smile" className="max-sm:size-5" />
  </button>
);
