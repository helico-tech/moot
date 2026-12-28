import { useState } from "react";
import { useLocation, useNavigate, useParams } from "react-router";
import { words } from "@/api/client";
import { useBoot } from "@/app/boot";
import { RightPane } from "@/app/RightPane";
import { Avatar, PresenceDot } from "@/components/ui/avatar";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Tag } from "@/components/ui/tag";
import { toast } from "@/components/ui/toast";
import { nameOf, type Person, presenceOf, useChannel } from "@/features/conversation/channels";
import { PROFILE } from "@/features/settings/pages";
import { useOpenDirect } from "./direct";

/** `/c/<channel>/u/<user>`: who somebody is. */
export function Profile() {
  const { channel: at, user } = useParams(), boot = useBoot(), { channel } = useChannel(at), { state } = useLocation();
  if (!channel) return null; // `Conversation` has said so
  const to = `/c/${channel.id}`, people = `${to}/people`, person = boot.users.find(({ id }) => String(id) === user);
  return (
    <RightPane title="Profile" alone of={nameOf(channel, boot)} before={state?.from === people ? { label: "People", to: people } : undefined} to={to}>
      {person ? <Shown key={person.id} person={person} mine={person.id === boot.me.user.id} presence={presenceOf(person, boot)} /> : <EmptyState icon="user" title="That person doesn’t exist" />}
    </RightPane>
  );
}

function Shown({ person, mine, presence }: { person: Person; mine: boolean; presence: ReturnType<typeof presenceOf> }) {
  const { id, name, handle, kind, status, deactivated_at } = person, find = useOpenDirect(), [sending, setSending] = useState(false), gone = deactivated_at !== null;
  const navigate = useNavigate(), { pathname } = useLocation();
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
        {presence && <><span aria-hidden="true">·</span><PresenceDot presence={presence} className="-mr-0.5" />{presence === "active" ? "Active" : "Away"}</>}
        {kind === "bot" && <Tag>Bot</Tag>}
        {gone && <Tag>Deactivated</Tag>}
      </p>
      {status && <p className="mt-3 text-sm wrap-anywhere">{status}</p>}
      {!gone && (
        <div className="mt-4 flex flex-wrap gap-2">
          {mine && <Button icon="edit" onClick={() => navigate(PROFILE.to, { state: { from: pathname } })}>Edit profile</Button>}
          {/* Of your own: notes to yourself. */}
          <Button icon="comment" loading={sending} onClick={() => void write()}>Message</Button>
        </div>
      )}
    </div>
  );
}
