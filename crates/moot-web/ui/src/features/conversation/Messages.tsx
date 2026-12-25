import { useQuery, useQueryClient } from "@tanstack/react-query";
import { type MouseEvent, type ReactNode, type RefObject, useCallback, useEffect, useEffectEvent, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useLocation } from "react-router";
import { words } from "@/api/client";
import type { Boot } from "@/api/events";
import { listKey, loadNewer, loadOlder, lookAgain, type Message as Of, type Page, readPage } from "@/api/messages";
import { drop, sendAgain, type Unsent, useUnsent } from "@/api/unsent";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { toast } from "@/components/ui/toast";
import { focusPage } from "@/lib/focus";
import { count, day, sameDay } from "@/lib/format";
import { useToday } from "@/lib/today";
import type { Channel } from "./channels";
import { ConversationSkeleton } from "./ConversationSkeleton";
import { DayLine } from "./DayLine";
import { joins, Message } from "./Message";
import { MessageList, type MessageListHandle, type Place, type Start } from "./MessageList";

const LIT = 1600; // ms
const AGAIN = 3000; // ms until a page that did not come is asked for once more

/** Whether the list can show it. The first one waits for those before it (MessageList). */
const has = (page: Page, id: number) => page.items.findIndex((message) => message.id === id) >= (page.has_older ? 1 : 0);

/** The messages around one, or the newest ones when it is gone. Without one: the newest ones. */
async function read(channel: number, id: number | undefined, signal?: AbortSignal) {
  if (id !== undefined) {
    const page = await readPage(channel, { around: id }, signal);
    if (has(page, id)) return page;
    toast("That message is gone.");
  }
  return readPage(channel, {}, signal);
}

/** `?m=<id>`: the message that the address is about. `key` is another one each time that somebody goes there. */
function useWanted() {
  const { search, key } = useLocation(), id = Number(new URLSearchParams(search).get("m"));
  return { id: Number.isSafeInteger(id) && id > 0 ? id : undefined, key };
}

/** One page at a time. */
function useLoad(load: () => Promise<void>) {
  const busy = useRef(false), [round, setRound] = useState(0);
  return useCallback(() => {
    if (busy.current) return;
    busy.current = true;
    const done = () => { busy.current = false; setRound((n) => n + 1); }; // another function: the list then asks whether it needs more
    load().then(done, () => setTimeout(done, AGAIN));
  }, [load, round]);
}

type Props = {
  channel: Channel;
  boot: Boot;
  /** What stands above the first message. */
  top: ReactNode;
};

/** The messages of a channel, or why there are none. */
export function Messages(props: Props) {
  const { id, me } = props.channel, qc = useQueryClient(), { id: wanted } = useWanted(), live = !!me;
  const around = useRef(wanted);
  // Events keep what is cached up to date, but it can end in the middle, after a jump.
  useState(() => {
    const page = qc.getQueryData<Page>(listKey(id));
    if (page && (wanted === undefined ? page.has_newer : !has(page, wanted))) qc.removeQueries({ queryKey: listKey(id) });
  });
  const { data: page, isError, refetch } = useQuery({
    queryKey: listKey(id),
    queryFn: ({ signal }) => read(id, around.current, signal),
    staleTime: Infinity,
    refetchOnMount: live || "always",
  });

  // What is written while the list is missing would not be seen anywhere: that is a reason to ask again.
  const unsent = useUnsent(id, props.boot.me.user.id), written = unsent.at(-1)?.id;
  useEffect(() => { if (isError && written !== undefined) void refetch(); }, [written]);

  // Of a channel that one only looks at no event tells.
  useEffect(() => {
    if (live) return;
    const back = () => { if (!document.hidden) lookAgain(qc, id); };
    window.addEventListener("focus", back);
    document.addEventListener("visibilitychange", back);
    return () => {
      window.removeEventListener("focus", back);
      document.removeEventListener("visibilitychange", back);
    };
  }, [live, qc, id]);

  return (
    <div className="relative min-h-0 flex-1">
      {page ? <Shown page={page} unsent={unsent} around={around} {...props} />
        : <div className="h-full overflow-y-auto">{isError ? <CantLoad as="h2" again={() => void refetch()} /> : <ConversationSkeleton />}</div>}
    </div>
  );
}

