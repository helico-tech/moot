import { type RefObject, useEffect, useRef } from "react";
import { useLocation, useNavigate } from "react-router";
import type { Start } from "@/app/boot";
import { setTheme, useTheme } from "@/app/theme";
import type { Command, CommandGroup } from "@/components/ui/command-list";
import type { IconName } from "@/components/ui/icon";
import { Palette as Box } from "@/components/ui/palette";
import { useChannelForm } from "@/features/channels/ChannelForm";
import { byName, type Channel, channelIcon, listed, useChannelsWith } from "@/features/conversation/channels";
import { useInvite } from "@/features/invites/InvitePeople";
import { Settings } from "@/features/settings/pages";
import { useFinder } from "@/lib/find";
import { front } from "@/lib/focus";

const RECENT = 8;
// shortcut: no more rows than anyone reads, draw only those on the screen when somebody has to scroll to a channel here
const MOST = 50;
const THEMES = [["light", "sun"], ["dark", "moon"], ["system", "screen"]] as const;
export const JUMP = "Jump to or search";

type Action = Command & { icon: IconName; run: () => void };
type Props = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  start: Start;
  onShortcuts: () => void;
  /** What was pressed to open it. */
  opener: RefObject<Element | null>;
};

const row = (channel: Channel): Command => ({ id: `c${channel.id}`, label: channel.name ?? "", icon: channelIcon(channel) });

/** Mod+K, or the box at the top of the sidebar: to any conversation or action with a few letters. */
export function Palette({ open, onOpenChange, start: { boot, signOut }, onShortcuts, opener }: Props) {
  const navigate = useNavigate(), { pathname } = useLocation(), theme = useTheme(), { contains, startsWith } = useFinder();
  const { invite, dialog } = useInvite(), { ask: newChannel, dialog: channelDialog } = useChannelForm();
  const { channels } = useChannelsWith(boot?.channels ?? [], open && boot !== undefined);
  const went = useRef<"here" | "away">(undefined);

  useEffect(() => { if (open) Settings.fetch(); }, [open]); // it is there before one picks it

  const go = (to: string) => {
    went.current = to === pathname ? "here" : "away"; // now: when the palette has closed, the address is the new one already
    if (to !== pathname) navigate(to, { state: { from: pathname } });
  };
  const actions: Action[] = [
    ...(boot ? [
      { id: "new-channel", label: "New channel", icon: "plus", run: () => newChannel({ currentTarget: opener.current }) },
      { id: "channels", label: "Browse channels", icon: "search", run: () => go("/channels") },
      { id: "invite", label: "Invite people", icon: "plus", run: () => invite({ currentTarget: opener.current }) },
    ] as const : []),
    { id: "settings", label: "Settings", icon: "settings", run: () => go("/settings") },
    { id: "shortcuts", label: "Keyboard shortcuts", icon: "info", keys: "Mod+/", run: onShortcuts },
    // Not the one that it has.
    ...THEMES.filter(([name]) => name !== theme).map(([name, icon]) => ({ id: name, label: `Use the ${name} theme`, icon, run: () => setTheme(name) })),
    ...(boot ? [{ id: "leave", label: "Sign out", icon: "leave", run: signOut } as const] : []),
  ];

  const find = (typed: string) => {
    const text = typed.trim(), match = text.replace(/^#/, ""), here = /^\/c\/(\d+)/.exec(pathname)?.[1];
    const recent = () => listed(boot!).filter(({ id }) => String(id) !== here).sort((a, b) => (b.last_message_id ?? 0) - (a.last_message_id ?? 0)).slice(0, RECENT);
    const first = ({ name }: Channel) => (startsWith(name ?? "", match) ? 0 : 1);
    const found = () => channels.filter(({ kind, name, archived_at }) => kind !== "dm" && archived_at === null && contains(name ?? "", match)).sort((a, b) => first(a) - first(b) || byName(a, b)).slice(0, MOST);
    const groups: CommandGroup[] = [
      { label: text ? "Channels" : "Recent", items: boot ? (text ? found() : recent()).map(row) : [] },
      { label: "Actions", items: text.startsWith("#") ? [] : actions.filter(({ label }) => contains(label, text)) },
    ];
    return { groups: groups.filter(({ items }) => items.length > 0), match };
  };
  const pick = ({ id }: Command) => {
    onOpenChange(false);
    const action = actions.find((one) => one.id === id);
    if (action) action.run();
    else go(`/c/${id.slice(1)}`);
  };
  const back = () => {
    const to = went.current;
    went.current = undefined;
    if (to === undefined) return opener.current?.isConnected ? opener.current : null;
    return to === "here" && front(document.querySelector("main")); // another page takes it itself
  };

  return (
    <>
      <Box
        open={open}
        onOpenChange={onOpenChange}
        label={JUMP}
        list="Channels and actions"
        find={find}
        none={(typed) => `Nothing found for “${typed}”`}
        onPick={pick}
        back={back}
      />
      {dialog}
      {channelDialog}
    </>
  );
}
