import { type RefObject, useEffect, useRef } from "react";
import { useLocation, useNavigate } from "react-router";
import { words } from "@/api/client";
import type { Boot } from "@/api/events";
import type { Start } from "@/app/boot";
import { come, isHere } from "@/app/later";
import type { Make } from "@/app/Shell";
import { setTheme, useTheme } from "@/app/theme";
import type { Command, CommandGroup } from "@/components/ui/command-list";
import { toast } from "@/components/ui/toast";
import type { IconName } from "@/components/ui/icon";
import { Palette as Box } from "@/components/ui/palette";
import { type Channel, channelIcon, conversations, directs, nameOf, others, type Person, stateOf, useChannelsWith } from "@/features/conversation/channels";
import { useOpenDirect } from "@/features/people/direct";
import { Search, SEARCH } from "@/features/search/pages";
import { fetchSettings, NOTIFICATIONS } from "@/features/settings/pages";
import { useFinder } from "@/lib/find";
import { front, inFront, openedFrom } from "@/lib/focus";
import { onTouch } from "@/lib/phone";
import { useStill } from "@/lib/still";

const RECENT = 8;
// shortcut: no more rows than anyone reads, draw only those on the screen when somebody has to scroll to a channel here
const MOST = 50;
const THEMES = [["light", "sun"], ["dark", "moon"], ["system", "screen"]] as const;
export const JUMP = "Jump to or search";

type Action = Command & { icon: IconName; run: () => void; /** It opens what may not be here yet. */ late?: boolean };
type Props = Make & {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  start: Start;
  onShortcuts: () => void;
  /** What was pressed to open it. */
  opener: RefObject<Element | null>;
};

const rowOf = (boot: Boot) => (channel: Channel): Command =>
  ({ id: `c${channel.id}`, ...(channel.kind === "dm" ? { label: nameOf(channel, boot), user: others(channel, boot)[0] } : { label: channel.name ?? "", icon: channelIcon(channel) }) });
const face = (user: Person): Command => ({ id: `u${user.id}`, label: user.name, note: `@${user.handle}`, user });

