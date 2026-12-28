import { type MouseEvent, useEffect, useEffectEvent, useRef, useState } from "react";
import { Outlet, useLocation, useMatch, useNavigate, useNavigationType, useOutletContext } from "react-router";
import { SkipLink } from "@/components/ui/skip-link";
import { Toasts } from "@/components/ui/toast";
import { forgetLink } from "@/features/auth/token";
import { ConversationFrame } from "@/features/conversation/ConversationSkeleton";
import { Failures } from "@/features/conversation/Failures";
import { conversations, forYou, nextUnread } from "@/features/conversation/channels";
import { Palette } from "@/features/palette/Palette";
import { Shortcuts } from "@/features/palette/Shortcuts";
import { FIELD, SEARCH } from "@/features/search/pages";
import { SettingsNav } from "@/features/settings/SettingsNav";
import { Sidebar } from "@/features/sidebar/Sidebar";
import { inFront } from "@/lib/focus";
import { pressed } from "@/lib/keys";
import { usePhone } from "@/lib/phone";
import { cn } from "@/lib/utils";
import { goToArea } from "./areas";
import { useBackCloses } from "./back";
import { type End, isAdmin, SignOutContext, type Start, toLogin, useBoot, useStart } from "./boot";
import { CantBoot } from "./CantBoot";
import { ConnectionContext, hasBar } from "./connection";
import { type Ask, useChannelForm, useInvite, useNewMessage, useNewWorkspace } from "./later";
import { NoWorkspace } from "./Entrance";
import { NotFound } from "./NotFound";
import { Page } from "./Page";
import { usePageFocus } from "./pageFocus";
import { Pane } from "./Pane";
import { ForYou, titled, useDot, WorkspaceName } from "./title";
import { Voice } from "./Voice";

/** What opens over any page, by a key or from the sidebar. */
type Over = "palette" | "shortcuts";
export type Open = (over: Over, event: MouseEvent) => void;
type Makes = "invite" | "newChannel" | "newMessage" | "newWorkspace";
/** Opens a dialog that makes something. `waits`: which of them is on its way. */
export type Make = Record<Makes, Ask> & { waits: Makes | undefined };

