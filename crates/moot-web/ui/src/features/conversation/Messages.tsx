import { useQuery, useQueryClient } from "@tanstack/react-query";
import { type Dispatch, type MouseEvent, type ReactNode, type Ref, type RefObject, type SetStateAction, useCallback, useEffect, useEffectEvent, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useLocation, useNavigate } from "react-router";
import { words } from "@/api/client";
import type { Boot } from "@/api/events";
import { listKey, loadNewer, loadOlder, lookAgain, type Message as Of, type Page, readPage, readRun } from "@/api/messages";
import { react } from "@/api/reactions";
import { firstNew, markRead, nothingNew } from "@/api/read";
import { drop, inOrder, listed, sendAgain, type Unsent, useUnsent } from "@/api/unsent";
import { isAdmin } from "@/app/boot";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { toast } from "@/components/ui/toast";
import { focusPage, front } from "@/lib/focus";
import { count, day, sameDay } from "@/lib/format";
import { keep, kept } from "@/lib/kept";
import { NamesContext } from "@/lib/mentions";
import { usePaneLink } from "@/lib/pane";
import { usePresent } from "@/lib/present";
import { say } from "@/lib/say";
import { useToday } from "@/lib/today";
import { type Channel, nameOf } from "./channels";
import { ConversationSkeleton } from "./ConversationSkeleton";
import { DayLine } from "./DayLine";
import { DeleteMessage } from "./DeleteMessage";
import { Editor, editKey } from "./Editor";
import { type Act, joins, Message } from "./Message";
import { MessageList, type MessageListHandle, type Place } from "./MessageList";
import { useNames } from "./names";
import type { Reacting } from "./Reactions";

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

/** The messages around a read mark, or the newest ones when nothing new is near it. So many that those after it fill a screen: only then it shows whether they all fit on it. */
async function readNew(channel: number, mark: number, me: number, signal: AbortSignal) {
  const page = await readPage(channel, { around: mark, limit: 100 }, signal);
  return page.has_newer && !firstNew(page, mark, me) ? readPage(channel, {}, signal) : page;
}

/** Whether it was deleted: it would be among the messages that are loaded, and is not. */
function isGone({ items, has_older, has_newer }: Page, id: number) {
  const message = items.find((one) => one.id === id);
  if (message) return message.deleted_at !== null;
  return (!has_older || id > (items[0]?.id ?? id)) && (!has_newer || id < (items.at(-1)?.id ?? id));
}

/** `?m=<id>`: the message that the address is about. `key` is another one each time that somebody goes there. */
function useWanted() {
  const { search, key } = useLocation(), id = Number(new URLSearchParams(search).get("m"));
  return { id: Number.isSafeInteger(id) && id > 0 ? id : undefined, key };
}

/** One page at a time. With another `load` nobody waits any more for what the old one is loading. */
function useLoad(load: (signal: AbortSignal) => Promise<unknown>) {
  const busy = useRef<AbortController>(undefined), [round, setRound] = useState(0);
  useEffect(() => () => { busy.current?.abort(); busy.current = undefined; }, [load]);
  return useCallback(() => {
    if (busy.current) return;
    const mine = busy.current = new AbortController();
    const done = () => { if (busy.current === mine) { busy.current = undefined; setRound((n) => n + 1); } }; // another function: the list then asks whether it needs more
    // Not before the list has what came, which the cache tells it a moment later: it would ask for one page too many.
    load(mine.signal).then(() => setTimeout(done), () => setTimeout(done, AGAIN));
  }, [load, round]);
}
const later = () => {};

const TOGETHER = 500; // ms: what comes within that is said at once
const READ = 200; // characters of a message: nobody can skip what is read out

export type MessagesHandle = {
  /** Opens the last message of this person, to change it. False when there is none, or it is not loaded. */
  editLast: () => boolean;
  /** Marks all of it read, and goes to the end. */
  readAll: () => void;
};

type Props = {
  ref?: Ref<MessagesHandle>;
  channel: Channel;
  boot: Boot;
  /** What stands above the first message. */
  top: ReactNode;
  /** Something lies over all of it. */
  covered: boolean;
  /** The message that somebody was changing is gone, and this is what they had typed: nothing, if it was as before. */
  onLost: (text: string) => void;
};

/** Another `round` is another run of messages, and another list. It opens `at` a message that somebody was sent to, or at the first new one after their read `mark`, or at the end. `wrote`: they have written here since. */
type View = { round: number; at?: number; mark?: number; wrote: boolean };

