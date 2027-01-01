import { defaultRangeExtractor, useVirtualizer } from "@tanstack/react-virtual";
import { type KeyboardEvent, type ReactNode, type Ref, useCallback, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState } from "react";
import { pressed } from "@/lib/keys";
import { usePhone } from "@/lib/phone";
import { cn } from "@/lib/utils";

/** So near the end still counts as the end, in px. */
const END = 40;
/** So near an edge the messages after it are loaded, and so far from the end it is worth a button to go there. */
const NEAR = 400;

/** So much of a page stays on the screen when one turns it with a key, in px. */
const OVERLAP = 40;

/** So much of the list fades below the header and above the composer, in px: the mask and the padding for scrolling below say the same. */
const FADE = 8;

/** The height of a bar that lies over the list (page-bar.tsx), in px. */
const BAR = 36;

/** Where the reader is. */
export type Place = { atEnd: boolean; far: boolean };
/** What it opens at: the newest message, or one that is loaded. That is in the middle, and with `lead` a quarter from the top, unless all from there on fits. */
export type Start = "end" | { id: number; lead?: boolean };

export type MessageListHandle = {
  /** Scrolls a loaded message to the middle. False when it is not loaded. */
  jumpTo: (id: number) => boolean;
  /** Scrolls as little as needed, and gives it the focus. */
  goTo: (id: number) => void;
  toEnd: () => void;
  /** The same, and the focus goes to the newest message when it is in the list, or when `takes` says so. */
  toNewest: (takes: boolean) => void;
};

type Row = { id: number; user_id: number; nonce: string | null };
// Not the index: it shifts when older rows arrive. Not the id alone: my own message gets one when the server answers.
const keyOf = (m: Row | undefined) => (!m ? "start" : m.nonce === null ? m.id : `${m.user_id}/${m.nonce}`);

type Props<T extends Row> = {
  label: string;
  /** Oldest first. */
  messages: T[];
  /** Draws one, as an `article`. What it looks like depends on the one before it. `stop`: Tab goes to it, and to no other one. */
  row: (message: T, before: T | undefined, stop: boolean) => ReactNode;
  /** What stands above the very first one. */
  top: ReactNode;
  /** That stands in the middle of the height which the messages leave free, and not right above them. */
  middle?: boolean;
  /** A few stand at the top of the list, and not at its end. */
  fromTop?: boolean;
  /** A bar lies over its upper edge. The list starts below that, and no message moves for it. */
  barred?: boolean;
  /** Who is typing can lie over the end of it, on a phone. */
  typed?: boolean;
  start: Start;
  /** The newest message gets the focus as soon as it is there: this list came in the place of one that had it. */
  takes?: boolean;
  hasOlder: boolean;
  loadOlder: () => void;
  /** Those that stay in the page wherever the reader is: one that is being changed, and one with a film or a sound that plays. */
  held?: number[];
  /** After a jump: it then ends before the newest message. */
  hasNewer: boolean;
  loadNewer: () => void;
  onPlace: (place: Place) => void;
  ref?: Ref<MessageListHandle>;
};