/** The frame of every page: the sidebar and the main area. A phone shows one of them at a time, and its home page is the sidebar. The window itself never scrolls. */
export function Shell() {
  const { pathname } = useLocation(), how = useNavigationType(), phone = usePhone();
  const inSettings = useMatch("/settings/*") !== null, talk = useMatch("/c/:channel/*")?.params.channel;
  const start = useStart(), { boot, end, connection } = start, name = boot?.workspace.name ?? "moot";
  const list = phone && pathname === "/" && !end;
  const frame = useRef<HTMLDivElement>(null);

  useBackCloses();
  usePageFocus();

  // Who has come in through the login provider still has the invite in this tab: the browser left its page for the way there.
  const isIn = boot !== undefined;
  useEffect(() => { if (isIn) forgetLink("/invite"); }, [isIn]);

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

  // Here, and not in the sidebar: that is another one after the window has crossed to another layout, and a dialog would go with it.
  const invite = useInvite({}), channel = useChannelForm({}), message = useNewMessage({ boot }), workspace = useNewWorkspace({});
  const make: Make = { invite: invite.ask, newChannel: channel.ask, newMessage: message.ask, newWorkspace: workspace.ask, waits: invite.waits ? "invite" : channel.waits ? "newChannel" : message.waits ? "newMessage" : workspace.waits ? "newWorkspace" : undefined };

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
    const is = (keys: string) => pressed(event, keys), opens = is("Mod+K") ? "palette" : is("Mod+/") ? "shortcuts" : undefined, writes = is("Mod+Shift+K");
    const unread = is("Alt+Shift+Up") || is("Alt+Shift+Down"), by = is("Alt+Up") || is("Alt+Shift+Up") ? -1 : is("Alt+Down") || is("Alt+Shift+Down") ? 1 : undefined, area = is("F6") ? 1 : is("Shift+F6") ? -1 : undefined;
    if (opens || writes || by) event.preventDefault(); // also when there is nothing to do: the browser has something else on them
    // What asks something, or is a choice, comes first. The names that the box offers are neither: they go when it loses the focus.
    if (!over && document.querySelector("[role=dialog], [role=alertdialog], [role=menu], [role=listbox]:not([data-slot=completions])")) return;
    if (opens) return over === opens ? setOver(undefined) : show(opens);
    if (writes && boot) {
      setOver(undefined);
      message.ask({ currentTarget: over ? opener.current : document.activeElement, typed: "" });
    }
    if (over || writes) return;
    if (is("Mod+F") && boot) {
      const field = document.querySelector<HTMLInputElement>(FIELD);
      if (field && field === document.activeElement) return; // once more: the browser searches the page
      event.preventDefault();
      field?.focus();
      field?.select();
      return field ? undefined : navigate(SEARCH, { state: { from: pathname } });
    }
    if (by) goBy(by, unread);
    // While a toast shows F6 is for that, and it listens itself.
    if (area && !document.querySelector("[data-slot=toast]:not([data-ending-style])") && goToArea(frame.current!, area)) event.preventDefault();
  });
  useEffect(() => {
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // Whoever was signed in goes, wherever they are. A page that needs no sign-in stays for who is not.
  if (end === "not here") return <NoWorkspace />;
  if (end && boot) return <ToLogin why={end} />;
  return (
    <ConnectionContext value={connection}><WorkspaceName value={name}><ForYou value={count}>
      <div ref={frame} className="flex h-(--screen) overflow-hidden bg-sidebar pt-[env(safe-area-inset-top)] pr-[env(safe-area-inset-right)] pl-[env(safe-area-inset-left)]">
        {!phone && talk && <SkipLink onSkip={() => inFront()?.focus()}>Skip to the conversation</SkipLink>}
        {!phone && !end && <div className="w-64 shrink-0 border-r"><Pane as="h2">{inSettings ? <SettingsNav boot={boot} /> : <Sidebar start={start} open={open} {...make} />}</Pane></div>}
        <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
          {list ? <main aria-label={name} tabIndex={-1} className="min-h-0 flex-1 outline-none"><Pane><Sidebar start={start} open={open} {...make} /></Pane></main> : <Pane whole><SignOutContext value={start.signOut}><Outlet context={start} /></SignOutContext></Pane>}
          {/* Below the header, the bar when there is one, and on the home page of a phone the search box. With a dialog: above that. */}
          <Toasts className={cn("absolute inset-x-0", list ? (hasBar(connection) ? "top-37" : "top-28") : hasBar(connection) ? "top-24" : "top-15")} />
        </div>
        <Voice connection={connection} />
        {!end && boot && <Failures boot={boot} />}
        {!end && <Palette {...layer("palette")} start={start} onShortcuts={() => setOver("shortcuts")} {...make} />}
        <Shortcuts {...layer("shortcuts")} />
        {invite.dialog}{channel.dialog}{message.dialog}{workspace.dialog}
      </div>
    </ForYou></WorkspaceName></ConnectionContext>
  );
}

function ToLogin({ why }: { why: End }) {
  useEffect(() => toLogin(why), [why]);
  return null;
}

/** Around the pages that need a sign-in and what the server says at the start: `useBoot` has it for them. */
export function Booted() {
  const { boot, failed, end, again } = useOutletContext<Start>();
  if (end) return <ToLogin why={end} />;
  if (boot) return <Outlet context={boot} />;
  return failed ? <Page><CantBoot why={failed} again={again} /></Page> : <ConversationFrame />;
}

/** Around the pages for admins. For everyone else they are not there, and they go at once when somebody stops being one. */
export function Admins() {
  const boot = useBoot();
  return isAdmin(boot) ? <Outlet context={boot} /> : <NotFound />;
}
