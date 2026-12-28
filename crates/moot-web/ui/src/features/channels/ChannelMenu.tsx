import { useQueryClient } from "@tanstack/react-query";
import { type MouseEvent, useState } from "react";
import { useNavigate } from "react-router";
import { call, type Schema, words } from "@/api/client";
import { type Boot, dropChannel, putChannel } from "@/api/events";
import { isAdmin, isAt } from "@/app/boot";
import { useLeave } from "@/app/Page";
import { IconButton } from "@/components/ui/icon-button";
import { Menu, MenuItem, MenuLine, MenuTitle } from "@/components/ui/menu";
import { toast } from "@/components/ui/toast";
import { bringBack, isPrivate, join, lacksBot, people } from "@/features/conversation/channels";
import { base } from "@/lib/address";
import { copy } from "@/lib/copy";
import { usePhone } from "@/lib/phone";
import { Ask } from "./Ask";

type Channel = Schema<"Channel">;
type Press = (event: MouseEvent) => void;
type Props = { channel: Channel; boot: Boot; onEdit: Press; onInvite: Press; onAdd: Press; /** What one of them opens is on its way. */ waits: boolean };

const sorry = (error: unknown) => toast(words(error), { kind: "error" });

export async function copyLink(channel: number) {
  if (await copy(`${location.origin}${base()}/c/${channel}`)) toast("Link copied.");
  else sorry(undefined);
}

/** The ⋯ in the header of a channel. */
export function ChannelMenu({ channel, boot, onEdit, onInvite, onAdd, waits }: Props) {
  const { id, name, topic, me, archived_at, member_count } = channel, secret = isPrivate(channel), to = `/c/${id}`, open = archived_at === null;
  const qc = useQueryClient(), navigate = useNavigate(), phone = usePhone(), away = useLeave("/"), [asks, setAsks] = useState<"leave" | "archive">(), answered = () => setAsks(undefined);
  const general = id === boot.workspace.general_channel_id, admin = isAdmin(boot);

  const leave = async () => {
    await call("channel.leave", { channel: id, sure: true });
    const left = { ...channel, member_count: member_count - 1, me: null };
    if (secret) dropChannel(qc, id);
    else putChannel(qc, left);
    if (isAt(id)) away(); // the event can have been faster, and this page is another one by now
    toast(`You left #${name}.`, secret ? {} : { action: { label: "Undo", run: () => void join(qc, left) } });
  };

  const last = general ? [] : [
    // There is no way back into a private one, so that asks first.
    me && <MenuItem key="leave" icon="leave" onClick={() => secret ? setAsks("leave") : void leave().catch(sorry)}>Leave channel</MenuItem>,
    open && (admin || channel.created_by === boot.me.user.id) && <MenuItem key="archive" icon="archive" onClick={() => setAsks("archive")}>Archive channel</MenuItem>,
    !open && admin && <MenuItem key="back" icon="archive" onClick={() => void bringBack(qc, id)}>Bring it back</MenuItem>,
  ].filter(Boolean);
  return (
    <>
      <Menu align="end" trigger={<IconButton icon="more" label="More" loading={waits} />}>
        {phone && (
          <>
            <MenuTitle title={`#${name}`} text={topic} />
            <MenuItem icon="users" onClick={() => navigate(`${to}/people`, { state: { from: to } })}>{people(channel)}</MenuItem>
          </>
        )}
        {general && <MenuItem icon="plus" onClick={onInvite}>Invite people</MenuItem>}
        {general && lacksBot(channel, boot) && <MenuItem icon="bot" onClick={onAdd}>Add a bot</MenuItem>}
        {!general && me && open && <MenuItem icon="plus" onClick={onAdd}>Add people</MenuItem>}
        {me && open && <MenuItem icon="edit" onClick={onEdit}>Edit channel</MenuItem>}
        <MenuItem icon="link" onClick={() => void copyLink(id)}>Copy link</MenuItem>
        {last.length > 0 && <MenuLine />}
        {last}
      </Menu>
      <Ask
        title={`Leave #${name}?`}
        text={member_count > 1 ? "You can come back only when someone adds you." : "Nobody else is in it. Once you leave, nobody can read it any more."}
        verb="Leave"
        open={asks === "leave"}
        onClose={answered}
        onYes={leave}
      />
      <Ask
        title={`Archive #${name}?`}
        text="Nobody can write in it any more. Everyone can still read and search it."
        verb="Archive"
        safe
        open={asks === "archive"}
        onClose={answered}
        onYes={async () => { putChannel(qc, await call("channel.archive", { channel: id, sure: true })); }}
      />
    </>
  );
}
