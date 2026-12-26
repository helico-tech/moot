import { useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { HOME, Page } from "@/app/Page";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { EmptyState } from "@/components/ui/empty-state";
import { Icon } from "@/components/ui/icon";
import { SearchInput } from "@/components/ui/input";
import { ListRow, ListSkeleton } from "@/components/ui/list-row";
import { Tag } from "@/components/ui/tag";
import { byName, type Channel, channelIcon, join, people, useChannels } from "@/features/conversation/channels";
import { Content } from "@/features/settings/Content";
import { useFinder } from "@/lib/find";
import { useChannelForm } from "./ChannelForm";

/** `/channels`: every channel that you can read, to find one and to join it. */
export function Channels() {
  const { ask, dialog } = useChannelForm(), [typed, setTyped] = useState(""), [archived, setArchived] = useState(false);
  return (
    <Page title="Channels" back={HOME} action={<Button variant="primary" icon="plus" onClick={ask}>New channel</Button>}>
      <Content>
        <div className="flex items-center gap-x-4 gap-y-2 max-sm:flex-col max-sm:items-stretch">
          <SearchInput aria-label="Find a channel" placeholder="Find a channel" value={typed} onValueChange={setTyped} />
          <div className="shrink-0"><Checkbox label="Show archived" checked={archived} onCheckedChange={setArchived} /></div>
        </div>
        {/* A group: its button is also in the header, and beside the list of the sidebar. */}
        <div role="group" aria-label="All channels" className="-mx-2 mt-3">
          <List wanted={typed.trim().replace(/^#/, "")} archived={archived} none={<Button icon="plus" onClick={ask}>New channel</Button>} />
        </div>
      </Content>
      {dialog}
    </Page>
  );
}

function List({ wanted, archived, none }: { wanted: string; archived: boolean; none: ReactNode }) {
  const { channels, loaded, failed, again } = useChannels(), { contains } = useFinder();
  if (!loaded) return failed ? (
    <EmptyState
      inline
      icon="warning"
      title="Can’t load the channels"
      text="Check your connection and try again."
      action={<Button onClick={(event) => { event.currentTarget.closest("main")?.focus(); again(); }}>Try again</Button>}
    />
  ) : <ListSkeleton rows={4} start="icon" />;

  const found = channels
    .filter(({ kind, name, topic, archived_at }) => kind !== "dm" && (archived || archived_at === null) && (contains(name ?? "", wanted) || contains(topic, wanted)))
    .sort(byName);
  if (found.length === 0) return <EmptyState inline icon="search" title={`No channel matches “${wanted}”`} action={none} />;
  return <ul aria-label="Channels">{found.map((channel) => <Row key={channel.id} channel={channel} />)}</ul>;
}

function Row({ channel }: { channel: Channel }) {
  const qc = useQueryClient(), { id, name, kind, topic, me, archived_at } = channel;
  return (
    <ListRow
      start={<Icon name={channelIcon(channel)} className="text-muted-foreground" />}
      title={name ?? ""}
      tags={(
        <>
          {kind === "private" && <Tag>Private</Tag>}
          {archived_at !== null && <Tag>Archived</Tag>}
          {me && <span className="flex shrink-0 items-baseline gap-1 self-baseline text-xs text-muted-foreground"><Icon name="check" className="self-center" />Joined</span>}
        </>
      )}
      text={[people(channel), topic].filter(Boolean).join(" · ")}
      to={`/c/${id}`}
      actions={!me && archived_at === null && (
        // The button goes at once, and the focus would go with it: the row has it then.
        <Button size="sm" aria-label={`Join ${name}`} onClick={({ currentTarget }) => { currentTarget.closest("li")?.querySelector("a")?.focus(); void join(qc, channel); }}>Join</Button>
      )}
    />
  );
}
