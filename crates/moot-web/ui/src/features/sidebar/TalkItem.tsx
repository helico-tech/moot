import type { Boot } from "@/api/events";
import { useNotSent } from "@/api/unsent";
import { NavItem } from "@/components/ui/nav-item";
import { type Channel, channelIcon, nameOf, others, presenceOf, stateOf } from "@/features/conversation/channels";

type Props = { channel: Channel; boot: Boot; /** The conversation of the address. */ open: string | undefined };

/** A conversation as a row of the sidebar. */
export function TalkItem({ channel, boot, open }: Props) {
  const { id, name, me } = channel, direct = channel.kind === "dm", [one, ...more] = direct ? others(channel, boot) : [], unsent = useNotSent(boot.me.user.id).filter(({ channel_id }) => channel_id === id).length;
  return (
    <NavItem
      name={direct ? nameOf(channel, boot) : name ?? ""}
      icon={direct ? undefined : channelIcon(channel)}
      user={one}
      presence={one && more.length === 0 ? presenceOf(one, boot) : undefined}
      to={`/c/${id}`}
      state={stateOf(channel, boot)}
      count={me!.mention_count}
      unsent={unsent}
      selected={open === String(id)}
    />
  );
}
