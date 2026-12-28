import { useQuery } from "@tanstack/react-query";
import { type Ref, useImperativeHandle, useRef, useState } from "react";
import { call, type Schema, words } from "@/api/client";
import { useBoot } from "@/app/boot";
import type { Ask } from "@/app/later";
import { Button } from "@/components/ui/button";
import { Combobox } from "@/components/ui/combobox";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { Field } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { toast } from "@/components/ui/toast";
import { isPrivate } from "@/features/conversation/channels";
import { useFinder } from "@/lib/find";
import { useStill } from "@/lib/still";
import { useMembers } from "./members";

type Props = { channel: Schema<"Channel">; /** Opens the dialog for a link, when everyone is in the channel already. */ invite: Ask };

/** So many messages. Until it is known how many, too. */
const all = (n: number) => (n === 0 ? "what is written" : n === 1 ? "the one message" : `all ${n.toLocaleString("en-GB")} messages`);

/** The dialog that puts people in a channel. All of them are in #general, so there it is for bots. `ref` opens it. */
export function AddPeople({ channel, invite, ref }: Props & { ref: Ref<Ask> }) {
  const { id, name, member_count } = channel, { users, workspace } = useBoot(), bots = id === workspace.general_channel_id, { contains } = useFinder();
  const [open, setOpen] = useState(false), [picked, setPicked] = useState<number[]>([]), [wrong, setWrong] = useState<string>(), [failure, setFailure] = useState<string>(), [sending, setSending] = useState(false), [everyone, setEveryone] = useState(false), waits = useStill(open);
  // What was pressed to open it: an item of a menu is gone by then. The dialog for a link takes the focus itself.
  const opener = useRef<Element>(null), goesOn = useRef(false);
  const back = () => goesOn.current ? false : opener.current?.isConnected ? opener.current : null;

  // Until it is known who is in it, or when that does not come, all of them are there: to add somebody twice changes nothing.
  const { data } = useMembers(id, open), inside = new Set(data?.items.map(({ user_id }) => user_id));
  // In a private channel they read all at once what they could not, and nobody can take that back.
  const secret = isPrivate(channel), { data: shown } = useQuery({ queryKey: ["channel.show", id], queryFn: ({ signal }) => call("channel.show", { channel: id }, signal), enabled: open && secret, staleTime: 0 });
  const active = users.filter(({ deactivated_at }) => deactivated_at === null);
  const options = active.filter((user) => !inside.has(user.id) && (!bots || user.kind === "bot")).sort((a, b) => a.name.localeCompare(b.name));
  const chosen = options.filter((user) => picked.includes(user.id));

  const ask: Ask = ({ currentTarget }) => {
    opener.current = currentTarget;
    goesOn.current = false;
    setPicked([]);
    setWrong(undefined);
    setFailure(undefined);
    setSending(false);
    setEveryone(member_count >= active.length); // as it was then: the last one who is added does not change the dialog
    setOpen(true);
  };
  useImperativeHandle(ref, () => ask);
  const pick = (next: number[]) => { setPicked(next); setWrong(undefined); };
  const send = async () => {
    setFailure(undefined);
    if (chosen.length === 0) { setWrong(`Pick at least one ${bots ? "bot" : "person"}.`); return false; }
    setSending(true);
    const still = waits(); // else somebody has closed it, and what is open by now is not about these people
    let left = chosen.map((user) => user.id);
    try {
      for (const user of left) {
        await call("channel.add_member", { channel: id, user, sure: true });
        left = left.filter((one) => one !== user);
      }
      if (still()) setOpen(false);
    } catch (error) {
      if (!still()) toast(words(error), { kind: "error" });
      else {
        setPicked(left); // the others are in it by now
        setFailure(words(error));
      }
    }
    if (still()) setSending(false);
    return left.length === 0;
  };
  // In the room below the field, so that it is there on a phone with the keyboard open too, and is said with the field.
  const reads = secret && [`They can then read ${all(shown?.message_count ?? 0)} in #${name}.`, chosen.some((user) => user.kind === "bot") && "Admins can read what a bot can read."].filter(Boolean).join(" ");
  const nobody = (typed: string) => {
    const wanted = typed.trim(), one = active.find((user) => contains(user.name, wanted) || contains(`@${user.handle}`, wanted));
    if (!wanted) return `You picked every${bots ? " bot" : "one"}.`;
    return !one ? `${bots ? "No bot" : "Nobody"} matches “${wanted}”` : `${one.name} is already ${picked.includes(one.id) ? "picked" : `in #${name}`}.`;
  };

  return everyone ? (
    <Dialog
      title="Add people"
      text={`Everyone is already in #${name}.`}
      open={open}
      onOpenChange={setOpen}
      back={back}
      buttons={<Button variant="primary" onClick={() => { goesOn.current = true; setOpen(false); invite({ currentTarget: opener.current }); }}>Invite people</Button>}
    />
  ) : (
    <Dialog
      title={bots ? "Add a bot" : "Add people"}
      open={open}
      onOpenChange={setOpen}
      onSubmit={send}
      back={back}
      buttons={<><DialogClose /><Button type="submit" variant="primary" loading={sending}>Add</Button></>}
    >
      {failure && <FormNotice kind="error">{failure}</FormNotice>}
      <Field label={bots ? "Bots" : "People"} error={wrong} hint={reads}>
        <Combobox many options={options.map((user) => ({ id: user.id, name: user.name, note: `@${user.handle}`, user }))} placeholder="Name or handle" empty={nobody} value={picked} onValueChange={pick} />
      </Field>
    </Dialog>
  );
}