/** Until there are some. */
const NONE: Page = { items: [], count: 0, limit: 0, truncated: false, has_older: false, has_newer: false, root: null };

/** The messages of a channel, or why there are none. */
export function Messages(props: Props) {
  const { id, me } = props.channel, qc = useQueryClient(), { id: wanted } = useWanted(), live = !!me, user = props.boot.me.user.id;
  // The read mark that the line "New" stands after. It stays while the mark moves on, so that the line does not move under their eyes.
  const [line, setLine] = useState(me && me.unread_count > 0 ? me.last_read_id : undefined);
  const [view, setView] = useState<View>(wanted === undefined ? { round: 0, mark: line, wrote: false } : { round: 0, at: wanted, wrote: false });
  // Events keep what is cached up to date, but it can end in the middle, after a jump, begin after what is new, or miss some after a `reset`.
  useState(() => {
    const page = qc.getQueryData<Page>(listKey(id));
    if (page && (page.behind || !(wanted !== undefined ? has(page, wanted) : line !== undefined ? firstNew(page, line, user) : !page.has_newer))) qc.removeQueries({ queryKey: listKey(id) });
  });
  // After a `reset` it is read again. Who is not at the end keeps what is loaded, and so their place in it.
  const reading = useRef(false);
  const { data: page, isError, isFetching, refetch } = useQuery({
    queryKey: listKey(id),
    queryFn: ({ signal }) => {
      const loaded = qc.getQueryData<Page>(listKey(id));
      if (!loaded) return view.mark === undefined ? read(id, view.at, signal) : readNew(id, view.mark, user, signal);
      return reading.current || loaded.has_newer ? readRun(id, loaded, signal) : readPage(id, {}, signal);
    },
    staleTime: Infinity,
    refetchOnMount: live || "always",
  });

  // Who writes goes to the end, wherever they were reading. Where the list is missing that is a reason to ask for it again.
  const unsent = useUnsent(id, user), last = Math.max(0, ...unsent.map((one) => one.id)), [written, setWritten] = useState(last);
  if (last > written) {
    setWritten(last);
    setView({ round: view.round, wrote: true });
  }
  const again = () => void refetch();
  useEffect(() => { if (isError) again(); }, [written]);
  // Messages are missing in it, and nobody else asks for them.
  const behind = !!page?.behind && !isFetching;
  useEffect(() => {
    if (!behind) return;
    const timer = setTimeout(again, AGAIN);
    return () => clearTimeout(timer);
  }, [behind]);
  useEffect(() => { if (page) listed(qc, id, page); }, [qc, id, page]);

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

  // Above what I wrote it stays while the list is asked for again, or everything would move with each message.
  const [failed, setFailed] = useState(false);
  if (isError && !failed) setFailed(true);
  const lost = isError || (failed && unsent.length > 0), instead = lost ? <CantLoad as="h2" again={again} loading={!isError} /> : <ConversationSkeleton />, shared = { ...props, unsent, view, setView, line, setLine, written, reading };
  return (
    <div className="relative min-h-0 flex-1">
      {page ? <Shown key="list" {...shared} page={page} />
        : unsent.length > 0 ? <Shown key="none" {...shared} page={NONE} top={instead} middle={lost} again={again} />
        : <div className="h-full overflow-y-auto">{instead}</div>}
    </div>
  );
}

type ShownProps = Props & {
  page: Page;
  unsent: Unsent[];
  view: View;
  setView: Dispatch<SetStateAction<View>>;
  line: number | undefined;
  setLine: (mark: number | undefined) => void;
  /** Another one each time that somebody writes here. */
  written: number;
  /** Whether they are somewhere else than at the end. */
  reading: RefObject<boolean>;
  /** Where the page is missing: asks for it once more. */
  again?: () => void;
  middle?: boolean;
};

