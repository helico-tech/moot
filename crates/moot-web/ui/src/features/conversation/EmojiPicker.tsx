import { useQuery } from "@tanstack/react-query";
import { type KeyboardEvent, memo, type PointerEvent, type ReactElement, type RefObject, useId, useMemo, useRef, useState } from "react";
import { renew } from "@/app/Pane";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Input } from "@/components/ui/input";
import { Popover } from "@/components/ui/popover";
import { Loading, Skeleton } from "@/components/ui/skeleton";
import type { Emoji } from "@/lib/emoji";
import { front, pageOf } from "@/lib/focus";
import { step } from "@/lib/grid";
import { onTouch, usePhone } from "@/lib/phone";
import { recent, used } from "@/lib/recent";
import { cn } from "@/lib/utils";

type Props = {
  open: boolean;
  setOpen: (open: boolean) => void;
  /** It is off the screen. */
  onClosed?: () => void;
  /** The button that opens it. */
  trigger: ReactElement;
  align?: "start" | "end";
  /** What has the focus after it. Without it: the button for who works with the keyboard, and the page for others. */
  back?: () => HTMLElement | null | undefined;
  onPick: (emoji: string) => void;
};

/** All emoji, to pick one from: ui.md, section 5.6. On a phone a sheet. */
export function EmojiPicker({ open, setOpen, onClosed, trigger, align, back, onPick }: Props) {
  // A press on a button with a key has no place on the screen.
  const from = useRef<{ keyed: boolean; page: Element | null | undefined }>(undefined), field = useRef<HTMLInputElement>(null), box = useRef<HTMLDivElement>(null);
  return (
    <Popover
      open={open}
      onOpenChange={(opens, { event, trigger }) => {
        if (opens) from.current = { keyed: event instanceof MouseEvent && event.detail === 0, page: pageOf(trigger) };
        setOpen(opens);
      }}
      onOpenChangeComplete={(opens) => { if (!opens) onClosed?.(); }}
      trigger={trigger}
      label="Emoji"
      align={align}
      first={() => (onTouch() ? box.current : field.current)} // the keyboard of a phone would cover them
      back={() => back?.() ?? (from.current?.keyed || front(from.current?.page))}
      className="flex w-80 flex-col overflow-hidden p-0 max-sm:h-[calc(var(--screen)*.7)] max-sm:pb-(--safe-bottom) sm:h-90"
    >
      <div ref={box} tabIndex={-1} className="flex min-h-0 flex-1 flex-col outline-none">
        <Grid field={field} onPick={(emoji) => { used(emoji); setOpen(false); onPick(emoji); }} />
      </div>
    </Popover>
  );
}

/** They come when somebody first needs them. After an upgrade of the server they are gone, and the page with them. */
const load = async () => {
  try { return { ...(await import("@/lib/emoji")) }; } catch (why) {
    if (await renew(why)) return new Promise<never>(() => {});
    throw why;
  }
};

type Group = { label?: string; items: Emoji[] };

