import { useQuery, useQueryClient } from "@tanstack/react-query";
import { type Dispatch, type MouseEvent, type ReactNode, type Ref, type RefObject, type SetStateAction, useCallback, useEffect, useEffectEvent, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useLocation, useMatch, useNavigate } from "react-router";
import { ApiError } from "@/api/client";
import { sorry, whyNone } from "@/api/failed";
import type { Boot } from "@/api/events";
import { listKey, loadNewer, loadOlder, lookAgain, type Message as Of, type Page, readPage, readRun } from "@/api/messages";
import { react } from "@/api/reactions";
import { firstNew, markRead, nothingNew } from "@/api/read";
import { drop, inOrder, listed, sendAgain, type Unsent, useUnsent, useWritten } from "@/api/unsent";
import { isAdmin } from "@/app/boot";
import { hasBar, useConnection } from "@/app/connection";
import { useImageViewer } from "@/app/later";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { RequestNumber } from "@/components/ui/request-number";
import { toast } from "@/components/ui/toast";
import { replies, ThreadLine } from "@/features/thread/ThreadLine";
import { ThreadSkeleton } from "@/features/thread/ThreadSkeleton";
import { type File, inWords } from "@/lib/files";
import { focusPage, front, pageOf } from "@/lib/focus";
import { count, day, sameDay } from "@/lib/format";
import { keep, kept } from "@/lib/kept";
import { NamesContext } from "@/lib/mentions";
import { usePaneLink } from "@/lib/pane";
import { usePresent } from "@/lib/present";
import { say } from "@/lib/say";
import { isLeft } from "@/lib/slide";
import { useToday } from "@/lib/today";
import { cn } from "@/lib/utils";
import { type Channel, nameOf, takesText } from "./channels";
import { ConversationSkeleton } from "./ConversationSkeleton";
import { DayLine } from "./DayLine";
import { DeleteFile } from "./DeleteFile";
import { DeleteMessage } from "./DeleteMessage";
import { Editor, editKey } from "./Editor";
import type { Filing } from "./Files";
import { type Act, joins, Message } from "./Message";
import { MessageList, type MessageListHandle, type Place } from "./MessageList";
import { useNames } from "./names";
import type { Reacting } from "./Reactions";

const LIT = 1600; // ms
const AGAIN = 3000; // ms until a page that did not come is asked for once more

/** Whether the list can show it. The first one waits for those before it (MessageList). */
const has = (page: Page, id: number) => (page.root?.id === id && !page.has_older) || page.items.findIndex((message) => message.id === id) >= (page.has_older ? 1 : 0);

/** The messages around one, or the newest ones when it is gone. Without one: the newest ones. `quiet`: somebody else says that it is gone. */
async function read(channel: number, thread: number | undefined, id: number | undefined, quiet: boolean, signal?: AbortSignal) {
  if (id !== undefined) {
    const page = await readPage(channel, { thread_id: thread, around: id }, signal);
    if (has(page, id)) return page;
    if (!quiet) toast("That message is gone.");
  }
  return readPage(channel, { thread_id: thread }, signal);
}

/** The messages around a read mark, or the newest ones when nothing new is near it. So many that those after it fill a screen: only then it shows whether they all fit on it. */
async function readNew(channel: number, mark: number, me: number, signal: AbortSignal) {
  const page = await readPage(channel, { around: mark, limit: 100 }, signal);
  return page.has_newer && !firstNew(page, mark, me) ? readPage(channel, {}, signal) : page;
}

/** Whether it was deleted: it would be among the messages that are loaded, and is not. */
function isGone({ items, root, has_older, has_newer }: Page, id: number) {
  const message = root?.id === id ? root : items.find((one) => one.id === id);
  if (message) return message.deleted_at !== null;
  return (!has_older || id > (items[0]?.id ?? id)) && (!has_newer || id < (items.at(-1)?.id ?? id));
}

/** The number in an address, when it can be the id of a message. */
export const idIn = (text: string | null | undefined) => { const id = Number(text); return Number.isSafeInteger(id) && id > 0 ? id : undefined; };

/** `?m=<id>`: the message that the address is about. Of a reply in a thread the channel has only the root. `key` is another one each time that somebody goes there. `quiet`: that root can be a reply until the thread knows better, and when it is gone the thread says so. */
function useWanted(thread: number | undefined) {
  const { search, key } = useLocation(), root = useMatch("/c/:channel/t/:root")?.params.root, id = idIn(new URLSearchParams(search).get("m"));
  const quiet = id !== undefined && thread === undefined && root !== undefined;
  return { id: quiet ? idIn(root) : id, key, quiet };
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
  /** Gives the focus to a message when it is on the page, and moves nothing. */
  focusOn: (id: number) => boolean;
};