function Shown({ ref, channel, boot, top, covered, onLost, page, unsent, view, setView, line, setLine, written, reading, again, middle }: ShownProps) {
  const { id, last_message_id, me: place, archived_at } = channel;
  const qc = useQueryClient(), wanted = useWanted(), today = useToday(), list = useRef<MessageListHandle>(null), me = boot.me.user.id;
  const names = useNames(channel, boot, page.items);
  const users = useMemo(() => new Map(boot.users.map((user) => [user.id, user])), [boot.users]);
  // An edit that was left open is there again, and the list opens at it, unless the address is about another message.
  const [back] = useState(() => {
    const mine = place && archived_at === null && wanted.id === undefined ? page.items.findLast((message) => message.user_id === me && message.deleted_at === null && has(page, message.id) && kept(editKey(message)) !== null) : undefined;
    return mine && { id: mine.id, round: view.round, written };
  });
  const opensAt = view.mark === undefined ? undefined : firstNew(page, view.mark, me)?.id;
  const start = view.at !== undefined && has(page, view.at) ? { id: view.at } : back?.round === view.round ? { id: back.id } : opensAt !== undefined ? { id: opensAt, lead: true } : "end";
  const [{ atEnd, far }, setPlace] = useState<Place>({ atEnd: start === "end", far: false });
  useEffect(() => { reading.current = !atEnd; }, [reading, atEnd]);

  const [lit, setLit] = useState(start === "end" || start.id !== view.at ? undefined : start.id);
  useEffect(() => {
    if (lit === undefined) return;
    const timer = setTimeout(() => setLit(undefined), LIT);
    return () => clearTimeout(timer);
  }, [lit]);
  /** Goes to a message that is not loaded, or to the newest ones. Who has written meanwhile stays with that. */
  const latest = useRef(written);
  const show = useCallback(async (message?: number, signal?: AbortSignal) => {
    const before = latest.current, next = await read(id, message, signal), at = message !== undefined && has(next, message) ? message : undefined;
    if (at !== undefined && latest.current !== before) return;
    // Another list comes, and a message or a button in this one would take the focus along.
    if (box.current?.nextElementSibling?.contains(document.activeElement)) box.current.closest("main")?.focus();
    qc.setQueryData<Page>(listKey(id), next);
    setView(({ round }) => ({ round: round + 1, ...(at !== undefined && { at }), wrote: false }));
    setLit(at);
  }, [qc, id, setView]);
  const jump = (message?: number) => void show(message).catch((error) => toast(words(error), { kind: "error" }));

  // Not again on the way back from a pane, which has an address of its own.
  const been = useRef(wanted.key);
  const go = useEffectEvent((message: number) => { if (list.current?.jumpTo(message)) setLit(message); else jump(message); });
  useEffect(() => {
    if (wanted.id === undefined || been.current === wanted.key) return;
    been.current = wanted.key;
    go(wanted.id);
  }, [wanted.id, wanted.key]);

  const older = useLoad(useCallback((signal) => loadOlder(qc, id, signal), [qc, id]));
  // Who has written where newer ones are missing goes to the newest, and not page after page up to them. At once, and after a failure whenever they are at the end.
  const toNewest = view.wrote && page.has_newer;
  const newer = useLoad(useCallback((signal) => (toNewest ? show(undefined, signal) : loadNewer(qc, id, signal)), [toNewest, show, qc, id]));
  useEffect(() => { if (toNewest) newer(); }, [toNewest, written]);
  // And who writes sees it.
  const elsewhere = view.at !== undefined || view.mark !== undefined;
  useLayoutEffect(() => {
    latest.current = written;
    if (!elsewhere && back?.written !== written) list.current?.toEnd();
  }, [written, toNewest]);

  // My own that the server has not said yes to stand last. Among old ones, with others missing in between, they show once I write there, and so does what has got through meanwhile.
  const mine = useMemo<(Of | Unsent)[]>(() => {
    if (page.has_newer && elsewhere) return [];
    const beyond = (page.beyond ?? []).filter(({ user_id }) => user_id === me), there = new Set([...page.items, ...beyond].map(({ nonce }) => nonce));
    const rest = unsent.filter(({ nonce }) => !there.has(nonce)), sent = [...rest.filter(({ failed }) => failed === undefined), ...beyond];
    return [...sent, ...inOrder(rest.filter(({ failed }) => failed !== undefined), [...page.items, ...sent].at(-1)?.created_at ?? 0)];
  }, [page, unsent, elsewhere, me]);
  const messages = useMemo<(Of | Unsent)[]>(() => [...page.items, ...mine], [page.items, mine]);

  const end = () => { if (page.has_newer) jump(); else list.current?.toEnd(); };

  // One at a time.
  const [editing, setEditing] = useState<{ id: number; keyed: boolean; reopened?: boolean } | undefined>(back && { id: back.id, keyed: false, reopened: true }), stop = () => setEditing(undefined);
  const [asks, setAsks] = useState<{ message: Of; open: boolean }>();
  const edit = useCallback<Act>(({ id }, keyed) => setEditing({ id, keyed }), []);
  const open = !!place && archived_at === null, admin = isAdmin(boot), box = useRef<HTMLDivElement>(null);
  // The same one for as long as they are here, or each message would be drawn again with every address.
  const navigate = useNavigate(), pane = usePaneLink(`/c/${id}`, "u"), opens = useRef<(user: number) => void>(undefined);
  useEffect(() => { opens.current = (user) => navigate(`${pane.to}/${user}`, pane); });
  const who = useCallback((user: number) => opens.current?.(user), []);
  const reacting = useMemo((): Reacting => ({ me, people: users, onReact: (message, emoji, on) => void react(qc, message, emoji, me, on), onPerson: who }), [qc, me, users, who]);
  // Read is what has been on the screen of somebody who is there, up to the newest message. It can be a reply, or deleted.
  const present = usePresent(), last = last_message_id ?? 0, readTo = useRef(0), sees = present && !covered && !again && atEnd && !page.has_newer && !page.behind;
  const markAll = () => {
    readTo.current = last;
    if (place && place.last_read_id < last) markRead(qc, id, last);
  };
  useEffect(() => { if (sees) markAll(); }, [sees, last, place?.last_read_id]);
  // What comes in while nobody is there has the line above it when they are back.
  const mark = Math.max(place?.last_read_id ?? 0, readTo.current);
  useEffect(() => { if (!present && place && firstNew(page, mark, me)) setLine(mark); }, [present, !place, page, mark, me]);
  const first = line === undefined ? undefined : firstNew(page, line, me)?.id;
  // All that was new has been deleted: what comes next is not below a line.
  useEffect(() => { if (line !== undefined && !again && nothingNew(page, line, me)) setLine(undefined); }, [line, again, page, me]);

  useImperativeHandle(ref, () => ({
    readAll: () => {
      if (!again) markAll();
      end();
    },
    editLast: () => {
      // Not the one before a message that is still on its way, and not an old one while the newest are not loaded.
      const last = open && !page.has_newer && !unsent.some(({ failed }) => failed === false) ? page.items.findLast((message) => message.user_id === me && message.deleted_at === null) : undefined;
      if (!last) return false;
      setEditing({ id: last.id, keyed: false });
      list.current?.goTo(last.id);
      return true;
    },
  }));
  // Once the question is answered a message has the focus again when a key asked: this one, or its neighbour when it is gone. The event can take it away before the answer comes.
  const around = useRef<(Element | null | undefined)[]>([]), next = useRef<HTMLElement>(null);
  const ask = useCallback<Act>((message, keyed) => {
    const row = box.current!.parentElement!.querySelector(`[data-message="${message.id}"]`)?.closest("[data-index]");
    around.current = keyed ? [row, row?.nextElementSibling, row?.previousElementSibling] : [];
    setAsks({ message, open: true });
  }, []);
  const answered = (gone: boolean) => {
    const near = around.current.slice(gone ? 1 : 0).find((row) => row?.isConnected);
    next.current = !gone && editing ? null : near?.querySelector("article") ?? front(box.current!.closest("main"));
    if (gone) stop();
    if (gone && asks) keep(editKey(asks.message), "");
    setAsks((asks) => asks && { ...asks, open: false });
  };

  // Somebody else deleted what I am changing, or I did on another device. My own question about it is answered first.
  const lost = editing !== undefined && !asks?.open && isGone(page, editing.id);
  const rescue = useEffectEvent(() => {
    const key = editKey({ channel_id: id, id: editing!.id }), text = kept(key) ?? "";
    keep(key, "");
    stop();
    toast("That message is gone.");
    onLost(text);
  });
  useEffect(() => { if (lost) rescue(); }, [lost]);

  // What came in while the end was not on the screen. Who opens at the line has not been there yet: then it is all that is unread.
  const newest = (page.beyond?.at(-1) ?? page.items.at(-1))?.id ?? 0;
  const [seen, setSeen] = useState(line === undefined ? Math.max(newest, last) : undefined);
  useEffect(() => { if (atEnd && !page.has_newer) setSeen(newest); }, [atEnd, page.has_newer, newest]);
  const since = useMemo(() => [...page.items, ...(page.beyond ?? [])].filter((message) => message.id > (seen ?? 0) && message.user_id !== me).length, [page, seen, me]);
  const fresh = seen === undefined ? (place?.unread_count ?? 0) : since;

  // Who hears the page is told what others write here, and not what was there before.
  const [told, setTold] = useState(() => Math.max(newest, last)), untold = newest > told;
  const tell = useEffectEvent(() => {
    const news = [...page.items, ...(page.beyond ?? [])].filter((message) => message.id > told && message.user_id !== me && message.deleted_at === null);
    setTold(newest);
    if (news.length > 2) say(`${count(news.length)} new messages`);
    else for (const { user_id, text } of news) say(`${users.get(user_id)?.name ?? "Somebody"}: ${text.length > READ ? `${text.slice(0, READ)}…` : text}`);
  });
  // The first one starts the wait, and those after it do not start it again: else nothing is said for as long as they keep coming.
  useEffect(() => {
    if (!untold) return;
    const timer = setTimeout(() => tell(), TOGETHER);
    return () => clearTimeout(timer);
  }, [untold, told]);

  return (
    <NamesContext value={names}>
      <div ref={box} hidden />
      <MessageList
        key={view.round}
        ref={list}
        label={channel.kind === "dm" ? `Messages with ${nameOf(channel, boot)}` : `Messages in ${nameOf(channel, boot)}`}
        messages={messages}
        top={top}
        middle={middle}
        start={start}
        hasOlder={page.has_older}
        loadOlder={older}
        held={editing?.id}
        hasNewer={page.has_newer}
        loadNewer={toNewest && !atEnd ? later : newer}
        onPlace={setPlace}
        row={(message, before, tab) => {
          const starts = !before || !sameDay(message.created_at, before.created_at), unread = message.id === first;
          return <>
            {(starts || unread) && <DayLine day={starts ? day(message.created_at, today) : undefined} unread={unread} />}
            <Message
              message={message}
              author={users.get(message.user_id) ?? { id: message.user_id, name: "Somebody" }}
              joined={!unread && joins(message, before)}
              stop={tab}
              lit={message.id === lit}
              sending={"failed" in message && !message.failed}
              live={!("failed" in message)}
              mine={message.user_id === me}
              forYou={message.mentions.includes(me)}
              onAuthor={users.has(message.user_id) ? who : undefined}
              reacting={"failed" in message ? undefined : reacting}
              writes={open}
              onEdit={open && message.user_id === me ? edit : undefined}
              onDelete={admin || message.user_id === me ? ask : undefined}
              editor={editing?.id === message.id && open && <Editor key={message.id} message={message} channel={channel} boot={boot} keyed={editing.keyed} reopened={editing.reopened} onDone={stop} onEmpty={() => ask(message, false)} />}
            >
              {"failed" in message && message.failed && <NotSent message={message} again={again} />}
            </Message>
          </>;
        }}
      />
      {asks && <DeleteMessage key={asks.message.id} message={asks.message} open={asks.open} back={() => next.current} onClose={answered} />}
      {((page.has_newer && !(mine.length > 0 && atEnd)) || far || (fresh > 0 && !atEnd)) && (
        <div className="pointer-events-none absolute inset-x-0 bottom-4 flex justify-center">
          <Button
            icon="arrow-down"
            className="pointer-events-auto rounded-full shadow-sm"
            onClick={(event) => { event.currentTarget.closest("main")?.focus(); end(); }}
          >
            {fresh > 0 ? `${count(fresh)} new ${fresh === 1 ? "message" : "messages"}` : "Jump to latest"}
          </Button>
        </div>
      )}
    </NamesContext>
  );
}

