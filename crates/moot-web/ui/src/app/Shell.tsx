import { type MouseEvent, type Ref, useEffect, useEffectEvent, useImperativeHandle, useRef, useState } from "react";
import { Navigate, Outlet, useLocation, useMatch, useNavigate, useNavigationType, useOutletContext } from "react-router";
import { SkipLink } from "@/components/ui/skip-link";
import { Toasts } from "@/components/ui/toast";
import { useChannelForm } from "@/features/channels/ChannelForm";
import { ConversationFrame } from "@/features/conversation/ConversationSkeleton";
import { Failures } from "@/features/conversation/Failures";
import { conversations, forYou, nextUnread } from "@/features/conversation/channels";
import { useInvite } from "@/features/invites/InvitePeople";
import { Palette } from "@/features/palette/Palette";
import { Shortcuts } from "@/features/palette/Shortcuts";
import { NewMessage } from "@/features/people/NewMessage";
import { SettingsNav } from "@/features/settings/SettingsNav";
import { Sidebar } from "@/features/sidebar/Sidebar";
import { focusPage, inFront } from "@/lib/focus";
import { pressed } from "@/lib/keys";
import { useNarrow, usePhone } from "@/lib/phone";
import { cn } from "@/lib/utils";
import { goToArea } from "./areas";
import { useBackCloses } from "./back";
import { type End, isAdmin, type Start, useBoot, useStart, type Way } from "./boot";
import { CantBoot } from "./CantBoot";
import { ConnectionContext, hasBar } from "./connection";
import { NotFound } from "./NotFound";
import { Page } from "./Page";
import { Pane } from "./Pane";
import { useServer } from "./server";
import { ForYou, titled, useDot } from "./title";
import { Voice } from "./Voice";

/** Whether what had the focus is gone. */
function lost() {
  const { activeElement: on, body } = document;
  return on === body || !on?.checkVisibility({ visibilityProperty: true });
}

/** What opens over any page, by a key or from the sidebar. */
type Over = "palette" | "shortcuts" | "message";
export type Open = (over: Over, event: MouseEvent) => void;
/** Opens a dialog that makes something. What was pressed has the focus again when it closes. */
export type Make = Record<"invite" | "newChannel", (event: { currentTarget: Element | null }) => void>;

