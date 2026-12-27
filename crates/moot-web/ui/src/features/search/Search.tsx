import { keepPreviousData, useInfiniteQuery } from "@tanstack/react-query";
import { type KeyboardEvent, type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useLocation, useNavigate } from "react-router";
import { ApiError, call } from "@/api/client";
import type { Boot } from "@/api/events";
import { SEARCH as KEY } from "@/api/search";
import { useBoot } from "@/app/boot";
import { Button } from "@/components/ui/button";
import type { Command } from "@/components/ui/command-list";
import { EmptyState } from "@/components/ui/empty-state";
import { FilterButton, FilterList } from "@/components/ui/filter";
import { SearchInput } from "@/components/ui/input";
import { Menu, MenuRadio } from "@/components/ui/menu";
import { byName, type Channel, channelIcon, directs, nameOf, others, useChannels } from "@/features/conversation/channels";
import { Content } from "@/features/settings/Content";
import { pressed } from "@/lib/keys";
import { isEnough } from "@/lib/marks";
import { onTouch } from "@/lib/phone";
import { say } from "@/lib/say";
import { useToday } from "@/lib/today";
import { cn } from "@/lib/utils";
import { Result } from "./Result";
import { ResultsSkeleton } from "./SearchSkeleton";

const WAIT = 250; // ms after the last letter
const LONGEST = 200; // characters
const DAY = 86_400_000, HOUR = 3_600_000;
const TIMES = [{ value: "", label: "Any time" }, { value: "7", label: "Last 7 days" }, { value: "30", label: "Last 30 days" }, { value: "365", label: "Last year" }];

/** Where somebody was when they left a page of results, by its place in the browser's history: Back brings them there again. */
let left: { key: string; top: number; id: string | undefined } | undefined;

const idIn = (text: string | null) => (text && /^[1-9]\d{0,14}$/.test(text) ? Number(text) : undefined);
const small = (text: string) => text.charAt(0).toLowerCase() + text.slice(1);

/** What the address asks for: `?q=&in=&from=&since=`. */
function useAsked() {
  const { search, state } = useLocation(), navigate = useNavigate(), address = new URLSearchParams(search);
  /** In place of what it was: Back leaves the page, and does not go through all that was typed. */
  const ask = (next: Partial<Record<"q" | "in" | "from" | "since", string>>) => {
    for (const [name, value] of Object.entries(next)) if (value) address.set(name, value); else address.delete(name);
    navigate({ search: address.toString() }, { replace: true, state });
  };
  const since = address.get("since") ?? "";
  return { q: (address.get("q") ?? "").trim().slice(0, LONGEST), within: idIn(address.get("in")), by: idIn(address.get("from")), since: TIMES.some(({ value }) => value === since) ? since : "", ask };
}

