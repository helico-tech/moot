import { type ComponentProps, useState } from "react";
import { useFinder } from "@/lib/find";
import { cn } from "@/lib/utils";
import { Button, type ButtonProps } from "./button";
import { type Command, CommandInput, CommandList } from "./command-list";
import { Icon } from "./icon";
import { Popover } from "./popover";

type Props = Omit<ButtonProps, "variant" | "size" | "icon" | "loading" | "children"> & {
  /** What it is about: "In". */
  label: string;
  /** What holds: "any channel", or "#website". */
  value: string;
  /** It leaves something out. */
  on: boolean;
};

/** One of the filters of a list: a button that says what holds. It opens a `Menu` with the choices, or is that of a `FilterList`. */
export const FilterButton = ({ label, value, on, className, ...props }: Props) => (
  <Button aria-label={`${label}: ${value}`} className={cn("max-w-full min-w-0 shrink font-normal data-popup-open:bg-accent max-sm:px-3", on && "bg-accent", className)} {...props}>
    <span className="text-muted-foreground">{label}:</span>
    <span title={value} className={cn("truncate", on && "font-medium")}>{value}</span>
    <Icon name="chevron-down" className="text-muted-foreground" />
  </Button>
);

type ListProps = Omit<Props, "onClick"> & {
  /** The choices. The first one leaves nothing out, and stands there while nothing is typed. */
  choices: Command[];
  /** The one that holds has a tick. */
  chosen: string;
  onPick: (id: string) => void;
  /** What the field looks for: "Find a channel". */
  find: string;
  /** What it says when nothing has what was typed. */
  none: ComponentProps<typeof CommandList>["none"];
};

/** A filter with many choices: one finds them by typing. */
export function FilterList({ choices, chosen, onPick, find, none, ...props }: ListProps) {
  const [open, setOpen] = useState(false);
  const pick = (id: string) => { setOpen(false); onPick(id); };
  return (
    <Popover open={open} onOpenChange={setOpen} align="start" label={props.label} trigger={<FilterButton {...props} />} className="w-80 p-2 max-sm:w-auto">
      <Choices choices={choices} chosen={chosen} onPick={pick} find={find} none={none} />
    </Popover>
  );
}

/** Its own part, so that each opening starts with an empty field. */
function Choices({ choices, chosen, onPick, find, none }: Pick<ListProps, "choices" | "chosen" | "onPick" | "find" | "none">) {
  const [typed, setTyped] = useState(""), { contains, startsWith } = useFinder(), text = typed.trim();
  const names = ({ label, note = "" }: Command) => [label, note], first = (one: Command) => (names(one).some((name) => startsWith(name, text)) ? 0 : 1);
  const found = text ? choices.slice(1).filter((one) => names(one).some((name) => contains(name, text))).sort((a, b) => first(a) - first(b)) : choices;
  return (
    <CommandList label={find} groups={found.length > 0 ? [{ items: found.map((one) => ({ ...one, chosen: one.id === chosen })) }] : []} value={typed} match={text} onValueChange={setTyped} onPick={({ id }) => onPick(id)} none={none} className="mt-2 max-h-72 max-sm:max-h-[calc(var(--screen)*.5)]">
      <CommandInput label={find} placeholder={find} />
    </CommandList>
  );
}
