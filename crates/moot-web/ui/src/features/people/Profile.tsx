import { useState } from "react";
import { useLocation, useParams } from "react-router";
import { words } from "@/api/client";
import { useBoot } from "@/app/boot";
import { RightPane } from "@/app/RightPane";
import { Avatar } from "@/components/ui/avatar";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Tag } from "@/components/ui/tag";
import { toast } from "@/components/ui/toast";
import { nameOf, type Person, useChannel } from "@/features/conversation/channels";
import { useOpenDirect } from "./direct";

/** `/c/<channel>/u/<user>`: who somebody is. */
export function Profile() {
  const { channel: at, user } = useParams(), boot = useBoot(), { channel } = useChannel(at), { state } = useLocation();
  if (!channel) return null; // `Conversation` has said so
  const to = `/c/${channel.id}`, people = `${to}/people`, person = boot.users.find(({ id }) => String(id) === user);
  return (
    <RightPane title="Profile" alone of={nameOf(channel, boot)} before={state?.from === people ? { label: "People", to: people } : undefined} to={to}>
      {person ? <Shown key={person.id} person={person} mine={person.id === boot.me.user.id} /> : <EmptyState icon="user" title="That person doesn’t exist" />}
    </RightPane>
  );
}

function Shown({ person, mine }: { person: Person; mine: boolean }) {
  const { id, name, handle, kind, status, deactivated_at } = person, find = useOpenDirect(), [sending, setSending] = useState(false), gone = deactivated_at !== null;
  const write = async () => {
    setSending(true);
    try {
      const go = await find([id]);
      if (!document.activeElement?.matches("input, textarea")) go?.(); // who writes somewhere by now is not taken away from it
    } catch (error) { toast(words(error), { kind: "error" }); }
    setSending(false);
  };
  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-(--gutter) py-6">
      <Avatar user={person} size={72} />
      <p title={name} className="mt-4 line-clamp-2 text-hero wrap-anywhere">{name}</p>
      <p className="mt-1 flex items-center gap-2 text-sm text-muted-foreground">
        <span title={`@${handle}`} className="truncate">@{handle}</span>
        {kind === "bot" && <Tag>Bot</Tag>}
        {gone && <Tag>Deactivated</Tag>}
      </p>
      {status && <p className="mt-3 text-sm wrap-anywhere">{status}</p>}
      {!mine && !gone && <Button icon="comment" className="mt-4" loading={sending} onClick={() => void write()}>Message</Button>}
    </div>
  );
}
