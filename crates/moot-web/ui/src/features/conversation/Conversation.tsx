import { useQueryClient } from "@tanstack/react-query";
import { type MouseEvent, useEffect, useId, useRef, useState } from "react";
import { Navigate, useLocation, useNavigate, useOutlet, useParams } from "react-router";
import type { Boot } from "@/api/events";
import { useBoot } from "@/app/boot";
import { Page, useLeave } from "@/app/Page";
import { BEHIND } from "@/app/RightPane";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Icon } from "@/components/ui/icon";
import { Tooltip } from "@/components/ui/tooltip";
import { useChannelForm } from "@/features/channels/ChannelForm";
import { ChannelMenu } from "@/features/channels/ChannelMenu";
import { useInvite } from "@/features/invites/InvitePeople";
import { usePhone } from "@/lib/phone";
import { type Channel as Of, channelIcon, join, people as peopleOf, setLast, useChannel } from "./channels";
import { ConversationSkeleton } from "./ConversationSkeleton";

const BACK = { label: "Back to your conversations", to: "/" };

/** `/c/<channel>`: the id, or the name, which gives way to the id. What the address has after that is in the right pane. */
export function Conversation() {
  const boot = useBoot(), { channel: at } = useParams(), { pathname } = useLocation();
  const { channel, ...list } = useChannel(at), mine = channel?.me ? channel.id : undefined;
  useEffect(() => { if (mine !== undefined) setLast(mine); }, [mine]);

  if (!channel) return <Missing key={at} {...list} />;
  if (String(channel.id) !== at) return <Navigate to={pathname.replace(/^\/c\/[^/]+/, `/c/${channel.id}`)} replace />;
  return <Channel key={channel.id} channel={channel} boot={boot} />;
}

function Channel({ channel, boot }: { channel: Of; boot: Boot }) {
  const { name, topic, member_count: count } = channel, icon = channelIcon(channel), to = `/c/${channel.id}`;
  const { invite, dialog } = useInvite(), { ask: edit, dialog: editor } = useChannelForm(channel), start = useId();
  const navigate = useNavigate(), phone = usePhone(), pane = useOutlet(boot), open = pane !== null, close = useLeave(to);

  // What opened the pane has the focus again when it closes.
  const opener = useRef<HTMLButtonElement>(null), was = useRef(open);
  useEffect(() => {
    if (was.current && !open) opener.current?.focus();
    was.current = open;
  }, [open]);

  const people = peopleOf(channel), menu = <ChannelMenu channel={channel} boot={boot} onEdit={edit} onInvite={invite} />;
  const toPeople = { ref: opener, variant: "ghost", "aria-expanded": open, onClick: () => open ? close() : navigate(`${to}/people`, { state: { from: to } }) } as const;
  return (
    <div className="relative flex min-h-0 flex-1">
      <Page
        title={`#${name}`}
        back={BACK}
        className={open ? BEHIND : undefined}
        header={phone ? (
          // All of it is the way to the people.
          <div className="-mr-3 flex min-w-0 flex-1 items-center justify-between">
            <h1 className="flex min-w-0">
              <Button aria-label={`${name}, ${people}`} className="min-w-0 shrink justify-start gap-2 text-title font-semibold max-sm:pr-2 max-sm:pl-0" {...toPeople}>
                <Icon name={icon} className="text-muted-foreground max-sm:size-5" />
                <span className="truncate">{name}</span>
              </Button>
            </h1>
            {menu}
          </div>
        ) : (
          <div className="-mr-2 flex min-w-0 flex-1 items-center gap-2">
            <Icon name={icon} className="text-muted-foreground" />
            <h1 title={name ?? undefined} className="truncate text-title">{name}</h1>
            {topic && <p title={topic} className="ml-1 min-w-12 flex-1 truncate text-xs text-muted-foreground">{topic}</p>}
            <Tooltip text="People">
              <Button icon="users" aria-label={people} className="ml-auto px-2 text-muted-foreground tabular-nums aria-expanded:bg-accent" {...toPeople}>{count}</Button>
            </Tooltip>
            {menu}
          </div>
        )}
      >
        {/* A group: its buttons are also in the sidebar and in the pane. */}
        <div role="group" aria-labelledby={start} className="flex min-h-full flex-col justify-end px-(--gutter) py-4">
          <span className="grid size-12 place-items-center rounded-full bg-accent text-muted-foreground"><Icon name={icon} size={24} /></span>
          <h2 id={start} className="mt-3 text-hero wrap-anywhere">#{name}</h2>
          <p className="mt-1 max-w-170 text-base wrap-anywhere">This is the start of #{name}.</p>
          {topic && <p className="mt-1 max-w-170 text-sm wrap-anywhere text-muted-foreground">{topic}</p>}
          <Start channel={channel} boot={boot} onEdit={edit} onInvite={invite} />
        </div>
      </Page>
      {pane}
      {dialog}
      {editor}
    </div>
  );
}

type StartProps = { channel: Of; boot: Boot; onEdit: (event: MouseEvent) => void; onInvite: (event: MouseEvent) => void };

/** What one can do with a channel, at its start. What stands in the place of the composer (ui.md, 5.3) is here until M1-06 has messages above it. */
function Start({ channel, boot, onEdit, onInvite }: StartProps) {
  const qc = useQueryClient(), { me, archived_at, id } = channel;
  if (archived_at !== null) return <p className="mt-4 text-sm">This channel is archived. Nobody can write here.</p>;
  return (
    <div className="mt-4 flex gap-2">
      {!me && <Button variant="primary" onClick={(event) => { event.currentTarget.closest("main")?.focus(); void join(qc, channel); }}>Join channel</Button>}
      {me && id === boot.workspace.general_id && <Button variant="primary" onClick={onInvite}>Invite people</Button>}
      {me && <Button onClick={onEdit}>Edit channel</Button>}
    </div>
  );
}

/** An address without a channel, until the list is there or for good. The list is read again with each change: what was found missing stays so meanwhile. */
function Missing({ loading, failed, again }: { loading: boolean; failed: boolean; again: () => void }) {
  const [sure, setSure] = useState(false), none = sure || !(loading || failed);
  if (none && !sure) setSure(true);
  return none ? <Nothing /> : loading ? <Page><ConversationSkeleton /></Page> : <Failed again={again} />;
}

function Failed({ again }: { again: () => void }) {
  return (
    <Page>
      <EmptyState
        as="h1"
        icon="warning"
        title="Can’t load these messages"
        text="Check your connection and try again."
        action={<Button onClick={(event) => { event.currentTarget.closest("main")?.focus(); again(); }}>Try again</Button>}
      />
    </Page>
  );
}

/** One text for what does not exist and for what is not yours: nobody learns which it is. */
function Nothing() {
  const navigate = useNavigate(), title = "There’s nothing here for you";
  return (
    <Page title={title}>
      <EmptyState as="h1" icon="comment" title={title} text="This conversation doesn’t exist, or you’re not in it." action={<Button onClick={() => navigate("/")}>Go to your messages</Button>} />
    </Page>
  );
}
