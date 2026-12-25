import { type RefObject, use, useEffect, useLayoutEffect, useRef } from "react";
import { createPortal } from "react-dom";
import { usePhone } from "@/lib/phone";
import { type Command, CommandLook } from "./command-list";
import { found, Layer } from "./layer";

const ROOM = 298, ROOM_ON_PHONE = 362, GAP = 4; // px: eight rows, and to the box

/** `said`: its name where the icon says a part of it, "#website". */
export type Offered = Command & { said?: string };

type Props = {
  /** What its rows build their ids on: the field names the highlighted one with `rowId`. */
  id: string;
  /** Its name, for screen readers: "People". */
  label: string;
  items: Offered[];
  /** Which one is highlighted. */
  at: number;
  onAt: (at: number) => void;
  /** What was typed. Its letters are bold. */
  match: string;
  onPick: (item: Offered) => void;
};

export const rowId = (id: string, at: number) => `${id}-${at}`;

/**
 * The completions of the composer: a card of up to 8 rows. It never has the focus. The field keeps that and its own role, as a box
 * of several lines cannot be a combobox: so this is no `CommandList`, which only looks the same.
 */
export function CompletionList({ id, label, items, at, onAt, match, onPick }: Props) {
  useEffect(() => { void document.getElementById(rowId(id, at))?.scrollIntoView({ block: "nearest" }); }, [id, at]);
  return (
    <div
      id={id}
      role="listbox"
      aria-label={label}
      data-slot="command-list"
      onMouseDown={(event) => event.preventDefault()} // the field keeps the focus
      className="max-h-[inherit] overflow-y-auto overscroll-contain rounded-lg border bg-popover p-1 text-sm shadow-md max-sm:rounded-none max-sm:border-x-0"
    >
      {items.map((item, i) => (
        <div
          key={item.id}
          id={rowId(id, i)}
          role="option"
          aria-label={item.said}
          aria-selected={i === at}
          data-highlighted={i === at || undefined}
          onPointerMove={() => { if (i !== at) onAt(i); }}
          onClick={() => onPick(item)}
          className={found}
        >
          <CommandLook command={item} match={match} />
        </div>
      ))}
    </div>
  );
}

/** Puts it above a box, whatever that box is in, and below it where there is more room. On a phone it is as wide as the screen. */
export function Completions({ over, ...props }: Props & { over: RefObject<HTMLElement | null> }) {
  const place = useRef<HTMLDivElement>(null), room = usePhone() ? ROOM_ON_PHONE : ROOM;
  useLayoutEffect(() => {
    const box = over.current!.closest("[data-slot=composer]")!;
    const put = () => {
      const { top, bottom, left, width } = box.getBoundingClientRect(), below = window.innerHeight - bottom, above = top > room + 2 * GAP || top >= below, { style } = place.current!;
      style.top = `${above ? top - GAP : bottom + GAP}px`;
      style.translate = above ? "0 -100%" : "";
      style.maxHeight = `${Math.min(room, (above ? top : below) - 2 * GAP)}px`;
      style.setProperty("--left", `${left}px`);
      style.setProperty("--width", `${width}px`);
    };
    put();
    const size = new ResizeObserver(put);
    size.observe(box);
    window.addEventListener("resize", put);
    window.addEventListener("scroll", put, true);
    return () => {
      size.disconnect();
      window.removeEventListener("resize", put);
      window.removeEventListener("scroll", put, true);
    };
  }, [over, room]);
  return createPortal(
    <div ref={place} className="fixed left-(--left) z-60 w-[min(var(--width),--spacing(100))] max-sm:inset-x-0 max-sm:w-auto"><CompletionList {...props} /></div>,
    use(Layer) ?? document.body,
  );
}