/** Mod+K, or the box at the top of the sidebar: to any conversation or action with a few letters. */
export function Palette({ open, onOpenChange, start: { boot, signOut }, onShortcuts, opener, invite, newChannel, newMessage }: Props) {
  const navigate = useNavigate(), { pathname } = useLocation(), theme = useTheme(), { contains, startsWith } = useFinder(), openDirect = useOpenDirect(open);
  const { channels } = useChannelsWith(boot?.channels ?? [], open && boot !== undefined);
  const went = useRef<"here" | "away">(undefined), waits = useStill(open);

  useEffect(() => { if (open) { fetchSettings(); Search.fetch(); } }, [open]); // they are there before one picks them

  const go = (to: string) => {
    went.current = to.split("?")[0] === pathname ? "here" : "away"; // now: when the palette has closed, the address is the new one already
    if (to !== pathname) navigate(to, { state: { from: pathname } });
  };
  const actions: Action[] = [
    ...(boot ? [
      { id: "new-message", label: "New message", icon: "plus", keys: "Mod+Shift+K", late: true, run: () => newMessage({ currentTarget: opener.current }) },
      { id: "new-channel", label: "New channel", icon: "plus", late: true, run: () => newChannel({ currentTarget: opener.current }) },
      { id: "channels", label: "Browse channels", icon: "search", run: () => go("/channels") },
      { id: "invite", label: "Invite people", icon: "plus", late: true, run: () => invite({ currentTarget: opener.current }) },
      { id: "people", label: "People", icon: "users", run: () => go("/settings/people") },
    ] as const : []),
    { id: "notifications", label: NOTIFICATIONS.name, icon: "bell", run: () => go(NOTIFICATIONS.to) },
    { id: "settings", label: "Settings", icon: "settings", run: () => go("/settings") },
    ...(onTouch() ? [] : [{ id: "shortcuts", label: "Keyboard shortcuts", icon: "keyboard", keys: "Mod+/", run: onShortcuts } as const]),
    // Not the one that it has.
    ...THEMES.filter(([name]) => name !== theme).map(([name, icon]) => ({ id: name, label: `Use the ${name} theme`, icon, run: () => setTheme(name) })),
    ...(boot ? [{ id: "leave", label: "Sign out", icon: "leave", run: signOut } as const] : []),
  ];

  const find = (typed: string) => {
    const text = typed.trim(), match = text.replace(/^#/, ""), here = /^\/c\/(\d+)/.exec(pathname)?.[1];
    // Without what is typed: the newest messages first, and not the one that is open.
    const all = boot && !text ? conversations(boot).filter(({ id }) => String(id) !== here).sort((a, b) => (b.last_message_id ?? 0) - (a.last_message_id ?? 0)) : [];
    const isNew = (one: Channel) => stateOf(one, boot!) === "unread";
    /** Everything with a name that has it, and first what starts with it. A person is there once: as somebody to write to, or else, once they are deactivated, as what was written. */
    const found = (boot: Boot) => {
      const row = rowOf(boot), people = text.startsWith("#") ? [] : boot.users.filter(({ id, deactivated_at }) => deactivated_at === null && id !== boot.me.user.id);
      const talks = text.startsWith("#") ? [] : directs(boot).filter((one) => { const them = others(one, boot); return them.length > 1 || !people.includes(them[0]!); });
      const names = ({ label, note = "" }: Command) => [label, note, note.slice(1)], first = (one: Command) => (names(one).some((name) => startsWith(name, match)) ? 0 : 1);
      return [...channels.filter(({ kind, archived_at }) => kind !== "dm" && archived_at === null).map(row), ...people.map(face), ...talks.map(row)]
        .filter((one) => names(one).some((name) => contains(name, match))).sort((a, b) => first(a) - first(b) || a.label.localeCompare(b.label)).slice(0, MOST);
    };
    const row = boot && rowOf(boot);
    const groups: CommandGroup[] = [
      { label: "Unread", items: row ? all.filter(isNew).map(row) : [] },
      { label: "Recent", items: row ? all.filter((channel) => !isNew(channel)).slice(0, RECENT).map(row) : [] },
      { label: "Channels and people", items: boot && text ? found(boot) : [] },
      { label: "Actions", items: text.startsWith("#") ? [] : actions.filter(({ label }) => contains(label, text)) },
      { items: boot && text ? [{ id: `?${text}`, label: `Search messages for “${text}”`, icon: "search" }] : [] },
    ];
    return { groups: groups.filter(({ items }) => items.length > 0), match };
  };
  /** Stays open until the conversation is there: behind it is the message box of another one. */
  const write = async (user: number) => {
    try {
      const go = await openDirect([user]);
      if (!go) return true;
      went.current = "here";
      if (!go()) onOpenChange(false);
      return true;
    } catch (error) {
      toast(words(error), { kind: "error" });
      return false;
    }
  };
  /** The same for what an action opens: who has closed it meanwhile wants none of it. */
  const bring = async ({ run }: Action) => {
    const comes = await come(waits());
    if (comes) { onOpenChange(false); run(); }
    return comes;
  };
  const pick = ({ id }: Command) => {
    if (id.startsWith("?")) { onOpenChange(false); return go(`${SEARCH}?q=${encodeURIComponent(id.slice(1))}`); }
    if (id.startsWith("u")) return write(Number(id.slice(1)));
    const action = actions.find((one) => one.id === id);
    if (action?.late && !isHere()) return bring(action);
    onOpenChange(false);
    if (action) return action.run();
    go(`/c/${id.slice(1)}`);
  };
  const back = () => {
    const to = went.current;
    went.current = undefined;
    if (to === undefined) return openedFrom(opener.current) ?? front(inFront());
    return to === "here" && front(document.querySelector("main")); // another page takes it itself
  };

  return (
    <Box
      open={open}
      onOpenChange={onOpenChange}
      label={JUMP}
      list="Channels, people and actions"
      find={find}
      none={(typed) => `Nothing found for “${typed}”`}
      onPick={pick}
      back={back}
    />
  );
}