function Grid({ field, onPick }: { field: RefObject<HTMLInputElement | null>; onPick: (emoji: string) => void }) {
  const { data: all, isError, refetch } = useQuery({ queryKey: ["emoji"], queryFn: load, staleTime: Infinity });
  const [text, setText] = useState(""), [at, setAt] = useState(0), [last] = useState(recent), id = useId(), list = useRef<HTMLDivElement>(null), size = usePhone() ? 48 : 36;
  const typed = text.trim();
  const groups = useMemo((): Group[] => {
    if (typed) return all ? [{ items: all.search(typed) }] : [];
    return [{ label: "Recent", items: last.map((emoji) => all?.named(emoji) ?? { emoji, name: emoji, short: "" }) }, ...(all?.groups ?? [])];
  }, [all, typed, last]);
  const shown = useMemo(() => groups.flatMap(({ items }) => items), [groups]), here = shown[at];

  const go = (to: number) => {
    setAt(to);
    document.getElementById(`${id}-${to}`)?.scrollIntoView({ block: "nearest" });
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.nativeEvent.isComposing || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    if (event.key === "Enter") { if (here) onPick(here.emoji); }
    else if (!/^Arrow/.test(event.key)) return;
    else if (here) go(step(groups.map(({ items }) => items.length), at, event.key, Math.max(1, Math.floor(list.current!.firstElementChild!.clientWidth / size))));
    event.preventDefault();
  };
  const under = (event: { target: EventTarget }) => (event.target as Element).closest<HTMLElement>("[data-at]")?.dataset.at;
  const onPointerMove = (event: PointerEvent) => { const to = under(event); if (to !== undefined && event.pointerType !== "touch") setAt(Number(to)); };

  let from = 0;
  return (
    <>
      <div className="px-4 pt-3 pb-2 max-sm:pt-0">
        <Input
          ref={field}
          role="combobox"
          aria-expanded={shown.length > 0}
          aria-controls={shown.length > 0 ? id : undefined}
          aria-autocomplete="list"
          aria-activedescendant={here && `${id}-${at}`}
          aria-label="Search emoji"
          placeholder="Search emoji"
          icon="search"
          enterKeyHint="done"
          autoComplete="off"
          value={text}
          onValueChange={(now) => { setText(now); setAt(0); list.current?.scrollTo(0, 0); }}
          onKeyDown={onKeyDown}
        />
      </div>
      <div className="flex min-h-0 flex-1 flex-col">
        {shown.length > 0 && (
          <div
            ref={list}
            id={id}
            role="listbox"
            aria-label="Emoji"
            tabIndex={-1}
            onMouseDown={(event) => event.preventDefault()} // the field keeps the focus
            onPointerMove={onPointerMove}
            onClick={(event) => { const to = under(event); if (to !== undefined) onPick(shown[Number(to)]!.emoji); }}
            // On the right there is nothing but the bar that one scrolls with, where a system shows one. On a phone it lies over the page, and the columns end where the field does.
            className="overflow-y-auto overscroll-contain pl-4 outline-none max-sm:pr-4"
          >
            {groups.map(({ label, items }) => {
              const first = from;
              from += items.length;
              return <Part key={label ?? ""} id={id} label={label} items={items} from={first} at={at >= first && at < from ? at : -1} />;
            })}
          </div>
        )}
        {isError ? <EmptyState inline className="sm:flex-1" icon="warning" title="Can’t load the emoji" action={<Button onClick={() => { field.current?.focus(); void refetch(); }}>Try again</Button>} />
          : !all ? <Loading className="flex flex-wrap overflow-hidden pl-4 max-sm:grid max-sm:grid-cols-[repeat(auto-fill,minmax(--spacing(12),1fr))] max-sm:justify-items-center max-sm:pr-4">{Array.from({ length: 48 }, (_, i) => <Skeleton key={i} shape="circle" className="m-1.5 size-6 max-sm:m-2.5 max-sm:size-7" />)}</Loading>
          : shown.length === 0 && <EmptyState inline className="sm:flex-1" icon="smile" title={`No emoji for “${typed}”`} />}
      </div>
      <div aria-hidden="true" className="flex h-10 shrink-0 items-center gap-2 border-t px-4">
        {here && <>
          <span className="text-hero">{here.emoji}</span>
          <span className="truncate">{here.name}</span>
          {here.short && <span className="ml-auto max-w-32 truncate text-xs text-faint">:{here.short}:</span>}
        </>}
      </div>
    </>
  );
}

type PartProps = { id: string; label: string | undefined; items: Emoji[]; /** The number of its first one. */ from: number; /** The number of the highlighted one, when it is in here. */ at: number };

/** A group under its label. There are 1870 in all, so a step from one to the next draws no more than its own group. */
const Part = memo(function Part({ id, label, items, from, at }: PartProps) {
  return (
    <div role="group" aria-label={label ?? "Found"} className="pb-1">
      {label && <p aria-hidden="true" className="sticky top-0 z-1 bg-popover py-1 text-xs font-medium text-faint">{label}</p>}
      <div className="grid grid-cols-[repeat(auto-fill,--spacing(9))] max-sm:grid-cols-[repeat(auto-fill,minmax(--spacing(12),1fr))]">
        {items.map(({ emoji, name }, i) => (
          <span
            key={emoji}
            id={`${id}-${from + i}`}
            role="option"
            aria-label={name}
            aria-selected={from + i === at}
            data-at={from + i}
            className={cn("grid size-9 scroll-mt-6 place-items-center rounded-md text-hero select-none max-sm:h-12 max-sm:w-full", from + i === at && "bg-selected")}
          >
            {emoji}
          </span>
        ))}
      </div>
    </div>
  );
});
