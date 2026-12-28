import { useQueryClient } from "@tanstack/react-query";
import type { ComponentProps, ReactNode } from "react";
import type { Boot } from "@/api/events";
import { type Choice, type Level, setNotify } from "@/api/notify";
import { usePushes, wantPushes, WHY } from "@/app/push";
import { IconButton } from "@/components/ui/icon-button";
import { Menu, MenuItem, MenuLine, MenuNote, MenuRadio, MenuTitle } from "@/components/ui/menu";
import type { Option } from "@/components/ui/select";
import { type Channel, choiceOf, levelOf, myLevel, nameOf, takesText } from "@/features/conversation/channels";
import { usePhone } from "@/lib/phone";

const LEVELS: Option<Level>[] = [{ value: "all", label: "Every message" }, { value: "mentions", label: "Mentions" }, { value: "none", label: "Nothing" }];

type Props = Omit<ComponentProps<typeof Menu>, "trigger" | "children"> & { /** The conversation. A sheet starts with it. */ about?: string; choice: Choice; /** What the settings say. */ mine: Level; onChoice: (choice: Choice) => void; /** You hear nothing of it, by this choice or by your settings. */ quiet: boolean; /** What there is to say of this device. */ device?: ReactNode; variant?: "ghost" | "outline" };

/** The bell, with a line through it when you hear nothing. */
export const Bell = ({ about, choice, mine, onChoice, quiet, device, variant, ...props }: Props) => (
  <Menu align="end" trigger={<IconButton icon={quiet ? "bell-off" : "bell"} label="Notifications" variant={variant} className="data-popup-open:bg-accent" />} {...props}>
    {usePhone() && about && <MenuTitle title={about} />}
    <MenuRadio label="Notify me about" options={[{ value: "default", label: "As in my settings", note: LEVELS.find(({ value }) => value === mine)?.label }, ...LEVELS]} value={choice} onValueChange={onChoice} />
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
  const choose = (choice: Choice) => {
    void setNotify(qc, channel.id, choice);
    if ((choice === "default" ? myLevel(boot.me) : choice) !== "none") void wantPushes();
  };
  return <Bell about={nameOf(channel, boot)} choice={choiceOf(channel)} mine={myLevel(boot.me)} onChoice={choose} quiet={levelOf(channel, boot) === "none"} device={<Device />} />;
}