/** Below a message that did not get through. */
export function NotSent({ message: { nonce }, again }: { message: Unsent; again: (() => void) | undefined }) {
  const qc = useQueryClient();
  const press = (run: (nonce: string) => void) => (event: MouseEvent) => {
    focusPage(event.currentTarget.closest("main")); // the button goes, and the focus would go with it
    run(nonce!);
  };
  return (
    <div className="flex items-center gap-2 pt-1 pb-0.5 text-sm">
      <p className="text-destructive">Not sent.</p>
      <Button size="sm" onClick={press((nonce) => { sendAgain(qc, nonce); again?.(); })}>Try again</Button>
      <Button size="sm" variant="ghost" onClick={press((nonce) => drop(qc, [nonce]))}>Delete</Button>
    </div>
  );
}

const FAILED = "Can’t load these messages";
/** In place of the messages. `h1` where the page has no other title. */
export const CantLoad = ({ as, again, loading = false }: { as: "h1" | "h2"; again: () => void; loading?: boolean }) => (
  // A group: a message below it that was not sent has a button of the same name.
  <div role="group" aria-label={FAILED} className="h-full">
    <EmptyState
      as={as}
      icon="warning"
      title={FAILED}
      text="Check your connection and try again."
      action={<Button loading={loading} onClick={(event) => { event.currentTarget.closest("main")?.focus(); again(); }}>Try again</Button>}
    />
  </div>
);
