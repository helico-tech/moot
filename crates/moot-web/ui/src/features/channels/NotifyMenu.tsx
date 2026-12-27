import { useQueryClient } from "@tanstack/react-query";
import type { ComponentProps, ReactNode } from "react";
import type { Boot } from "@/api/events";
import { type Level, setNotify } from "@/api/notify";
import { usePushes, wantPushes, WHY } from "@/app/push";
import { IconButton } from "@/components/ui/icon-button";
import { Menu, MenuItem, MenuLine, MenuNote, MenuRadio, MenuTitle } from "@/components/ui/menu";
import type { Option } from "@/components/ui/select";
import { type Channel, levelOf, nameOf, takesText } from "@/features/conversation/channels";
import { usePhone } from "@/lib/phone";

const LEVELS: Option<Level>[] = [{ value: "all", label: "Every message" }, { value: "mentions", label: "Mentions" }, { value: "none", label: "Nothing" }];

type Props = Omit<ComponentProps<typeof Menu>, "trigger" | "children"> & { /** The conversation. A sheet starts with it. */ about?: string; level: Level; onLevel: (level: Level) => void; /** What there is to say of this device. */ device?: ReactNode; variant?: "ghost" | "outline" };

/** The bell, with a line through it when you hear nothing. */
export const Bell = ({ about, level, onLevel, device, variant, ...props }: Props) => (
  <Menu align="end" trigger={<IconButton icon={level === "none" ? "bell-off" : "bell"} label="Notifications" variant={variant} className="data-popup-open:bg-accent" />} {...props}>
    {usePhone() && about && <MenuTitle title={about} />}
    <MenuRadio label="Notify me about" options={LEVELS} value={level} onValueChange={onLevel} />
    {device}
  </Menu>
);

/** While this device shows none, the level alone would look as if it did: that nothing comes, and what to do about it. */
function Device() {
  const pushes = usePushes();
  if (pushes === "on") return null;
  return (
    <>
      <MenuLine />
      <MenuNote>{pushes === "off" ? "Notifications are off on this device." : WHY[pushes]}</MenuNote>
      {pushes === "off" && <MenuItem icon="bell" onClick={() => void wantPushes(true)}>Turn on notifications</MenuItem>}
    </>
  );
}

/** What you hear of this conversation, in its header. Not where nobody can write: there is nothing to hear. */
export function NotifyMenu({ channel, boot }: { channel: Channel; boot: Boot }) {
  const qc = useQueryClient();
  if (!takesText(channel, boot)) return null;
  const choose = (level: Level) => {
    void setNotify(qc, channel.id, level);
    if (level !== "none") void wantPushes();
  };
  return <Bell about={nameOf(channel, boot)} level={levelOf(channel, boot)} onLevel={choose} device={<Device />} />;
}