/** `/search`: finds messages by their words. */
export function Search() {
  const boot = useBoot(), { key } = useLocation(), { q, ask, since, ...asked } = useAsked(), today = useToday();
  const { channels, loaded, failed } = useChannels();
  // What is not there leaves nothing out. Of a channel one knows that only once all of them are, and the search waits for it.
  const channel = channels.find(({ id }) => id === asked.within), within = channel || !loaded ? asked.within : undefined, author = boot.users.find(({ id }) => id === asked.by), known = channel !== undefined || asked.within === undefined || loaded || failed;
  const enough = isEnough(q), filtered = within !== undefined || author !== undefined || since !== "";

  const input = { query: q, channel: within ?? null, author: author?.id ?? null, from: since ? today - Number(since) * DAY : null };
  const { data, error, isPlaceholderData: old, hasNextPage, isFetchNextPageError, fetchNextPage, refetch } = useInfiniteQuery({
    queryKey: [...KEY, input],
    queryFn: ({ signal, pageParam }) => call("search.messages", { ...input, cursor: pageParam }, signal),
    initialPageParam: null as string | null,
    getNextPageParam: ({ next_cursor }) => next_cursor,
    enabled: enough && known,
    placeholderData: keepPreviousData, // what was found for one letter less stays until the answer is there
    gcTime: HOUR, // for whoever comes back
  });
  const items = enough ? data?.pages.flatMap((page) => page.items) : undefined, count = old ? undefined : items?.length, more = hasNextPage;
  useEffect(() => { if (count !== undefined) say(count === 0 ? `Nothing found for “${q}”` : count === 1 ? "1 message found" : more ? `The newest ${count} messages found` : `${count} messages found`); }, [count, more, q]);

  const field = useRef<HTMLInputElement>(null), list = useRef<HTMLUListElement>(null), on = useRef<string>(undefined), entry = useRef(key);
  useLayoutEffect(() => { entry.current = key; }, [key]);
  const links = () => [...list.current?.querySelectorAll("a") ?? []];
  // Back: at the same result, in the same place. Else one types at once, but on a phone the keyboard would lie over what was found.
  useLayoutEffect(() => {
    const scroller = field.current!.closest<HTMLElement>(".overflow-y-auto")!, back = left?.key === key ? left : undefined;
    if (back) scroller.scrollTop = back.top;
    const link = back?.id && links().find(({ dataset }) => dataset.id === back.id);
    if (link) link.focus({ preventScroll: true });
    else if (!(onTouch() && q)) field.current!.focus({ preventScroll: true });
    return () => { left = { key: entry.current, top: scroller.scrollTop, id: on.current }; };
  }, []);

  const [typed, setTyped] = useState(q), [was, setWas] = useState(q), [mine, setMine] = useState(q);
  // The palette has opened this page once more, with another text. What went from the field to the address is behind it when a letter has come since.
  if (was !== q) {
    setWas(q);
    if (q !== mine) { setMine(q); setTyped(q); }
  }
  const next = typed.trim(), look = () => { setMine(next); ask({ q: next }); };
  useEffect(() => {
    if (next === q) return;
    const timer = setTimeout(look, WAIT);
    return () => clearTimeout(timer);
  }); // with each change: a filter that is picked meanwhile is in the address too

  const onKey = (event: KeyboardEvent) => {
    if (event.nativeEvent.isComposing) return;
    const all = links(), inField = event.target === field.current, at = all.indexOf(event.target as HTMLAnchorElement);
    if (!inField && at < 0) return; // in one of the filters
    const is = (keys: string) => pressed(event.nativeEvent, keys);
    if (is("Down")) all[at + 1]?.focus();
    else if (is("Up") && !inField) (all[at - 1] ?? field.current!).focus();
    else if (is("Enter") && inField) {
      if (next !== q) look();
      else if (onTouch()) field.current!.blur(); // the keyboard goes, and what was found shows
      else if (!old) all[0]?.click();
    } else return;
    event.preventDefault();
  };

  const again = () => { field.current!.focus(); void refetch(); };
  const results = (): ReactNode => {
    if (!enough) return <EmptyState inline icon="search" title="Search messages" text="Words in any channel you can read. Results are newest first." />;
    if (error && !items) return (
      <EmptyState inline icon="warning" title="Can’t load the results" text={error instanceof ApiError && error.code === "rate_limited" ? error.message : "Check your connection and try again."} action={<Button onClick={again}>Try again</Button>} />
    );
    if (!items) return <ResultsSkeleton />;
    if (items.length === 0) return (
      <EmptyState
        inline
        icon="search"
        title={`Nothing found for “${q}”`}
        text="Try fewer or other words."
        action={filtered && <Button onClick={() => { field.current!.focus(); ask({ in: "", from: "", since: "" }); }}>Search everywhere</Button>}
      />
    );
    return (
      <>
        <ul ref={list} aria-label="Results" aria-busy={old} onClick={({ target }) => { on.current = (target as Element).closest("a")?.dataset.id; }} className={cn("-mx-2", old && "opacity-50 transition-opacity delay-150")}>
          {items.map((message) => <Result key={message.id} message={message} channel={channels.find(({ id }) => id === message.channel_id)} boot={boot} typed={q} today={today} />)}
        </ul>
        {isFetchNextPageError ? (
          <EmptyState inline icon="warning" title="Can’t load more" text="Check your connection and try again." action={<Button onClick={() => { links().at(-1)?.focus(); void fetchNextPage(); }}>Try again</Button>} />
        ) : hasNextPage && !old && <More key={items.length} onSeen={() => void fetchNextPage()} />}
      </>
    );
  };

  return (
    <Content>
      <div onKeyDown={onKey} onFocus={({ target }) => { on.current = target.dataset.id; }}>
        <SearchInput ref={field} name="search" aria-label="Search messages" placeholder="Search messages" maxLength={LONGEST} autoComplete="off" value={typed} onValueChange={setTyped} />
        <div role="group" aria-label="Filters" className="mt-2 flex flex-wrap gap-2">
          <Within channels={channels} channel={channel} boot={boot} onPick={(id) => ask({ in: id })} />
          <By boot={boot} author={author} onPick={(id) => ask({ from: id })} />
          <Menu trigger={<FilterButton label="When" value={small(TIMES.find(({ value }) => value === since)!.label)} on={since !== ""} />}>
            <MenuRadio label="When" options={TIMES} value={since} onValueChange={(value) => ask({ since: value })} />
          </Menu>
        </div>
        <div className="mt-3">{results()}</div>
      </div>
    </Content>
  );
}

const ANY = "";

function Within({ channels, channel, boot, onPick }: { channels: Channel[]; channel: Channel | undefined; boot: Boot; onPick: (id: string) => void }) {
  const named = channels.filter(({ kind }) => kind !== "dm").sort(byName).map((one): Command => ({ id: String(one.id), label: one.name ?? "", icon: channelIcon(one), ...(one.archived_at !== null && { note: "Archived" }) }));
  const talks = directs(boot).map((one): Command => ({ id: String(one.id), label: nameOf(one, boot), user: others(one, boot)[0]! }));
  return (
    <FilterList
      label="In"
      value={channel ? nameOf(channel, boot) : "any channel"}
      on={channel !== undefined}
      choices={[{ id: ANY, label: "Any channel", icon: "comment" }, ...named, ...talks]}
      chosen={channel ? String(channel.id) : ANY}
      onPick={onPick}
      find="Find a channel or person"
      none="Nothing has that name"
    />
  );
}

function By({ boot, author, onPick }: { boot: Boot; author: Boot["users"][number] | undefined; onPick: (id: string) => void }) {
  const people = [...boot.users].sort((a, b) => a.name.localeCompare(b.name)).map((user): Command => ({ id: String(user.id), label: user.name, note: `@${user.handle}`, user }));
  return (
    <FilterList
      label="From"
      value={author?.name ?? "anyone"}
      on={author !== undefined}
      choices={[{ id: ANY, label: "Anyone", icon: "users" }, ...people]}
      chosen={author ? String(author.id) : ANY}
      onPick={onPick}
      find="Find someone"
      none="Nobody has that name"
    />
  );
}

/** The end of what is loaded. Before one sees it the next results are on their way. */
function More({ onSeen }: { onSeen: () => void }) {
  const end = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const look = new IntersectionObserver(([seen]) => { if (seen?.isIntersecting) onSeen(); }, { root: end.current!.closest(".overflow-y-auto"), rootMargin: "600px" });
    look.observe(end.current!);
    return () => look.disconnect();
  }, []);
  return <div ref={end}><ResultsSkeleton rows={1} /></div>;
}