/** Messages that can be ten thousand, with the newest at the bottom. Only those on the screen are in the page. */
export function MessageList<T extends Row>({ label, messages, row, top, middle = false, fromTop = false, barred = false, typed = false, start, takes = false, hasOlder, loadOlder, held, hasNewer, loadNewer, onPlace, ref }: Props<T>) {
  const scroller = useRef<HTMLDivElement>(null), phone = usePhone();
  // Older pages wait for a scroll of ours to settle, even one already on its way. A prepend would
  // move a jump's index, and before the browser reports a page turn TanStack cannot anchor it.
  const [still, setStill] = useState(false), firstLoaded = useRef<number>(undefined);
  useLayoutEffect(() => { if (still) firstLoaded.current = hasOlder ? messages[0]?.id : undefined; }, [still, hasOlder, messages]);
  const before = !still && firstLoaded.current !== undefined ? messages.findIndex((m) => m.id === firstLoaded.current) : -1;
  // Whether the first loaded one joins the one before it, or starts a day, is known once that is loaded. It waits for that, or it would change under the reader's eyes.
  const lead = before >= 0 ? before + 1 : hasOlder ? 1 : -1, count = Math.max(0, messages.length - lead), at = (index: number) => messages[index + lead];
  const newest = takes ? at(count - 1) : undefined, [focused, setFocused] = useState<string | number | undefined>(newest && keyOf(newest));
  const loaded = (found: (message: T) => boolean) => { const index = messages.findIndex(found); return index < 0 ? -1 : index - lead; };
  const kept = focused === undefined ? -1 : focused === "start" && !hasOlder ? 0 : loaded((m) => keyOf(m) === focused);
  const stays = [kept, ...(held ?? []).map((id) => loaded((m) => m.id === id))];
  // The page that brings the newest message comes to somebody who reads on, and who is not taken past it.
  const open = useRef(hasNewer);
  useLayoutEffect(() => { open.current = hasNewer; }, [hasNewer]);

  // So much stays free above what a scroll goes to.
  const room = useRef(FADE);
  const list = useVirtualizer({
    count,
    getScrollElement: () => scroller.current,
    getItemKey: (index) => keyOf(at(index)),
    estimateSize: () => 56,
    overscan: 8,
    paddingEnd: phone && typed ? 28 : 16, // on a phone who is typing lies over it, 24 px high
    scrollPaddingStart: room.current,
    scrollPaddingEnd: FADE,
    anchorTo: "end", // older rows on top, and rows that grow, leave the view in place
    followOnAppend: !hasNewer && !open.current, // a new last row is followed, but only from the end
    scrollEndThreshold: END,
    // The one with the focus stays in the page, or the focus would be lost with it.
    rangeExtractor: (range) => {
      const shown = defaultRangeExtractor(range), more = stays.filter((index) => index >= 0 && index < count);
      return more.every((index) => shown.includes(index)) ? shown : [...new Set([...shown, ...more])].sort((a, b) => a - b);
    },
  });

  // From the element, not list.isAtEnd(): React calls onScroll before the virtualizer has heard the scroll.
  const [place, setPlace] = useState({ top: false, bottom: true, atEnd: true });
  const look = useCallback(() => {
    const el = scroller.current!, below = el.scrollHeight - el.scrollTop - el.clientHeight;
    const now = { top: el.scrollTop < NEAR, bottom: below <= NEAR, atEnd: below <= END };
    setPlace((old) => (old.top === now.top && old.bottom === now.bottom && old.atEnd === now.atEnd ? old : now));
    return now.atEnd;
  }, []);

  const command = useRef(0);
  const scroll = useCallback((go: (options: { onSettled: () => void }) => void, above = FADE) => {
    const run = ++command.current;
    room.current = list.options.scrollPaddingStart = above;
    setStill(false);
    go({ onSettled: () => { if (run === command.current && scroller.current) { look(); setStill(true); } } });
  }, [look, list]);
  // TanStack follows new and growing rows, not a list box that shrinks (a taller composer, the
  // phone's keyboard). So remember "at the end" from the last scroll and go back there.
  const pinned = useRef(true), height = useRef(0);
  const toEnd = useCallback(() => { pinned.current = true; scroll((options) => list.scrollToEnd(options)); }, [scroll, list]);
  // TanStack follows a new last row. Mine that is on its way stays the last one, and what comes in goes above it: who is at the end stays there too.
  const first = keyOf(messages[Math.max(0, before)]), last = keyOf(messages.at(-1)), rows = useRef({ first, last, count, follows: false });
  useLayoutEffect(() => {
    const old = rows.current;
    rows.current = { first, last, count, follows: !hasNewer };
    if (old.follows && !hasNewer && count > old.count && first === old.first && last === old.last && pinned.current) toEnd();
  }, [first, last, count, hasNewer, toEnd]);
  const jumpTo = (id: number) => {
    const index = loaded((m) => m.id === id);
    if (index < 0) return false;
    pinned.current = false;
    scroll((options) => list.scrollToIndex(index, { align: "center", ...options }), 0);
    return true;
  };

  const leadTo = (id: number) => {
    const el = scroller.current!, index = loaded((m) => m.id === id);
    if (index < 0) return false;
    pinned.current = false;
    scroll(({ onSettled }) => list.scrollToIndex(index, { align: "start", onSettled: (reached) => {
      // Only now it is known how high they are, when they are all there.
      if (reached && !open.current && list.getTotalSize() - (list.measurementsCache[index]?.start ?? 0) <= el.clientHeight) toEnd();
      else onSettled();
    } }), el.clientHeight / 4);
    return true;
  };

  const begin = useRef(() => { if (start === "end" || !(start.lead ? leadTo : jumpTo)(start.id)) toEnd(); });
  useLayoutEffect(() => {
    const el = scroller.current!;
    begin.current();
    const box = new ResizeObserver(() => {
      height.current = el.clientHeight;
      if (pinned.current) toEnd();
      look();
    });
    box.observe(el);
    return () => box.disconnect();
  }, [toEnd, look]);

  // The upper edge goes down, or up again, and what one reads stays where it is.
  const was = useRef(barred);
  useLayoutEffect(() => {
    if (was.current !== barred) scroller.current!.scrollTop += barred ? BAR : -BAR;
    was.current = barred;
  }, [barred]);

  // A new height means the observer has yet to run, and the gap is the resize, not the reader.
  const onScroll = () => {
    const atEnd = look();
    if (scroller.current!.clientHeight === height.current) pinned.current = atEnd;
  };

  const items = list.getVirtualItems(), total = list.getTotalSize();
  useLayoutEffect(() => { look(); }, [look, total]);
  const { atEnd, bottom } = place, now = useMemo<Place>(() => ({ atEnd, far: !bottom }), [atEnd, bottom]);
  // Not before it stands where it opens: until then it can look like the end, and the end counts as read.
  useEffect(() => { if (still) onPlace(now); }, [still, now, onPlace]);

  // Asks the virtualizer: while a wheel turns in Safari the element can be behind it. A page that does not fill the box asks again after each page.
  // And again when the virtualizer comes to an edge after the element: `place` has said so by then, and does not change any more.
  const nearTop = (list.scrollOffset ?? 0) < NEAR, nearEnd = list.getDistanceFromEnd() < NEAR;
  useEffect(() => {
    if (!still) return;
    if (hasOlder && (list.scrollOffset ?? 0) < NEAR) loadOlder();
    if (hasNewer && list.getDistanceFromEnd() < NEAR) loadNewer();
  }, [still, place, nearTop, nearEnd, messages, hasOlder, loadOlder, hasNewer, loadNewer, list]);

  // One stop for Tab. The arrows go from message to message, and one that is not in the page yet gets the focus once it is.
  const wanted = useRef(newest ? count - 1 : -1);
  const go = (index: number) => {
    const message = at(index);
    if (index < 0 || index >= count) return;
    if (!message) return scroll((options) => list.scrollToIndex(index, { align: "auto", ...options })); // what stands above the first one: seen, Tab gets to its buttons
    wanted.current = index;
    setFocused(keyOf(message));
    scroll((options) => list.scrollToIndex(index, { align: "auto", ...options }));
  };
  // A page further on the focus comes along, to the nearest message that is all there. Until it has, no key does anything to the one that is out of sight.
  const turned = useRef(false);
  const toNewest = (takes: boolean) => {
    turned.current = false; // the page that still turned has no say any more
    if (takes || kept >= 0) {
      wanted.current = count - 1;
      setFocused(keyOf(at(count - 1)));
    }
    toEnd();
  };
  useLayoutEffect(() => {
    if (wanted.current < 0) return;
    const message = scroller.current!.querySelector<HTMLElement>(`[data-index="${wanted.current}"] article`);
    if (!message) return;
    wanted.current = -1;
    if (!message.contains(document.activeElement)) message.focus({ preventScroll: true }); // else what is in it has taken it
  });
  /** The messages that are all there, or when none is, those of which one sees a part. With the list all the way up the first one is, though it fades. */
  const onScreen = () => {
    const { scrollTop: top, clientHeight } = scroller.current!, { startIndex: from, endIndex: to } = list.range ?? { startIndex: 0, endIndex: -1 };
    const there = list.measurementsCache.slice(from, to + 1).filter(({ index }) => at(index)), whole = there.filter(({ start, end }) => start >= (top && top + FADE) && end <= top + clientHeight - FADE);
    return whole.length ? whole : there;
  };
  const turn = (by: number) => {
    turned.current = true;
    if (by === Infinity) return toEnd();
    pinned.current = false;
    scroll((options) => (by === -Infinity ? list.scrollToOffset(0, options) : list.scrollBy(by * (scroller.current!.clientHeight - OVERLAP), options)));
  };
  // Before a next key can come: one between the two would be for the message that is out of sight.
  useLayoutEffect(() => {
    if (!still || !turned.current) return;
    turned.current = false;
    // Nothing scrolls for it: older ones can be on their way by now, and they move what a scroll aims at.
    const seen = onScreen(), next = seen.at(kept < (seen[0]?.index ?? 0) ? 0 : -1);
    if (kept < 0 || !next || seen.some(({ index }) => index === kept)) return;
    wanted.current = next.index;
    setFocused(keyOf(at(next.index)));
  }, [still]);
  const onKeyDownCapture = (event: KeyboardEvent<HTMLElement>) => {
    if (!(event.target as HTMLElement).matches("article")) return;
    const is = (...keys: string[]) => keys.some((key) => pressed(event, key));
    const by = is("PageUp", "Shift+ ") ? -1 : is("PageDown", " ") ? 1 : is("Home") ? -Infinity : is("End") ? Infinity : 0;
    if (by) turn(by);
    else if (!turned.current || event.key === "Tab" || event.key === "Escape") return;
    event.preventDefault();
    event.stopPropagation();
  };
  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    const step = pressed(event, "Up") ? -1 : pressed(event, "Down") ? 1 : 0;
    if (!step || !(event.target as HTMLElement).matches("article")) return;
    event.preventDefault();
    go(kept + step);
  };
  useImperativeHandle(ref, () => ({ jumpTo, toEnd, toNewest, goTo: (id) => go(loaded((m) => m.id === id)) }));

  // While the focus is in the list, Tab leaves it. From outside Tab comes to one that is on the screen, or the list would move: to the one it opened at, such as the first new one, until one is at the end, and else to the lowest.
  const seen = scroller.current ? onScreen() : [], opened = start === "end" || atEnd ? -1 : loaded((m) => m.id === start.id);
  const stop = kept >= 0 ? kept : (seen.find(({ index }) => index === opened) ?? seen.at(-1))?.index;
  // Nor does it stop at what stands above the first one while that is out of sight: the list would scroll all the way up.
  const above = kept !== 0 && (list.range?.startIndex ?? 0) > 0;

  return (
    <div
      ref={scroller}
      role="log"
      aria-live="off"
      aria-label={label}
      onScroll={onScroll}
      onKeyDownCapture={onKeyDownCapture}
      onKeyDown={onKeyDown}
      onFocus={({ target }) => setFocused(keyOf(at(Number(target.closest<HTMLElement>("[data-index]")?.dataset.index))))}
      onBlur={({ currentTarget, relatedTarget }) => { if (!currentTarget.contains(relatedTarget)) setFocused(undefined); }}
      // TanStack holds the place, and `barred` does. Chrome would do it once more.
      // What goes behind the header and the composer fades: a line would be cut in half there, and on a phone beside its round corners by nothing.
      className={cn("flex h-full [overflow-anchor:none] scroll-py-2 flex-col overflow-x-hidden overflow-y-auto [--over:0px] mask-[linear-gradient(to_top,transparent,black_8px,black_calc(100%-8px-var(--over)),transparent_calc(100%-var(--over)))]", barred && "border-t-36 border-transparent [--over:36px]")}
    >
      {/* A few messages stand at the bottom. */}
      <div className={cn("relative w-full shrink-0", middle ? "grow" : !fromTop && "mt-auto")} style={{ height: total }}>
        {items.map((item) => {
          const message = at(item.index);
          // Measured is what it needs, and not what it gets: its place depends on the height of the others.
          return middle && !message ? (
            <div key={item.key} className="absolute inset-x-0 top-0 flex flex-col justify-center" style={{ bottom: total - item.size }}>
              <div ref={list.measureElement} data-index={item.index} inert={above}>{top}</div>
            </div>
          ) : (
            <div key={item.key} ref={list.measureElement} data-index={item.index} inert={!message && above} className="absolute inset-x-0" style={{ top: middle ? `calc(100% - ${total}px)` : 0, transform: `translateY(${item.start}px)` }}>
              {message ? row(message, messages[item.index + lead - 1], item.index === stop) : top}
            </div>
          );
        })}
      </div>
    </div>
  );
}
