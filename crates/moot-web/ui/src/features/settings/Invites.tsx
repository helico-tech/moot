import { useQuery, useQueryClient } from "@tanstack/react-query";
import { type MouseEvent, useState } from "react";
import { call, type Output, type Schema } from "@/api/client";
import { sorry, whyNone } from "@/api/failed";
import { useBoot } from "@/app/boot";
import { useInvite } from "@/app/later";
import { Button } from "@/components/ui/button";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { EmptyState } from "@/components/ui/empty-state";
import { IconButton } from "@/components/ui/icon-button";
import { ListRow } from "@/components/ui/list-row";
import { Menu, MenuItem } from "@/components/ui/menu";
import { INVITES } from "@/features/invites/InvitePeople";
import { until } from "@/lib/format";
import { usePhone } from "@/lib/phone";
import { Content } from "./Content";
import { InvitesSkeleton } from "./InvitesSkeleton";

type Invite = Schema<"Invite">;

/** `/settings/invites`: the links that still let somebody in. Yours, and for an admin everyone's. */
export function Invites() {
  const { me, users } = useBoot(), phone = usePhone(), { ask: invite, dialog, waits } = useInvite({});
  const { data, error, refetch } = useQuery({ queryKey: INVITES, queryFn: ({ signal }) => call("invite.list", {}, signal) });
  const [asked, setAsked] = useState<Asked>(), [asks, setAsks] = useState(false);

  if (!data) return error ? (
    <EmptyState
      icon="warning"
      title="Can’t load the invites"
      text={whyNone(error)}
      action={<Button onClick={(event) => { event.currentTarget.closest("main")?.focus(); void refetch(); }}>Try again</Button>}
    />
  ) : <InvitesSkeleton />;

  const by = ({ created_by }: Invite) => created_by === me.user.id ? "you" : users.find(({ id }) => id === created_by)?.name;
  const first = () => [...document.querySelectorAll<HTMLButtonElement>("main button")].find((one) => one.checkVisibility()) ?? null; // the arrow is only seen on a phone
  // An item of a menu is gone by then, and the button of the menu had the focus before. A row that has gone took its button along: then it is the first control of the page.
  const back = () => {
    if (!data.items.some(({ id }) => id === asked?.id)) return first();
    return asked?.opener.isConnected ? asked.opener : null;
  };
  const start = <Button variant="primary" icon="plus" loading={waits} onClick={invite}>New invite</Button>;
  return (
    <>
      {data.items.length === 0 ? <EmptyState icon="link" title="No open invites" text="Create a link and send it to someone." action={start} /> : (
        <Content>
          {start}
          <ul aria-label="Open invites" className="-mx-2 mt-4">
            {data.items.map((one) => {
              const made = `Made by ${by(one)}`, used = `${one.uses} of ${one.max_uses} used`, ends = until(one.expires_at);
              const named = `the invite made by ${by(one)}, ${used}, ends ${ends}`; // no two buttons sound alike
              const ask = ({ currentTarget }: MouseEvent) => { setAsked({ id: one.id, which: `${made}, ${used}, ends ${ends}.`, opener: currentTarget }); setAsks(true); };
              return (
                <ListRow
                  key={one.id}
                  focusAfterRemove={first}
                  title={made}
                  text={`${used} · Ends ${ends}`}
                  actions={phone ? (
                    <Menu align="end" trigger={<IconButton icon="more" label={`More about ${named}`} />}>
                      <MenuItem icon="trash" danger onClick={ask}>Revoke</MenuItem>
                    </Menu>
                  ) : <Button size="sm" aria-label={`Revoke ${named}`} onClick={ask}>Revoke</Button>}
                />
              );
            })}
          </ul>
        </Content>
      )}
      {dialog}
      <Revoke asked={asked} open={asks} onClose={() => setAsks(false)} back={back} />
    </>
  );
}

/** The one that is to go, what its row said, and the button that asked for it. */
type Asked = { id: number; which: string; opener: Element };
type Props = { asked: Asked | undefined; open: boolean; onClose: () => void; back: () => Element | null };

function Revoke({ asked, open, onClose, back }: Props) {
  const qc = useQueryClient(), [sending, setSending] = useState(false);
  const revoke = async () => {
    if (!asked) return;
    setSending(true);
    try {
      await call("invite.revoke", { invite_id: asked.id, sure: true });
      qc.setQueryData<Output<"invite.list">>(INVITES, (list) => list && { ...list, items: list.items.filter(({ id }) => id !== asked.id) });
      onClose();
    } catch (error) {
      sorry(error);
    }
    setSending(false);
  };
  return (
    <Dialog
      kind="confirm"
      title="Revoke this invite?"
      text={asked && `${asked.which} Nobody can join with it any more.`}
      open={open}
      onOpenChange={onClose}
      back={back}
      buttons={<><DialogClose /><Button variant="danger" loading={sending} onClick={() => void revoke()}>Revoke</Button></>}
    />
  );
}
