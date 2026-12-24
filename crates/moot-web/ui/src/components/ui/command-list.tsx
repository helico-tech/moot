import { Autocomplete as Base } from "@base-ui/react/autocomplete";
import type { ReactNode } from "react";
import { cn } from "@/lib/utils";
import { Avatar, type Face } from "./avatar";
import { Icon, type IconName } from "./icon";
import { Input } from "./input";
import { Kbd } from "./kbd";
import { found, foundNote } from "./layer";

export type Command = {
  id: string;
  label: string;
  icon?: IconName;
  /** A face in place of the icon. */
  user?: Face;
  /** Beside the label: a handle, or "not in this channel". */
  note?: string;
  /** The shortcut that does the same: `Mod+K`. */
  keys?: string;
};
export type CommandGroup = { label?: string; items: Command[] };

type Props = {
  /** Its name, for screen readers: "Channels and people". */
  label: string;
  /** What is found, best match first. The caller searches: the list only shows. */
  groups: CommandGroup[];
  /** The text in the field. */
  value: string;
  onValueChange: (value: string) => void;
  /** What was looked for, when that is only a part of the text. Its letters are bold in the list. */
  match?: string;
  onPick: (command: Command) => void;
  /** The floating list of the composer's completions: a card of up to 8 rows. */
  floating?: boolean;
  /** The field that is typed in, a `CommandInput`. It keeps the focus: arrows move in the list, Enter picks. */
  children: ReactNode;
};

function Matched({ text, match }: { text: string; match: string }) {
  const at = match ? text.toLowerCase().indexOf(match.toLowerCase()) : -1;
  if (at < 0) return text;
  const end = at + match.length;
  return <>{text.slice(0, at)}<b className="font-semibold">{text.slice(at, end)}</b>{text.slice(end)}</>;
}

/** What can be done or opened, below a field. The first row is always ready for Enter. */
export function CommandList({ label, groups, value, onValueChange, match = value, onPick, floating = false, children }: Props) {
  return (
    <Base.Root
      open
      inline
      mode="none"
      items={groups.map(({ label, items }, i) => ({ value: label ?? String(i), items }))}
      itemToStringValue={(command: Command) => command.label}
      value={value}
      onValueChange={(text, { reason }) => { if (reason !== "item-press") onValueChange(text); }} // a press would write the label into the field
      autoHighlight="always"
      keepHighlight
    >
      {children}
      <Base.List
        aria-label={label}
        data-slot="command-list"
        className={cn("overflow-y-auto overscroll-contain text-sm", floating && "max-h-[298px] max-w-100 rounded-lg border bg-popover p-1 shadow-md max-sm:max-w-none")}
      >
        {groups.map(({ label, items }, i) => (
          <Base.Group key={label ?? i} items={items}>
            {label && <Base.GroupLabel className="px-2 pt-3 pb-1 text-xs font-medium text-faint">{label}</Base.GroupLabel>}
            {items.map((command) => (
              <Base.Item
                key={command.id}
                value={command}
                onClick={() => onPick(command)}
                className={found}
              >
                <span className="grid w-5 shrink-0 place-items-center text-muted-foreground">
                  {command.user ? <Avatar user={command.user} size={20} /> : command.icon && <Icon name={command.icon} className="max-sm:size-5" />}
                </span>
                <span title={command.label} className="truncate"><Matched text={command.label} match={match} /></span>
                {command.note && <span title={command.note} className={foundNote}>{command.note}</span>}
                {command.keys && <Kbd keys={command.keys} className="ml-auto text-muted-foreground max-sm:hidden" />}
              </Base.Item>
            ))}
          </Base.Group>
        ))}
      </Base.List>
    </Base.Root>
  );
}

/** The field of the palette. */
export const CommandInput = ({ label, placeholder }: { label: string; placeholder?: string }) => (
  <Base.Input aria-label={label} placeholder={placeholder} render={<Input icon="search" size="lg" enterKeyHint="go" />} />
);