type Props = {
  ref?: Ref<MessagesHandle>;
  channel: Channel;
  boot: Boot;
  /** What stands above the first message. */
  top?: ReactNode;
  /** Something lies over all of it. */
  covered?: boolean;
  /** The message that somebody was changing is gone, and this is what they had typed: nothing, if it was as before. */
  onLost: (text: string) => void;
  /** Only this message and its replies: a thread. */
  thread?: number;
  /** The thread hangs on another message than `thread`, or on none. */
  onRoot?: (root: number | undefined) => void;
  /** Opens the thread of a message. */
  onThread?: (root: number) => void;
  /** The threads with replies for this person that they have not seen. */
  news?: number[];
};

/** Another `round` is another run of messages, and another list. It opens `at` a message that somebody was sent to, or at the first new one after their read `mark`, or at the end. `takes`: the newest message gets the focus. `wrote`: they have written here since. */
type View = { round: number; at?: number; mark?: number; takes?: boolean; wrote: boolean };

/** Until there are some. */
const NOTHING: number[] = [];
const NONE: Page = { items: [], count: 0, limit: 0, has_older: false, has_newer: false, root: null };

/** The messages of a channel or of a thread, or why there are none. */
export function Messages(props: Props) {
  const { thread, onRoot, onThread, news = NOTHING } = props, { id, me } = props.channel, qc = useQueryClient(), { id: wanted, quiet } = useWanted(thread), queryKey = listKey(id, thread), live = !!me, user = props.boot.me.user.id;
  // The read mark that the line "New" stands after. It stays while the mark moves on, so that the line does not move under their eyes.
  const [line, setLine] = useState(thread === undefined && me && me.unread_count > 0 ? me.last_read_id : undefined);
  const [view, setView] = useState<View>(wanted === undefined ? { round: 0, mark: line, wrote: false } : { round: 0, at: wanted, wrote: false });
  // Events keep what is cached up to date, but it can end in the middle, after a jump, begin after what is new, or miss some after a `reset`.
  useState(() => {
    const page = qc.getQueryData<Page>(queryKey);
    if (page && (page.behind || !(wanted !== undefined ? has(page, wanted) : line !== undefined ? firstNew(page, line, user) : !page.has_newer))) qc.removeQueries({ queryKey, exact: true });
  });
  // After a `reset` it is read again. Who is not at the end keeps what is loaded, and so their place in it.
  const reading = useRef(false);
  const { data: page, error, isError, isFetching, refetch } = useQuery({
    queryKey,
    queryFn: ({ signal }) => {
      const loaded = qc.getQueryData<Page>(queryKey);
      if (!loaded) return view.mark === undefined ? read(id, thread, view.at, quiet, signal) : readNew(id, view.mark, user, signal);
      return reading.current || loaded.has_newer ? readRun(id, loaded, signal) : readPage(id, { thread_id: thread }, signal);
    },
    staleTime: Infinity,
    refetchOnMount: live || "always",
  });

  // Who writes goes to the end, wherever they were reading. Where the list is missing that is a reason to ask for it again.
  const unsent = useUnsent(id, user, thread), last = useWritten(id, thread), [written, setWritten] = useState(last);
  if (last > written) {
    setWritten(last);
    setView({ round: view.round, wrote: true });
  }
  // An address can name a reply, or a message that is gone. And one that is here can go: a deleted one without replies.
  const root = page?.root, hangsOn = (error instanceof ApiError && error.code === "not_found") || (root && root.deleted_at !== null && root.reply_count === 0) ? undefined : root ? root.id : thread;
  useEffect(() => { if (hangsOn !== thread) onRoot?.(hangsOn); }, [thread, hangsOn]);
  // A message that is not there any more goes out of the address, or each reload and each way back would say so again.
  const navigate = useNavigate(), { pathname, state } = useLocation(), off = !!page && wanted !== undefined && !quiet && !has(page, wanted) && isGone(page, wanted);
  useEffect(() => { if (off) navigate(pathname, { replace: true, state }); }, [off]);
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
    const back = () => { if (!document.hidden) lookAgain(qc, id, thread); };
    window.addEventListener("focus", back);
    document.addEventListener("visibilitychange", back);
    return () => {
      window.removeEventListener("focus", back);
      document.removeEventListener("visibilitychange", back);
    };
  }, [live, qc, id, thread]);

  // Above what I wrote it stays while the list is asked for again, or everything would move with each message.
  // And it still says why: until the answer is there, that is all that is known.
  const [failed, setFailed] = useState<Error | null>(null);
  if (error && error !== failed) setFailed(error);
  const lost = isError || (failed !== null && unsent.length > 0), instead = lost ? <CantLoad as="h2" what={thread === undefined ? undefined : "this thread"} why={error ?? failed} again={again} loading={!isError} /> : thread === undefined ? <ConversationSkeleton /> : <ThreadSkeleton />, shared = { ...props, unsent, view, setView, line, setLine, written, reading };
  return (
    <div className="relative min-h-0 flex-1">
      {page ? <Shown key="list" {...shared} page={page} />
        : unsent.length > 0 ? <Shown key="none" {...shared} page={NONE} top={instead} middle={lost} again={again} />
        : <div className="h-full overflow-y-auto">{instead}</div>}
      {onThread && news.length > 0 && <News count={news.length} onOpen={() => onThread(news[0]!)} />}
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

function Shown({ ref, channel, boot, top, covered = false, thread, onThread, onLost, news = NOTHING, page, unsent, view, setView, line, setLine, written, reading, again, middle }: ShownProps) {
  const { id, last_message_id, me: place, archived_at } = channel;
  const qc = useQueryClient(), wanted = useWanted(thread), today = useToday(), barred = hasBar(useConnection()) && thread === undefined && !middle, list = useRef<MessageListHandle>(null), me = boot.me.user.id;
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
  const latest = useRef(written), pill = useRef<HTMLButtonElement>(null), onPill = () => pill.current !== null && pill.current === document.activeElement;
  const show = useCallback(async (message?: number, signal?: AbortSignal, quiet = false) => {
    const before = latest.current, next = await read(id, thread, message, quiet, signal), at = message !== undefined && has(next, message) ? message : undefined;
    if (at !== undefined && latest.current !== before) return;
    // Another list comes, and a message or a button in this one would take the focus along. The way to the newest ones leads the focus there too.
    const inside = box.current?.nextElementSibling?.contains(document.activeElement), takes = message === undefined && (inside || onPill());
    if (inside) pageOf(box.current)?.focus();
    qc.setQueryData<Page>(listKey(id, thread), next);
    setView(({ round }) => ({ round: round + 1, ...(at !== undefined && { at }), takes, wrote: false }));
    setLit(at);
  }, [qc, id, thread, setView]);
  const jump = (message?: number, quiet?: boolean) => void show(message, undefined, quiet).catch((error) => sorry(error));

  // Not again on the way back from a pane, which has an address of its own.
  const been = useRef(wanted.key);
  const go = useEffectEvent((message: number) => { if (list.current?.jumpTo(message)) setLit(message); else jump(message, wanted.quiet); });
  useEffect(() => {
    if (wanted.id === undefined || been.current === wanted.key) return;
    been.current = wanted.key;
    go(wanted.id);
  }, [wanted.id, wanted.key]);

  const older = useLoad(useCallback((signal) => loadOlder(qc, id, signal, thread), [qc, id, thread]));
  // Who has written where newer ones are missing goes to the newest, and not page after page up to them. At once, and after a failure whenever they are at the end.
  const toNewest = view.wrote && page.has_newer;
  const newer = useLoad(useCallback((signal) => (toNewest ? show(undefined, signal) : loadNewer(qc, id, signal, thread)), [toNewest, show, qc, id, thread]));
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
  // The message that a thread hangs on stands above its first reply.
  const root = page.has_older ? null : page.root;
  const messages = useMemo<(Of | Unsent)[]>(() => [...(root ? [root] : []), ...page.items, ...mine], [root, page.items, mine]);
  const names = useNames(channel, boot, messages);
  // What the server has counted can be behind what stands here.
  const told = page.has_newer ? (root?.reply_count ?? 0) : page.items.length + mine.filter((message) => !("failed" in message && message.failed)).length;

  const end = () => { if (page.has_newer) jump(); else list.current?.toEnd(); };

  // One at a time.
  const [editing, setEditing] = useState<{ id: number; keyed: boolean; reopened?: boolean } | undefined>(back && { id: back.id, keyed: false, reopened: true }), stop = () => setEditing(undefined);
  const [asks, setAsks] = useState<{ message: Of; file?: File; from?: Element; open: boolean }>();
  const edit = useCallback<Act>(({ id }, keyed) => setEditing({ id, keyed }), []);
  const writes = !!place && archived_at === null, answers = takesText(channel, boot), admin = isAdmin(boot), box = useRef<HTMLDivElement>(null);
  // The same ones for as long as they are here, or each message would be drawn again with every address.
  const navigate = useNavigate(), pane = usePaneLink(`/c/${id}`, "u"), opens = useRef<{ person: (user: number) => void; thread: ((root: number) => void) | undefined }>(undefined);
  useEffect(() => { opens.current = { person: (user) => navigate(`${pane.to}/${user}`, pane), thread: onThread }; });
  const who = useCallback((user: number) => opens.current?.person(user), []), open = useCallback<Act>(({ id }) => opens.current?.thread?.(id), []);
  const reacting = useMemo((): Reacting => ({ me, people: users, onReact: (message, emoji, on) => void react(qc, message, emoji, me, on), onPerson: who }), [qc, me, users, who]);
  // Read is what has been on the screen of somebody who is there, up to the newest message. It can be a reply, or deleted.
  const present = usePresent(), last = last_message_id ?? 0, readTo = useRef(0), sees = present && !covered && !again && atEnd && !page.has_newer && !page.behind;
  const markAll = () => {
    readTo.current = last;
    if (place && place.last_read_id < last) markRead(qc, id, last);
  };
  // In a thread that is so when nothing else is unread in the channel: then the newest message is one of these.
  const onlyThis = thread === undefined || (!!place && place.unread_count === 0 && place.unread_thread_ids.length > 0 && place.unread_thread_ids.every((one) => one === thread));
  useEffect(() => { if (sees && onlyThis && !isLeft()) markAll(); }, [sees, onlyThis, last, place?.last_read_id]);
  // What comes in while nobody is there has the line above it when they are back.
  // Before the browser draws it: later the list would draw the line while it measures the message, which then grows once more in that frame.
  const mark = Math.max(place?.last_read_id ?? 0, readTo.current);
  useLayoutEffect(() => { if (thread === undefined && !present && place && firstNew(page, mark, me)) setLine(mark); }, [thread, present, !place, page, mark, me]);
  const first = line === undefined ? undefined : firstNew(page, line, me)?.id;
  // All that was new has been deleted: what comes next is not below a line.
  useLayoutEffect(() => { if (line !== undefined && !again && nothingNew(page, line, me)) setLine(undefined); }, [line, again, page, me]);

  useImperativeHandle(ref, () => ({
    readAll: () => {
      if (!again) markAll();
      if (page.has_newer) jump(); else list.current?.toNewest(onPill());
    },
    focusOn: (id) => {
      const message = rowOf(id)?.querySelector("article");
      message?.focus({ preventScroll: true });
      return !!message;
    },
    editLast: () => {
      // Not the one before a message that is still on its way, and not an old one while the newest are not loaded.
      const last = writes && !page.has_newer && !unsent.some(({ failed }) => failed === false) ? page.items.findLast((message) => message.user_id === me && message.deleted_at === null) : undefined;
      if (!last) return false;
      setEditing({ id: last.id, keyed: false });
      list.current?.goTo(last.id);
      return true;
    },
  }));
  // Once the question is answered a message has the focus again when a key asked: this one, or its neighbour when it is gone. The event can take it away before the answer comes.
  const rowOf = (id: number) => box.current!.parentElement!.querySelector(`[data-message="${id}"]`)?.closest("[data-index]");
  const around = useRef<(Element | null | undefined)[]>([]), next = useRef<HTMLElement>(null);
  const standAt = useCallback(({ id }: Of, keyed: boolean) => {
    const row = rowOf(id);
    around.current = keyed ? [row, row?.nextElementSibling, row?.previousElementSibling] : [];
  }, []);
  const near = (rows = around.current) => rows.find((row) => row?.isConnected)?.querySelector("article") ?? front(pageOf(box.current));
  const askFor = useCallback((message: Of, keyed: boolean, file?: File) => {
    standAt(message, keyed);
    setAsks({ message, file, open: true });
  }, [standAt]);
  const ask = useCallback<Act>((message, keyed) => askFor(message, keyed), [askFor]);
  /** `gone`: the message is, also when it was for its last file. */
  const answered = (gone: boolean) => {
    next.current = !gone && editing ? null : near(around.current.slice(gone ? 1 : 0));
    if (gone) stop();
    if (gone && asks) keep(editKey(asks.message), "");
    setAsks((asks) => asks && { ...asks, open: false });
  };

  // One from the bin of the viewer stands on top of it, and gives the focus back to the bin, if that is still there.
  const question = asks && (asks.file
    ? <DeleteFile key={`file ${asks.file.id}`} message={asks.message} file={asks.file} open={asks.open} back={() => (asks.from ? asks.from.isConnected && asks.from : next.current)} onClose={answered} />
    : <DeleteMessage key={asks.message.id} message={asks.message} open={asks.open} back={() => next.current} onClose={answered} />);
  // The message as it is now: a picture can go while somebody looks at it.
  const [viewed, setViewed] = useState<{ message: number; file: number }>(), looked = viewed && messages.find(({ id }) => id === viewed.message);
  const viewer = useImageViewer({
    message: looked,
    file: viewed?.file,
    author: users.get(looked?.user_id ?? 0)?.name ?? "Somebody",
    onFile: (file: number) => setViewed((viewed) => viewed && { ...viewed, file }),
    onDelete: looked && !("failed" in looked) && (admin || looked.user_id === me) ? (file: File, from: Element) => setAsks({ message: looked, file, from, open: true }) : undefined,
    question: asks?.from && question,
    asks: !!asks?.from && asks.open,
    back: near,
  });
  const views = useRef(viewer.ask);
  useEffect(() => { views.current = viewer.ask; });
  // The page keeps them, or a film or a sound would stop when one scrolls away from it.
  const [playing, setPlaying] = useState<{ message: number; file: number }[]>([]);
  const filing = useMemo((): Filing => ({
    me, admin,
    onPlays: ({ id }, file, plays) => setPlaying((all) => [...all.filter((one) => one.file !== file.id), ...(plays ? [{ message: id, file: file.id }] : [])]),
    onOpen: (message, file, from, keyed) => {
      setViewed({ message: message.id, file: file.id });
      standAt(message, keyed);
      views.current({ currentTarget: keyed ? from : front(pageOf(from)) }); // who used the mouse goes on writing
    },
    onDelete: (message, file, keyed) => askFor(message, keyed, file),
  }), [me, admin, askFor, standAt]);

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
  const [heard, setHeard] = useState(() => Math.max(newest, last)), untold = newest > heard;
  const tell = useEffectEvent(() => {
    const news = [...page.items, ...(page.beyond ?? [])].filter((message) => message.id > heard && message.user_id !== me && message.deleted_at === null);
    setHeard(newest);
    if (news.length > 2) say(`${count(news.length)} new messages`);
    else for (const message of news) {
      const text = inWords(message);
      say(`${users.get(message.user_id)?.name ?? "Somebody"}: ${text.length > READ ? `${text.slice(0, READ)}…` : text}`);
    }
  });
  // The first one starts the wait, and those after it do not start it again: else nothing is said for as long as they keep coming.
  useEffect(() => {
    if (!untold) return;
    const timer = setTimeout(() => tell(), TOGETHER);
    return () => clearTimeout(timer);
  }, [untold, heard]);

  return (
    <NamesContext value={names}>
      <div ref={box} hidden />
      <MessageList
        key={view.round}
        ref={list}
        label={thread !== undefined ? "Replies" : `Messages ${channel.kind === "dm" ? "with" : "in"} ${nameOf(channel, boot)}`}
        messages={messages}
        top={top ?? <div className="h-4.5" />} // room for the toolbar of the first message
        middle={middle}
        fromTop={thread !== undefined}
        barred={barred}
        typed={answers && thread === undefined}
        start={start}
        takes={view.takes}
        hasOlder={page.has_older}
        loadOlder={older}
        held={[...(editing ? [editing.id] : []), ...playing.map(({ message }) => message)]}
        hasNewer={page.has_newer}
        loadNewer={toNewest && !atEnd ? later : newer}
        onPlace={setPlace}
        row={(message, before, tab) => {
          // In a thread the times say which day it is.
          const starts = thread === undefined && (!before || !sameDay(message.created_at, before.created_at)), unread = message.id === first;
          return <>
            {(starts || unread) && <DayLine day={starts ? day(message.created_at, today) : undefined} unread={unread} />}
            <Message
              message={message}
              author={users.get(message.user_id) ?? { id: message.user_id, name: "Somebody" }}
              joined={!unread && before !== root && joins(message, before)}
              stop={tab}
              lit={message.id === lit}
              sending={"failed" in message && !message.failed}
              live={!("failed" in message)}
              mine={message.user_id === me}
              forYou={message.named_user_ids.includes(me)}
              today={thread === undefined ? undefined : today}
              onAuthor={users.has(message.user_id) ? who : undefined}
              reacting={"failed" in message ? undefined : reacting}
              filing={filing}
              writes={writes}
              onThread={onThread && (answers || message.reply_count > 0) ? open : undefined}
              onEdit={writes && message.user_id === me ? edit : undefined}
              onDelete={admin || message.user_id === me ? ask : undefined}
              editor={editing?.id === message.id && writes && <Editor key={message.id} message={message} channel={channel} boot={boot} keyed={editing.keyed} reopened={editing.reopened} onDone={stop} onEmpty={() => ask(message, false)} />}
            >
              {/* One child: two would be a new list each time, and every message would be drawn again with each new one. No message has both. */}
              {"failed" in message && message.failed ? <NotSent message={message} again={again} /> : onThread && message.reply_count > 0 && (
                <ThreadLine
                  root={message}
                  users={message.reply_user_ids.map((id) => users.get(id) ?? { id, name: "Somebody" })}
                  today={today}
                  news={news.includes(message.id)}
                  onOpen={() => onThread(message.id)}
                />
              )}
            </Message>
            {message.id === root?.id && <DayLine day={told > 0 ? replies(told) : "No replies yet"} />}
          </>;
        }}
      />
      {!asks?.from && question}
      {viewer.dialog}
      {((page.has_newer && !(mine.length > 0 && atEnd)) || far || (fresh > 0 && !atEnd)) && (
        <div className="pointer-events-none absolute inset-x-0 bottom-4 flex justify-center max-sm:bottom-8">{/* on a phone above the line of who is typing */}
          <Button
            ref={pill}
            icon="arrow-down"
            className="pointer-events-auto rounded-full shadow-sm"
            onClick={(event) => { focusPage(pageOf(event.currentTarget)); end(); }}
          >
            {fresh > 0 ? `${count(fresh)} new ${fresh === 1 ? "message" : "messages"}` : "Jump to latest"}
          </Button>
        </div>
      )}
    </NamesContext>
  );
}

/** At the top of the list: the way to the threads with something new for you, one after the other. */
function News({ count, onOpen }: { count: number; onOpen: () => void }) {
  return (
    <div className={cn("pointer-events-none absolute inset-x-0 z-5 flex justify-center", hasBar(useConnection()) ? "top-12" : "top-3")}>
      <Button icon="comment" onClick={onOpen} className="pointer-events-auto rounded-full shadow-sm">New replies in {count === 1 ? "a thread" : `${count} threads`}</Button>
    </div>
  );
}

/** Below a message that did not get through. */
export function NotSent({ message: { nonce, request }, again }: { message: Unsent; again: (() => void) | undefined }) {
  const qc = useQueryClient();
  const press = (run: (nonce: string) => void) => (event: MouseEvent) => {
    focusPage(pageOf(event.currentTarget)); // the button goes, and the focus would go with it
    run(nonce!);
  };
  return (
    <div className="pt-1 pb-0.5 text-sm">
      <div className="flex items-center gap-2">
        <p className="mr-1 whitespace-nowrap text-destructive">Not sent.</p>
        <Button size="sm" variant={again && "ghost" /* the one that loads the list leads */} onClick={press((nonce) => { sendAgain(qc, nonce); again?.(); })}>Try again</Button>
        <Button size="sm" variant="ghost" className="-ml-1 max-sm:-ml-2" onClick={press((nonce) => drop(qc, [nonce]))}>Delete</Button>
      </div>
      {/* On a phone a finger that is meant for the number must not meet the buttons, and it stays away from the next message. */}
      {request && <div className="max-sm:pt-3 max-sm:pb-2"><RequestNumber number={request} /></div>}
    </div>
  );
}

/** In place of the messages. `h1` where the page has no other title. */
export const CantLoad = ({ as, what = "these messages", why, again, loading = false }: { as: "h1" | "h2"; what?: string; why: unknown; again: () => void; loading?: boolean }) => (
  // A group: a message below it that was not sent has a button of the same name.
  <div role="group" aria-label={`Can’t load ${what}`} className="h-full">
    <EmptyState
      as={as}
      icon="warning"
      title={`Can’t load ${what}`}
      text={whyNone(why)}
      action={<Button loading={loading} onClick={(event) => { pageOf(event.currentTarget)?.focus(); again(); }}>Try again</Button>}
    />
  </div>
);