function Shown({ channel: { id, name, last_message_id }, boot, top, page, unsent, around }: Props & { page: Page; unsent: Unsent[]; around: RefObject<number | undefined> }) {
  const qc = useQueryClient(), wanted = useWanted(), today = useToday(), list = useRef<MessageListHandle>(null);
  const users = useMemo(() => new Map(boot.users.map((user) => [user.id, user])), [boot.users]);
  const older = useLoad(useCallback(() => loadOlder(qc, id), [qc, id])), newer = useLoad(useCallback(() => loadNewer(qc, id), [qc, id]));

  // Another run of messages is another list, which opens at its own place.
  const [view, setView] = useState<{ round: number; start: Start }>(() => ({ round: 0, start: wanted.id !== undefined && has(page, wanted.id) ? { id: wanted.id } : "end" }));
  const [lit, setLit] = useState(view.start === "end" ? undefined : view.start.id);
  useEffect(() => {
    if (lit === undefined) return;
    const timer = setTimeout(() => setLit(undefined), LIT);
    return () => clearTimeout(timer);
  }, [lit]);
  const show = async (message?: number) => {
    try {
      const next = await read(id, message), start = message !== undefined && has(next, message) ? { id: message } : "end";
      around.current = start === "end" ? undefined : message;
      qc.setQueryData<Page>(listKey(id), next);
      setView(({ round }) => ({ round: round + 1, start }));
      setLit(start === "end" ? undefined : start.id);
    } catch (error) {
      toast(words(error), { kind: "error" });
    }
  };

  // Not again on the way back from a pane, which has an address of its own.
  const been = useRef(wanted.key);
  const go = useEffectEvent((message: number) => { if (list.current?.jumpTo(message)) setLit(message); else void show(message); });
  useEffect(() => {
    if (wanted.id === undefined || been.current === wanted.key) return;
    been.current = wanted.key;
    go(wanted.id);
  }, [wanted.id, wanted.key]);

  // My own that the server has not said yes to stand last, and none of them while messages before them are missing.
  const messages = useMemo<(Of | Unsent)[]>(() => {
    if (page.has_newer) return page.items;
    const there = new Set(page.items.map(({ nonce }) => nonce)), last = page.items.at(-1)?.created_at ?? 0;
    return [...page.items, ...unsent.filter(({ nonce }) => !there.has(nonce)).map((message) => ({ ...message, created_at: Math.max(message.created_at, last) }))];
  }, [page, unsent]);
  // One can have arrived although its answer did not.
  useEffect(() => drop(qc, page.items.map(({ nonce }) => nonce)), [qc, page.items]);
  // Who writes sees it, wherever they were reading.
  const written = unsent.at(-1)?.id ?? 0, known = useRef(written);
  const toEnd = useEffectEvent(() => { if (page.has_newer) void show(); else list.current?.toEnd(); });
  useLayoutEffect(() => {
    if (written > known.current) toEnd();
    known.current = Math.max(known.current, written);
  }, [written]);

  // What came in while the end was not on the screen.
  const newest = (page.beyond?.at(-1) ?? page.items.at(-1))?.id ?? 0;
  const [{ atEnd, far }, setPlace] = useState<Place>({ atEnd: view.start === "end", far: false }), [seen, setSeen] = useState(() => Math.max(newest, last_message_id ?? 0));
  useEffect(() => { if (atEnd && !page.has_newer) setSeen(newest); }, [atEnd, page.has_newer, newest]);
  const fresh = useMemo(() => [...page.items, ...(page.beyond ?? [])].filter((message) => message.id > seen && message.user_id !== boot.me.user.id).length, [page, seen, boot.me.user.id]);

  return (
    <>
      <MessageList
        key={view.round}
        ref={list}
        label={`Messages in #${name}`}
        messages={messages}
        top={top}
        start={view.start}
        hasOlder={page.has_older}
        loadOlder={older}
        hasNewer={page.has_newer}
        loadNewer={newer}
        onPlace={setPlace}
        row={(message, before, stop) => (
          <>
            {(!before || !sameDay(message.created_at, before.created_at)) && <DayLine label={day(message.created_at, today)} />}
            <Message message={message} author={users.get(message.user_id) ?? { id: message.user_id, name: "Somebody" }} joined={joins(message, before)} stop={stop} lit={message.id === lit} sending={"failed" in message && !message.failed}>
              {"failed" in message && message.failed && <NotSent message={message} />}
            </Message>
          </>
        )}
      />
      {(page.has_newer || far || (fresh > 0 && !atEnd)) && (
        <div className="pointer-events-none absolute inset-x-0 bottom-4 flex justify-center">
          <Button
            icon="arrow-down"
            className="pointer-events-auto rounded-full shadow-sm"
            onClick={(event) => { event.currentTarget.closest("main")?.focus(); if (page.has_newer) void show(); else list.current?.toEnd(); }}
          >
            {fresh > 0 ? `${count(fresh)} new ${fresh === 1 ? "message" : "messages"}` : "Jump to latest"}
          </Button>
        </div>
      )}
    </>
  );
}

/** Below a message that did not get through. */
function NotSent({ message: { nonce } }: { message: Unsent }) {
  const qc = useQueryClient();
  const press = (run: (nonce: string) => void) => (event: MouseEvent) => {
    focusPage(event.currentTarget.closest("main")); // the button goes, and the focus would go with it
    run(nonce!);
  };
  return (
    <div className="flex items-center gap-2 pt-1 pb-0.5 text-sm">
      <p className="text-destructive">Not sent.</p>
      <Button size="sm" onClick={press((nonce) => sendAgain(qc, nonce))}>Try again</Button>
      <Button size="sm" variant="ghost" onClick={press((nonce) => drop(qc, [nonce]))}>Delete</Button>
    </div>
  );
}

/** In place of the messages. `h1` where the page has no other title. */
export const CantLoad = ({ as, again }: { as: "h1" | "h2"; again: () => void }) => (
  <EmptyState
    as={as}
    icon="warning"
    title="Can’t load these messages"
    text="Check your connection and try again."
    action={<Button onClick={(event) => { event.currentTarget.closest("main")?.focus(); again(); }}>Try again</Button>}
  />
);
