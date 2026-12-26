import { useQueryClient } from "@tanstack/react-query";
import type { ComponentProps } from "react";
import type { Boot } from "@/api/events";
import { type Level, setNotify } from "@/api/notify";
import { IconButton } from "@/components/ui/icon-button";
import { Menu, MenuRadio, MenuTitle } from "@/components/ui/menu";
import type { Option } from "@/components/ui/select";
import { type Channel, levelOf, nameOf, takesText } from "@/features/conversation/channels";
import { usePhone } from "@/lib/phone";

const LEVELS: Option<Level>[] = [{ value: "all", label: "Every message" }, { value: "mentions", label: "Mentions" }, { value: "none", label: "Nothing" }];

type Props = Omit<ComponentProps<typeof Menu>, "trigger" | "children"> & { /** The conversation. A sheet starts with it. */ about?: string; level: Level; onLevel: (level: Level) => void; variant?: "ghost" | "outline" };

/** The bell, with a line through it when you hear nothing. */
export const Bell = ({ about, level, onLevel, variant, ...props }: Props) => (
  <Menu align="end" trigger={<IconButton icon={level === "none" ? "bell-off" : "bell"} label="Notifications" variant={variant} className="data-popup-open:bg-accent" />} {...props}>
    {usePhone() && about && <MenuTitle title={about} />}
    {/* shortcut: until there are notifications it says so, and does not promise them: M4-04 makes it "Notify me about" again, without the hint. */}
    <MenuRadio label="Follow" hint="moot can’t send notifications yet, and keeps your choice until it can. “Nothing” also makes it quiet in your list." options={LEVELS} value={level} onValueChange={onLevel} />
  </Menu>
);

/** What you hear of this conversation, in its header. Not where nobody can write: there is nothing to hear. */
export function NotifyMenu({ channel, boot }: { channel: Channel; boot: Boot }) {
  const qc = useQueryClient();
  if (!takesText(channel, boot)) return null;
  return <Bell about={nameOf(channel, boot)} level={levelOf(channel, boot)} onLevel={(level) => void setNotify(qc, channel.id, level)} />;
}