/** The frame of every page: the sidebar and the main area. A phone shows one of them at a time, and its home page is the sidebar. The window itself never scrolls. */
export function Shell() {
  const { pathname } = useLocation(), how = useNavigationType(), phone = usePhone(), narrow = useNarrow(), { name } = useServer();
  const inSettings = useMatch("/settings/*") !== null, talk = useMatch("/c/:channel/*")?.params.channel;
  const start = useStart(), { boot, end, connection } = start;
  const list = phone && pathname === "/" && !end;
  const frame = useRef<HTMLDivElement>(null);

  useBackCloses();

  // A new page takes the focus with it, or it would be lost with what was pressed. Unless the page has put it somewhere itself.
  const at = useRef<string>(undefined), moved = useRef(false);
  useEffect(() => {
    if (at.current === pathname) return;
    const first = at.current === undefined;
    if (first && pathname === "/" && !phone) return; // it goes on to a conversation, and nobody has pressed anything
    at.current = pathname;
    if (!first && how !== "REPLACE") moved.current = true;
    const page = inFront();
    if (first || !page) return;
    // When an address gives way to another one, as a channel's name does to its id, nobody has gone anywhere.
    const takes = moved.current || lost();
    moved.current = false;
    if (!takes) return;
    // Never behind an open dialog: what one types would go there unseen. One that closes gives the focus to the page itself.
    const give = () => { if (!page.contains(document.activeElement) && !document.querySelector("[data-slot=dialog][data-open]")) focusPage(page); };
    give();
    queueMicrotask(give); // what led here can be in a sheet that closes with it, and until it has the page takes no focus
  }, [pathname, how, phone]);

  // What had the focus can be gone when the window crosses to another layout, such as the way back. The other way back is the first thing in front.
  const layout = `${phone} ${narrow}`, was = useRef(layout);
  useEffect(() => {
    if (was.current === layout) return;
    was.current = layout;
    if (lost()) inFront()?.focus();
  }, [layout]);

  const count = boot ? forYou(boot) : 0;
  useEffect(() => { if (list) document.title = titled(name, count); }, [list, name, count]);
  useDot(count > 0);

  const navigate = useNavigate(), [over, setOver] = useState<Over>(), opener = useRef<Element>(null);
  const show = (next: Over, from = document.activeElement) => {
    if (!over) opener.current = from; // from one to the other: what had it before both
    setOver(next);
  };
  const open: Open = (over, { currentTarget }) => show(over, currentTarget);
  const layer = (name: Over) => ({ open: over === name, onOpenChange: (opens: boolean) => setOver(opens ? name : undefined), opener });
  // Not when an address gives way to another one, as `/` does to a conversation once the app has started.
  useEffect(() => { if (how !== "REPLACE") setOver(undefined); }, [pathname]);

  const makes = useRef<Make>(null), make: Make = { invite: (event) => makes.current?.invite(event), newChannel: (event) => makes.current?.newChannel(event) };

  /** To the conversation above or below this one in the sidebar, or to the next one there with something new. From elsewhere: the first or the last. */
  const goBy = (step: 1 | -1, unread: boolean) => {
    if (!boot) return;
    const all = conversations(boot, talk), at = all.findIndex(({ id }) => String(id) === talk);
    const next = unread ? nextUnread(boot, talk, step) : at < 0 && step < 0 ? all.at(-1) : all[at + step];
    if (next) navigate(`/c/${next.id}`, { state: { from: pathname } });
  };
  // Those of `SHORTCUTS` that work everywhere. Esc is with what it closes.
  const onKey = useEffectEvent((event: KeyboardEvent) => {
    if (event.defaultPrevented || event.isComposing) return;
    const is = (keys: string) => pressed(event, keys), opens = is("Mod+K") ? "palette" : is("Mod+/") ? "shortcuts" : is("Mod+Shift+K") ? "message" : undefined;
    const unread = is("Alt+Shift+Up") || is("Alt+Shift+Down"), by = is("Alt+Up") || is("Alt+Shift+Up") ? -1 : is("Alt+Down") || is("Alt+Shift+Down") ? 1 : undefined, area = is("F6") ? 1 : is("Shift+F6") ? -1 : undefined;
    if (opens || by) event.preventDefault(); // also when there is nothing to do: the browser has something else on them
    // What asks something, or is a choice, comes first. The names that the box offers are neither: they go when it loses the focus.
    if (!over && document.querySelector("[role=dialog], [role=alertdialog], [role=menu], [role=listbox]:not([data-slot=completions])")) return;
    if (over === "message" || (opens === "message" && !boot)) return; // what was picked there stays
    if (opens) return over === opens ? setOver(undefined) : show(opens);
    if (over) return;
    if (by) goBy(by, unread);
    // While a toast shows F6 is for that, and it listens itself.
    if (area && !document.querySelector("[data-slot=toast]:not([data-ending-style])") && goToArea(frame.current!, area)) event.preventDefault();
  });
  useEffect(() => {
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // Whoever was signed in goes, wherever they are. A page that needs no sign-in stays for who is not.
  if (end && boot) return <ToLogin why={end} />;
  return (
    <ConnectionContext value={connection}><ForYou value={count}>
      <div ref={frame} className="flex h-dvh overflow-hidden bg-sidebar pt-[env(safe-area-inset-top)] pr-[env(safe-area-inset-right)] pl-[env(safe-area-inset-left)]">
        {!phone && talk && <SkipLink onSkip={() => inFront()?.focus()}>Skip to the conversation</SkipLink>}
        {!phone && !end && <div className="w-64 shrink-0 border-r"><Pane as="h2">{inSettings ? <SettingsNav boot={boot} /> : <Sidebar start={start} open={open} {...make} />}</Pane></div>}
        <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
          {list ? <main aria-label={name} tabIndex={-1} className="min-h-0 flex-1 outline-none"><Pane><Sidebar start={start} open={open} {...make} /></Pane></main> : <Pane whole><Outlet context={start} /></Pane>}
          {/* Below the header, the bar when there is one, and on the home page of a phone the search box. With a dialog: above that. */}
          <Toasts className={cn("absolute inset-x-0 with-dialog:fixed with-dialog:top-[calc(8px+env(safe-area-inset-top))]", list ? (hasBar(connection) ? "top-37" : "top-28") : hasBar(connection) ? "top-24" : "top-15")} />
        </div>
        <Voice connection={connection} />
        {!end && boot && <Failures boot={boot} />}
        {!end && <Palette {...layer("palette")} start={start} onShortcuts={() => setOver("shortcuts")} onMessage={() => setOver("message")} {...make} />}
        {!end && boot && <NewMessage {...layer("message")} boot={boot} />}
        <Shortcuts {...layer("shortcuts")} />
        <Makes ref={makes} />
      </div>
    </ForYou></ConnectionContext>
  );
}

/** Beside the frame, and not in the sidebar: that is another one after the window has crossed to another layout, and a dialog would go with it. */
function Makes({ ref }: { ref: Ref<Make> }) {
  const { invite, dialog: inviting } = useInvite(), { ask: newChannel, dialog: making } = useChannelForm();
  useImperativeHandle(ref, () => ({ invite, newChannel }));
  return <>{inviting}{making}</>;
}

/** To the sign-in page, and from there back to this one. Who chose to sign out was going nowhere. */
function ToLogin({ why }: { why: End }) {
  const { pathname, search, hash } = useLocation(), from = pathname.replace(/^\/+/, "/") + search + hash; // with two in front it is the address of another server
  return <Navigate to="/login" replace state={why === "left" ? null : { from, why } satisfies Way} />;
}

/** Around the pages that need a sign-in and what the server says at the start: `useBoot` has it for them. */
export function Booted() {
  const { boot, failed, end, again } = useOutletContext<Start>();
  if (end) return <ToLogin why={end} />;
  if (boot) return <Outlet context={boot} />;
  return failed ? <Page><CantBoot again={again} /></Page> : <ConversationFrame />;
}

/** Around the pages for admins. For everyone else they are not there, and they go at once when somebody stops being one. */
export function Admins() {
  const boot = useBoot();
  return isAdmin(boot) ? <Outlet context={boot} /> : <NotFound />;
}
