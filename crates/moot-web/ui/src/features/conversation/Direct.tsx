import { useId } from "react";
import { useNavigate } from "react-router";
import type { Boot } from "@/api/events";
import { Avatar } from "@/components/ui/avatar";
import { Button, type ButtonProps } from "@/components/ui/button";
import { IconButton } from "@/components/ui/icon-button";
import { Menu, MenuItem, MenuTitle } from "@/components/ui/menu";
import { Tag } from "@/components/ui/tag";
import { Tooltip } from "@/components/ui/tooltip";
import { copyLink } from "@/features/channels/ChannelMenu";
import { NotifyMenu } from "@/features/channels/NotifyMenu";
import { names } from "@/lib/format";
import { usePaneLink } from "@/lib/pane";
import { usePhone } from "@/lib/phone";
import { type Channel, nameOf, others, people, presenceOf } from "./channels";

type Props = { channel: Channel; boot: Boot };

/** The header of a direct message: who it is with. The name leads to who that is, and with more people a button to all of them. */
export function DirectHeader({ channel, boot, opens }: Props & { /** What a button for this pane has: how it stands, and what a press does. */ opens: (pane: string) => ButtonProps }) {
  const phone = usePhone(), navigate = useNavigate(), them = others(channel, boot), [one] = them, name = nameOf(channel, boot), several = them.length > 1;
  const all = usePaneLink(`/c/${channel.id}`, "people");
  if (!one) return null;
  const presence = several ? undefined : presenceOf(one, boot), there = presence && <span className="sr-only">{presence}</span>;
  const face = <Avatar user={one} size={28} presence={presence} />, inName = <span className="truncate">{name}</span>, tag = !several && one.kind === "bot" && <Tag>Bot</Tag>;
  const bell = <NotifyMenu channel={channel} boot={boot} />, menu = (
    <Menu align="end" trigger={<IconButton icon="more" label="More" />}>
      {phone && <MenuTitle title={name} text={several ? undefined : one.status} />}
      {phone && several && <MenuItem icon="users" onClick={() => navigate(all.to, all)}>{people(channel)}</MenuItem>}
      <MenuItem icon="link" onClick={() => void copyLink(channel.id)}>Copy link</MenuItem>
    </Menu>
  );
  // A group: authors have buttons with the same name.
  if (phone) return (
    <div role="group" aria-label={name} className="-mr-3 flex min-w-0 flex-1 items-center">
      <h1 className="flex min-w-0">
        <Button variant="ghost" className="min-w-0 shrink justify-start gap-2 text-title font-semibold max-sm:pr-2 max-sm:pl-0" {...opens(several ? "people" : `u/${one.id}`)}>{face}{several ? <><span className="sr-only">{`${name}, ${people(channel)}`}</span><span aria-hidden="true" className="flex min-w-0">{inName}</span></> : <span className="grid min-w-0 text-left">{inName}{one.status && <span className="truncate text-xs font-normal text-muted-foreground">{one.status}</span>}</span>}</Button>
      </h1>
      {tag}
      {there}
      <div className="ml-auto flex shrink-0">{bell}{menu}</div>
    </div>
  );
  return (
    <div role="group" aria-label={name} className="-mr-2 flex min-w-0 flex-1 items-center gap-2">
      {face}
      {several ? <h1 title={name} className="truncate text-title">{name}</h1> : (
        <h1 className="-ml-1.5 flex min-w-0">
          <Tooltip text={name} whenCut>
            <Button variant="ghost" className="min-w-0 shrink px-1.5 text-title font-semibold" {...opens(`u/${one.id}`)}>{inName}</Button>
          </Tooltip>
        </h1>
      )}
      {tag}
      {there}
      {!several && one.status && <p title={one.status} className="min-w-12 flex-1 truncate text-xs text-muted-foreground">{one.status}</p>}
      <div className="ml-auto flex items-center gap-2">
        {several && (
          <Tooltip text="People">
            <Button variant="ghost" icon="users" aria-label={people(channel)} className="px-2 text-muted-foreground tabular-nums aria-expanded:bg-accent" {...opens("people")}>{channel.member_count}</Button>
          </Tooltip>
        )}
        {bell}
        {menu}
      </div>
    </div>
  );
}

/** Above the first message: who it is with, and who can read it. */
export function DirectTop({ channel, boot }: Props) {
  const title = useId(), them = others(channel, boot), [one] = them, all = names(them.map(({ name }) => name));
  if (!one) return null;
  const alone = one.id === boot.me.user.id, bot = them.some(({ kind }) => kind === "bot");
  const readers = bot ? "Admins can read what a bot can read." : them.length > 1 ? "Only the people here can read them." : "Only you two can read them.";
  return (
    <div role="group" aria-labelledby={title} className="px-(--gutter) pt-4 pb-2">
      <Avatar user={one} size={48} />
      <h2 id={title} className="mt-3 text-hero wrap-anywhere">{nameOf(channel, boot)}</h2>
      <p className="mt-1 max-w-170 text-base wrap-anywhere">{alone ? "These are your notes. Only you can read them." : `This is the start of your messages with ${all}. ${readers}`}</p>
    </div>
  );
}
