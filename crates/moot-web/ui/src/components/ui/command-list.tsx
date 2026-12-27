import { Autocomplete as Base } from "@base-ui/react/autocomplete";
import type { ReactElement, ReactNode } from "react";
import { cn } from "@/lib/utils";
import { Avatar, type Face } from "./avatar";
import { EmptyState } from "./empty-state";
import { Icon, type IconName } from "./icon";
import { IconButton } from "./icon-button";
import { Input } from "./input";
import { Kbd } from "./kbd";
import { Found, found } from "./layer";
import { Spinner } from "./spinner";
import { Tag } from "./tag";

export type Command = {
  id: string;
  label: string;
  icon?: IconName;
  /** A face in place of the icon. */
  user?: Face;
  /** An emoji in place of the icon. */
  emoji?: string;
  /** Beside the label: a handle, or "not in this channel". */
  note?: string;
  /** The shortcut that does the same: `Mod+K`. */
  keys?: string;
  /** The one that holds, of a choice: it has a tick. */
  chosen?: boolean;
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
  /** The one that was picked and takes a while. Until it is done the text stays, and nothing can be picked. */
  busy?: string;
  /** What it says when there is nothing, above a hint to try something else. */
  none?: string;
  /** Of the list. */
  className?: string;
  /** The field that is typed in, a `CommandInput`. It keeps the focus: arrows move in the list, Enter picks. */
  children: ReactNode;
};

/** What stands in a row. */
export const CommandLook = ({ command: { label, icon, user, emoji, note, keys, chosen = false }, match, busy = false }: { command: Command; match: string; busy?: boolean }) => (
  <>
    <span className="grid w-5 shrink-0 place-items-center text-muted-foreground">
      {busy ? <Spinner /> : user ? <Avatar user={user} size={20} /> : emoji ? <span className="text-base">{emoji}</span> : icon && <Icon name={icon} className="max-sm:size-5" />}
    </span>
    <Found name={label} note={note} match={match} />
    {user?.kind === "bot" && <Tag>Bot</Tag>}
    {keys && <Kbd keys={keys} className="ml-auto text-muted-foreground max-sm:hidden" />}
    {chosen && <Icon name="check" className="ml-auto max-sm:size-5" />}
  </>
);

/** What can be done or opened, below a field. The first row is always ready for Enter. */
export function CommandList({ label, groups, value, onValueChange, match = value, onPick, busy, none, className, children }: Props) {
  return (
    <Base.Root
      open
      inline
      readOnly={busy !== undefined}
      mode="none"
      items={groups.map(({ label, items }, i) => ({ value: label ?? String(i), items }))}
      itemToStringValue={(command: Command) => command.label}
      value={value}
      onValueChange={(text, { reason }) => { if (reason !== "item-press") onValueChange(text); }} // a press would write the label into the field
      autoHighlight="always"
      keepHighlight
    >
      {children}
      {none && <Base.Empty><EmptyState inline icon="search" title={none} text="Try fewer or other words." /></Base.Empty>}
      <Base.List
        aria-label={label}
        data-slot="command-list"
        className={cn("overflow-y-auto overscroll-contain text-sm", className)}
      >
        {groups.map(({ label, items }, i) => (
          <Base.Group key={label ?? i} items={items} className={cn(!label && i > 0 && "mt-2") /* a label makes that room by itself */}>
            {label && <Base.GroupLabel className="px-2 pt-3 pb-1 text-xs font-medium text-faint">{label}</Base.GroupLabel>}
            {items.map((command) => (
              <Base.Item
                key={command.id}
                value={command}
                aria-busy={command.id === busy || undefined}
                aria-current={command.chosen || undefined}
                onClick={() => onPick(command)}
                className={found}
              >
                <CommandLook command={command} match={match} busy={command.id === busy} />
              </Base.Item>
            ))}
          </Base.Group>
        ))}
      </Base.List>
    </Base.Root>
  );
}

/** Its icon and its text stand right above those of the rows. */
const IN_LINE = "[&>input]:pl-[35px] sm:[&>span]:left-px max-sm:[&>span]:-left-[3px]";

type InputProps = {
  label: string;
  placeholder?: string;
  /** Empties it: there is something in it. */
  onClear?: () => void;
  render?: ReactElement;
};
const clear = (onClear?: () => void) => onClear && <IconButton icon="close" label="Clear" size="sm" onClick={onClear} />;

/** The field of the palette, or another one that is given. */
export const CommandInput = ({ label, placeholder, onClear, render = <Input icon="search" enterKeyHint="go" className={IN_LINE} suffix={clear(onClear)} /> }: InputProps) => (
  <Base.Input aria-label={label} placeholder={placeholder} render={render} />
);
