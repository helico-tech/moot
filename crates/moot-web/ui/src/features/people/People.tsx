import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useParams } from "react-router";
import { call, type Schema } from "@/api/client";
import { MEMBERS } from "@/api/events";
import { useBoot } from "@/app/boot";
import { RightPane } from "@/app/RightPane";
import { Avatar } from "@/components/ui/avatar";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Icon } from "@/components/ui/icon";
import { SearchInput } from "@/components/ui/input";
import { ListRow, ListSkeleton } from "@/components/ui/list-row";
import { Tag } from "@/components/ui/tag";
import { channelAt } from "@/features/conversation/channels";
import { useInvite } from "@/features/invites/InvitePeople";
import { useFinder } from "@/lib/find";

/** Up to this many one sees at a glance, without a field to look for somebody. */
const FEW = 10;

/** `/c/<channel>/people`: who is in it. */
export function People() {
  const boot = useBoot(), channel = channelAt(boot, useParams().channel);
  if (!channel) return null; // `Conversation` has said so
  return <RightPane title="People" of={`#${channel.name}`} to={`/c/${channel.id}`}><List channel={channel} /></RightPane>;
}

function List({ channel }: { channel: Schema<"Channel"> }) {
  const { users, workspace } = useBoot(), { invite, dialog } = useInvite(), { contains } = useFinder(), [typed, setTyped] = useState("");
  // shortcut: the first 1000 people of a channel, get the next page when a team is larger than that
  const { data, error, refetch } = useQuery({ queryKey: [...MEMBERS, channel.id], queryFn: ({ signal }) => call("channel.members", { channel: channel.id, limit: 1000 }, signal) });

  const wanted = typed.trim(), general = channel.id === workspace.general_id;
  const inside = new Set(data?.items.map(({ user_id }) => user_id));
  const people = users.filter(({ id }) => inside.has(id)).sort((a, b) => a.name.localeCompare(b.name));
  const found = people.filter(({ name, handle }) => contains(name, wanted) || contains(`@${handle}`, wanted));
  return (
    <>
      {(channel.member_count > FEW || typed) && (
        <div className="px-(--gutter) pt-3 pb-1">
          <SearchInput aria-label="Find someone" placeholder="Find someone" value={typed} onValueChange={setTyped} />
        </div>
      )}
      <div className="min-h-0 flex-1 overflow-y-auto px-3 py-2 max-sm:px-1">
        {general && (
          <ul>
            <ListRow
              start={<span className="grid size-9 place-items-center rounded-full border text-muted-foreground"><Icon name="plus" className="max-sm:size-5" /></span>}
              title="Invite people"
              onClick={invite}
              className="h-14"
            />
          </ul>
        )}
        {error && !data ? (
          <EmptyState
            inline
            icon="warning"
            title="Can’t load these people"
            text="Check your connection and try again."
            action={<Button onClick={(event) => { event.currentTarget.closest("aside")?.focus(); void refetch(); }}>Try again</Button>}
          />
        ) : !data ? <ListSkeleton rows={channel.member_count} /> : found.length > 0 ? (
          <ul aria-label="People">
            {found.map((user) => <ListRow key={user.id} start={<Avatar user={user} />} title={user.name} tags={user.kind === "bot" && <Tag>Bot</Tag>} text={`@${user.handle}`} lined={general} />)}
          </ul>
        ) : wanted && <EmptyState inline icon="search" title={`Nobody matches “${wanted}”`} />}
      </div>
      {dialog}
    </>
  );
}
