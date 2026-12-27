import { Dialog as Base } from "@base-ui/react/dialog";
import { use, useLayoutEffect, useRef, useState } from "react";
import { cn } from "@/lib/utils";
import { type Command, type CommandGroup, CommandInput, CommandList } from "./command-list";
import { IconButton } from "./icon-button";
import { alone, Layer, scrim, Step, useLeaves } from "./layer";

type Found = {
  groups: CommandGroup[];
  /** Its letters are bold in the list. */
  match: string;
};
type BodyProps = {
  /** What the field is for: its name and its placeholder. */
  label: string;
  /** Of the list, for screen readers. */
  list: string;
  /** What there is for a text, best match first. For an empty one: what one is likely to want. */
  find: (typed: string) => Found;
  /** What it says when there is nothing. */
  none: (typed: string) => string;
  /** What takes a while says at its end whether it is done. Until then its row is busy, and nothing else is typed or picked. */
  onPick: (command: Command) => void | Promise<boolean>;
};
type Props = BodyProps & {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** What has the focus when it closes. `null`: what had it before. `false`: another page takes it. */
  back: () => Element | null | false;
};

/** A field, and below it everything one can go to or do. On top of the page; on a phone a page of its own. */
export function Palette({ open, onOpenChange, back, ...body }: Props) {
  const popup = useRef<HTMLDivElement>(null), left = useLeaves(popup, () => onOpenChange(false));
  return (
    <Base.Root open={open} onOpenChange={onOpenChange}>
      <Base.Portal container={use(Layer)}>
        <Base.Backdrop onMouseDown={(event) => event.preventDefault()} className={cn(scrim, "z-50 max-sm:hidden")} />
        <Base.Popup
          ref={popup}
          render={alone}
          data-slot="dialog"
          initialFocus={() => popup.current?.querySelector("input") ?? true}
          finalFocus={() => left(back())}
          className="fixed inset-x-0 top-(--dialog-top) z-50 mx-auto flex max-h-(--dialog-height) w-140 flex-col rounded-xl border bg-popover text-sm shadow-lg outline-none transition-[opacity,translate] duration-(--base) data-ending-style:opacity-0 data-ending-style:duration-(--fast) data-starting-style:-translate-y-1 data-starting-style:opacity-0 max-sm:inset-x-0 max-sm:top-(--above) max-sm:bottom-(--keyboard) max-sm:max-h-none max-sm:w-auto max-sm:rounded-none max-sm:border-0 max-sm:bg-background max-sm:pt-[max(env(safe-area-inset-top),var(--toasts))] max-sm:shadow-none"
        >
          <Step />
          <Base.Title className="sr-only">{body.label}</Base.Title>
          <Body {...body} />
        </Base.Popup>
      </Base.Portal>
    </Base.Root>
  );
}

/** Its own part, so that each opening starts with an empty field. */
function Body({ label, list, find, none, onPick }: BodyProps) {
  // At once, and not a frame later, as a dialog does it: who knows the keys types on right behind them.
  const top = useRef<HTMLDivElement>(null);
  const focus = () => top.current?.querySelector("input")?.focus();
  useLayoutEffect(focus, []);
  const [text, setText] = useState(""), { groups, match } = find(text), [busy, setBusy] = useState<string>();
  const pick = async (command: Command) => {
    if (busy) return;
    const done = onPick(command);
    if (!done) return;
    setBusy(command.id);
    if (!(await done)) setBusy(undefined);
  };
  return (
    <CommandList label={list} groups={groups} value={text} match={match} onValueChange={setText} onPick={pick} busy={busy} none={none(text.trim())} className={cn("px-2 pb-2 max-sm:flex-1 max-sm:pb-[max(8px,var(--safe-bottom))]", !groups[0]?.label && "max-sm:pt-2")}>
      <div ref={top} className="flex shrink-0 items-center p-2 max-sm:h-15 max-sm:border-b max-sm:pr-(--gutter) max-sm:pl-0">
        {/* The arrow stands where that of every page does. */}
        <Base.Close render={<IconButton icon="chevron-left" label="Close" className="justify-start max-sm:pl-[5px] sm:hidden" />} />
        <CommandInput label={label} placeholder={label} onClear={text ? () => { if (!busy) setText(""); focus(); } : undefined} />
      </div>
    </CommandList>
  );
}
