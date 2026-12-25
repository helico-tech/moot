import { useQueryClient } from "@tanstack/react-query";
import { type MouseEvent, useState } from "react";
import { useNavigate } from "react-router";
import { call, type Schema, words } from "@/api/client";
import { type Boot, putChannel } from "@/api/events";
import { isAdmin } from "@/app/boot";
import { useLeave } from "@/app/Page";
import { Button } from "@/components/ui/button";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { IconButton } from "@/components/ui/icon-button";
import { Menu, MenuItem, MenuLine, MenuTitle } from "@/components/ui/menu";
import { toast } from "@/components/ui/toast";
import { join, people } from "@/features/conversation/channels";
import { copy } from "@/lib/copy";
import { usePhone } from "@/lib/phone";

type Channel = Schema<"Channel">;
type Props = { channel: Channel; boot: Boot; onEdit: (event: MouseEvent) => void; onInvite: (event: MouseEvent) => void };

const sorry = (error: unknown) => toast(words(error), { kind: "error" });

/** The ⋯ in the header of a channel. */
export function ChannelMenu({ channel, boot, onEdit, onInvite }: Props) {
  const { id, name, topic, me, archived_at } = channel, to = `/c/${id}`, open = archived_at === null;
  const qc = useQueryClient(), navigate = useNavigate(), phone = usePhone(), away = useLeave("/"), [asks, setAsks] = useState(false);
  const general = id === boot.workspace.general_id, admin = isAdmin(boot);

  const copyLink = async () => {
    if (await copy(location.origin + to)) toast("Link copied.");
    else sorry(undefined);
  };
  const leave = async () => {
    try { await call("channel.leave", { channel: id }); } catch (error) { return sorry(error); }
    const left = { ...channel, member_count: channel.member_count - 1, me: null };
    putChannel(qc, left);
    away();
    toast(`You left #${name}.`, { action: { label: "Undo", run: () => void join(qc, left) } });
  };
  const bringBack = async () => {
    try { putChannel(qc, await call("channel.unarchive", { channel: id })); } catch (error) { sorry(error); }
  };

  const last = general ? [] : [
    // A private one asks first, and has no way back. That comes with its people (M2-02).
    me && channel.kind === "public" && <MenuItem key="leave" icon="leave" onClick={() => void leave()}>Leave channel</MenuItem>,
    open && (admin || channel.created_by === boot.me.user.id) && <MenuItem key="archive" icon="archive" onClick={() => setAsks(true)}>Archive channel</MenuItem>,
    !open && admin && <MenuItem key="back" icon="archive" onClick={() => void bringBack()}>Bring it back</MenuItem>,
  ].filter(Boolean);
  return (
    <>
      <Menu align="end" trigger={<IconButton icon="more" label="More" className="data-popup-open:bg-accent" />}>
        {phone && (
          <>
            <MenuTitle title={`#${name}`} text={topic} />
            <MenuItem icon="users" onClick={() => navigate(`${to}/people`, { state: { from: to } })}>{people(channel)}</MenuItem>
          </>
        )}
        {general && <MenuItem icon="plus" onClick={onInvite}>Invite people</MenuItem>}
        {me && open && <MenuItem icon="edit" onClick={onEdit}>Edit channel</MenuItem>}
        <MenuItem icon="link" onClick={() => void copyLink()}>Copy link</MenuItem>
        {last.length > 0 && <MenuLine />}
        {last}
      </Menu>
      <Archive channel={channel} open={asks} onClose={() => setAsks(false)} />
    </>
  );
}

function Archive({ channel: { id, name }, open, onClose }: { channel: Channel; open: boolean; onClose: () => void }) {
  const qc = useQueryClient(), [sending, setSending] = useState(false);
  const archive = async () => {
    setSending(true);
    try {
      putChannel(qc, await call("channel.archive", { channel: id }));
      onClose();
    } catch (error) {
      sorry(error);
    }
    setSending(false);
  };
  return (
    <Dialog
      kind="confirm"
      title={`Archive #${name}?`}
      text="Nobody can write in it any more. Everyone can still read and search it."
      open={open}
      onOpenChange={onClose}
      buttons={<><DialogClose /><Button variant="primary" loading={sending} onClick={() => void archive()}>Archive</Button></>}
    />
  );
}
