import { useQueryClient } from "@tanstack/react-query";
import { type Ref, useEffect, useImperativeHandle, useRef, useState } from "react";
import { call, type Output, words } from "@/api/client";
import { ACCOUNT, type Mine } from "@/app/account";
import type { Ask } from "@/app/later";
import { Button } from "@/components/ui/button";
import { CopyField } from "@/components/ui/copy-field";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { FormNotice } from "@/components/ui/form-notice";
import { notANumber, NumberLine, numberIn } from "@/components/ui/number-line";
import { OutLink, RUN_IT } from "@/components/ui/out-link";
import { toast } from "@/components/ui/toast";
import { usePasskeyAgain } from "@/features/auth/Again";
import { isLocal } from "@/lib/address";
import { openedFrom } from "@/lib/focus";
import { date } from "@/lib/format";
import { useStill } from "@/lib/still";

/** Where the cache keeps the invites that still work. No event tells of them: the list is read again when it is opened. */
export const INVITES = ["invite.list"] as const;

/** The most that the server takes. */
const DAYS = 30, USES = 100;

/** What to do about a link that only this computer can open. */
export const OnlyHere = () => (
  <FormNotice kind="warn">
    This link works only on this computer. Give moot an address with HTTPS that others can open, then make a new link.
    <OutLink href={RUN_IT}>Run it for your team</OutLink>
  </FormNotice>
);

/** The dialog that makes an invite link. `ref` opens it. When a passkey is asked for in between, that takes its place. */
export function InvitePeople({ ref }: { ref: Ref<Ask> }) {
  const qc = useQueryClient(), [open, setOpen] = useState(false);
  const [days, setDays] = useState("7"), [uses, setUses] = useState("10"), [wrong, setWrong] = useState<{ days?: string; uses?: string }>({});
  const [made, setMade] = useState<Output<"invite.create">>(), [failure, setFailure] = useState<string>(), [sending, setSending] = useState(false), waits = useStill(open);

  // What was pressed to open it: an item of a menu is gone by then.
  const opener = useRef<Element>(null), back = () => openedFrom(opener.current), { fresh, dialog } = usePasskeyAgain(qc.getQueryData<Mine>(ACCOUNT)!.account.id, back);
  // The button that made the link is gone.
  const link = useRef<HTMLDivElement>(null);
  useEffect(() => { if (made && open) link.current?.querySelector("button")?.focus(); }, [made, open]);

  const ask: Ask = ({ currentTarget }) => {
    opener.current = currentTarget;
    setDays("7");
    setUses("10");
    setWrong({});
    setMade(undefined);
    setFailure(undefined);
    setSending(false);
    setOpen(true);
  };
  useImperativeHandle(ref, () => ask);
  const create = async () => {
    const found = { days: notANumber(days, DAYS), uses: notANumber(uses, USES) };
    setFailure(undefined);
    setWrong(found);
    if (found.days || found.uses) return false;
    setSending(true);
    const still = waits(); // else somebody has closed it, and what is open by now has asked for another link, or for none
    try {
      const link = await fresh(async () => {
        const link = await call("invite.create", { days: numberIn(days, DAYS), max_uses: numberIn(uses, USES) });
        void qc.invalidateQueries({ queryKey: INVITES });
        return link;
      }, still, () => setOpen(false));
      if (link) { setMade(link); setOpen(true); }
    } catch (error) {
      if (still()) setFailure(words(error));
      else toast(words(error), { kind: "error" });
    }
    if (still()) setSending(false);
    return false; // it can be sent again
  };

  return (
    <>
      <Dialog
        title="Invite people"
        open={open}
        onOpenChange={setOpen}
        onSubmit={create}
        once={made !== undefined}
        back={back}
        buttons={made ? <DialogClose>Done</DialogClose> : <><DialogClose /><Button type="submit" variant="primary" loading={sending}>Create link</Button></>}
      >
        {failure && <FormNotice kind="error">{failure}</FormNotice>}
        {made ? (
          <div ref={link} className="flex flex-col gap-4">
            {isLocal(made.url) && <OnlyHere />}
            <CopyField label="Invite link" value={made.url} />
            <p className="text-balance">Anyone with this link can join until {date(made.invite.expires_at)}, {made.invite.max_uses} {made.invite.max_uses === 1 ? "person" : "people"} at most. It is shown only once.</p>
          </div>
        ) : (
          <>
            <NumberLine before="The link works for" after={numberIn(days, DAYS) === 1 ? "day" : "days"} name="How many days it works" error={wrong.days} value={days} onValueChange={setDays} />
            <NumberLine before="For" after={numberIn(uses, USES) === 1 ? "person" : "people"} name="How many people can use it" error={wrong.uses} value={uses} onValueChange={setUses} />
          </>
        )}
      </Dialog>
      {dialog}
    </>
  );
}
