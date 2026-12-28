import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useParams } from "react-router";
import { call, type Schema, warnings, words } from "@/api/client";
import { CHANNELS, MEMBERS } from "@/api/events";
import { readAgain } from "@/api/messages";
import { isAdmin, useBoot } from "@/app/boot";
import { useAddPeople, useInvite } from "@/app/later";
import { RightPane } from "@/app/RightPane";
import { Avatar } from "@/components/ui/avatar";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Icon } from "@/components/ui/icon";
import { IconButton } from "@/components/ui/icon-button";
import { SearchInput } from "@/components/ui/input";
import { ListRow, ListSkeleton } from "@/components/ui/list-row";
import { Menu, MenuItem, MenuTitle } from "@/components/ui/menu";
import { Spinner } from "@/components/ui/spinner";
import { Tag } from "@/components/ui/tag";
import { toast } from "@/components/ui/toast";
import { Ask } from "@/features/channels/Ask";
import { lacksBot, nameOf, presenceOf, useChannel } from "@/features/conversation/channels";
import { useFinder } from "@/lib/find";
import { onTouch, usePhone } from "@/lib/phone";
import { useMembers } from "./members";

/** Up to this many one sees at a glance, without a field to look for somebody. */
const FEW = 10;

/** `/c/<channel>/people`: who is in it. */
export function People() {
  const boot = useBoot(), { channel } = useChannel(useParams().channel);
  if (!channel) return null; // `Conversation` has said so
  return <RightPane title="People" of={nameOf(channel, boot)} to={`/c/${channel.id}`}><List channel={channel} /></RightPane>;
}

type Person = Schema<"User">;

