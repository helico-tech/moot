import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { call, type Output, words } from "@/api/client";
import { Button } from "@/components/ui/button";
import { CopyField } from "@/components/ui/copy-field";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { Field } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { OutLink } from "@/components/ui/out-link";
import { Segmented } from "@/components/ui/segmented";
import { openedFrom } from "@/lib/focus";
import { date } from "@/lib/format";

/** Where the cache keeps the invites that still work. No event tells of them: the list is read again when it is opened. */
export const INVITES = ["invite.list"] as const;

const DAYS = [{ value: "1", label: "1 day" }, { value: "7", label: "7 days" }, { value: "30", label: "30 days" }];
const USES = [{ value: "1", label: "1" }, { value: "10", label: "10" }, { value: "100", label: "100" }];

/** Whether only this computer can open it. */
export const isLocal = (url: string) => ["localhost", "127.0.0.1", "[::1]"].includes(new URL(url).hostname);

/** What to do about a link that only this computer can open. */
export const OnlyHere = () => (
  <FormNotice kind="warn">
    This link works only on this computer. Put moot on an address others can open, then make a new link.
    <OutLink href="https://github.com/helico-tech/moot#run-it-for-your-team">Run it for your team</OutLink>
  </FormNotice>
);

/** The dialog that makes an invite link: `dialog` stands beside what opens it, and `invite` opens it. */
export function useInvite() {
  const qc = useQueryClient(), [open, setOpen] = useState(false);
  const [days, setDays] = useState("7"), [uses, setUses] = useState("10");
  const [made, setMade] = useState<Output<"invite.create">>(), [failure, setFailure] = useState<string>(), [sending, setSending] = useState(false);

  // What was pressed to open it: an item of a menu is gone by then.
  const opener = useRef<Element>(null), back = () => openedFrom(opener.current);
  // The button that made the link is gone.
  const link = useRef<HTMLDivElement>(null);
  useEffect(() => { if (made) link.current?.querySelector("button")?.focus(); }, [made]);

  const invite = ({ currentTarget }: { currentTarget: Element | null }) => {
    opener.current = currentTarget;
    setDays("7");
    setUses("10");
    setMade(undefined);
    setFailure(undefined);
    setOpen(true);
  };
  const create = async () => {
    setFailure(undefined);
    setSending(true);
    try {
      setMade(await call("invite.create", { days: Number(days), max_uses: Number(uses) }));
      void qc.invalidateQueries({ queryKey: INVITES });
    } catch (error) {
      setFailure(words(error));
    }
    setSending(false);
    return false; // it can be sent again
  };

  const dialog = (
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
        // Enter sends a form, and a radio takes it for itself.
        <div className="contents" onKeyDown={({ key, target }) => { if (key === "Enter") (target as Element).closest("form")?.requestSubmit(); }}>
          <Field label="Expires after"><Segmented options={DAYS} value={days} onValueChange={setDays} /></Field>
          <Field label="People who can use it"><Segmented options={USES} value={uses} onValueChange={setUses} /></Field>
        </div>
      )}
    </Dialog>
  );
  return { invite, dialog };
}