function List({ channel }: { channel: Schema<"Channel"> }) {
  const boot = useBoot(), { users, workspace, me } = boot, { ask: invite, dialog, waits: inviting } = useInvite({}), { ask: add, dialog: adder, waits: adding } = useAddPeople({ channel, invite });
  const qc = useQueryClient(), { contains } = useFinder(), [typed, setTyped] = useState(""), { data, error, refetch } = useMembers(channel.id);
  const box = useRef<HTMLDivElement>(null), [asked, setAsked] = useState<Person>(), [asks, setAsks] = useState(false), [warned, setWarned] = useState<string[]>([]), gone = useRef(false), phone = usePhone();

  // Who is there comes first, and who looks is there. While somebody points at a row, or is on one, no other takes its place. A finger says nothing
  // before it presses: there the order stays until the page opens again, and only the dots change.
  const { active_user_ids: active } = boot, [first, setFirst] = useState(active);
  const order = () => { if (!onTouch() && !box.current!.matches(":hover, :focus-within, :has([data-popup-open])")) setFirst(active); };
  useEffect(order, [active]);

  // Who is in a direct message never changes.
  const wanted = typed.trim(), general = channel.id === workspace.general_channel_id, fixed = channel.kind === "dm", adds = !fixed && (general || (!!channel.me && channel.archived_at === null));
  const top = ({ id }: Person) => Number(id === me.user.id || first.includes(id));
  const inside = new Set(data?.items.map(({ user_id }) => user_id));
  const people = users.filter(({ id }) => inside.has(id)).sort((a, b) => top(b) - top(a) || a.name.localeCompare(b.name));
  const found = people.filter(({ name, handle }) => contains(name, wanted) || contains(`@${handle}`, wanted));

  const runs = !fixed && (isAdmin(boot) || channel.created_by === me.user.id);
  /** Everyone is in #general, and a bot can go. */
  const removable = ({ id, kind }: Person) => runs && id !== me.user.id && (!general || kind === "bot");
  const remove = async ({ id }: Person) => {
    await call("channel.remove_member", { channel: channel.id, user: id, sure: true });
    gone.current = true;
    // Their row goes, and the focus would go with it.
    const { activeElement: on, body } = document;
    if (on === body || on?.closest("li")?.contains(document.getElementById(`more-${id}`))) box.current?.closest("aside")?.focus();
    // Who only looks at the channel hears of nothing.
    qc.setQueryData<typeof data>([...MEMBERS, channel.id], (all) => all && { ...all, items: all.items.filter(({ user_id }) => user_id !== id) });
    readAgain(qc, { queryKey: CHANNELS });
  };
  const askOut = async (user: Person) => {
    // A webhook can post with a bot, and then it stops.
    const lines = user.kind === "bot" ? await warnings("channel.remove_member", { channel: channel.id, user: user.id }) : [];
    if (channel.kind === "private") lines.unshift("They can come back only when someone adds them.");
    if (lines.length === 0) return remove(user);
    setWarned(lines);
    setAsked(user);
    setAsks(true);
  };
  /** The ⋯ of somebody, or the pane once they are out: their row can be gone before the menu or the question has closed. */
  const back = ({ id }: Person) => (gone.current ? null : document.getElementById(`more-${id}`)) ?? box.current?.closest("aside") ?? null;
  const more = (user: Person) => (
    <Menu
      align="end"
      back={() => back(user)}
      onOpenChange={(opens) => { if (opens) gone.current = false; }}
      trigger={<IconButton id={`more-${user.id}`} icon="more" label={`More about ${user.name}`} size="sm" className="data-popup-open:bg-accent pointer-fine:opacity-0 pointer-fine:group-hover/person:opacity-100 pointer-fine:focus-visible:opacity-100 pointer-fine:data-popup-open:opacity-100" />}
    >
      {phone && <MenuTitle title={user.name} text={`@${user.handle}`} />}
      <MenuItem icon="leave" onClick={() => void askOut(user).catch((error) => toast(words(error), { kind: "error" }))}>Remove from channel</MenuItem>
    </Menu>
  );
  return (
    <>
      {(channel.member_count > FEW || typed) && (
        <div className="px-(--gutter) pt-3 pb-1">
          <SearchInput aria-label="Find someone" placeholder="Find someone" value={typed} onValueChange={setTyped} />
        </div>
      )}
      <div ref={box} onPointerLeave={order} onBlur={() => requestAnimationFrame(() => { if (box.current) order(); })} className="min-h-0 flex-1 overflow-y-auto px-3 py-2 max-sm:px-1">
        {adds && (
          <ul>
            <ListRow
              start={<span className="grid size-9 place-items-center rounded-full border text-muted-foreground">{(general ? inviting : adding) ? <Spinner /> : <Icon name="plus" className="max-sm:size-5" />}</span>}
              title={general ? "Invite people" : "Add people"}
              onClick={general ? invite : add}
              loading={general ? inviting : adding}
              className="h-14"
            />
            {general && lacksBot(channel, boot) && (
              <ListRow
                start={<span className="grid size-9 place-items-center rounded-full border text-muted-foreground">{adding ? <Spinner /> : <Icon name="bot" className="max-sm:size-5" />}</span>}
                title="Add a bot"
                onClick={add}
                loading={adding}
                className="h-14"
              />
            )}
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
        ) : !data ? <ListSkeleton rows={channel.member_count} start="face" /> : found.length > 0 ? (
          <ul aria-label="People">
            {found.map((user) => (
              <ListRow
                key={user.id}
                to={`/c/${channel.id}/u/${user.id}`}
                start={<Avatar user={user} presence={presenceOf(user, boot)} />}
                title={user.name}
                tags={user.kind === "bot" ? <Tag>Bot</Tag> : <span className="sr-only">{presenceOf(user, boot)}</span>}
                text={[`@${user.handle}`, user.status].filter(Boolean).join(" · ")}
                actions={removable(user) && more(user)}
                lined={adds}
                className="group/person"
              />
            ))}
          </ul>
        ) : wanted && <EmptyState inline icon="search" title={`Nobody matches “${wanted}”`} />}
      </div>
      {dialog}
      {adder}
      {asked && (
        <Ask
          title={`Remove ${asked.name} from #${channel.name}?`}
          text={warned.join(" ")}
          verb="Remove"
          open={asks}
          onClose={() => setAsks(false)}
          onYes={() => remove(asked)}
          back={() => back(asked)}
        />
      )}
    </>
  );
}
