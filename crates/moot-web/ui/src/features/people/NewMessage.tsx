import { type ReactNode, type Ref, useImperativeHandle, useLayoutEffect, useRef, useState } from "react";
import { ApiError, words } from "@/api/client";
import { said } from "@/api/failed";
import type { Boot } from "@/api/events";
import type { Ask } from "@/app/later";
import { Button } from "@/components/ui/button";
import { Combobox } from "@/components/ui/combobox";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { Field } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { useFinder } from "@/lib/find";
import { front, giveBack, openedFrom } from "@/lib/focus";
import { useOpenDirect } from "./direct";

type Props = { /** It opens only once there is one. */ boot: Boot | undefined };

/** Puts the focus in the field at once, and not a frame later, as a dialog does it: who knows the keys types on right behind them. `typed`: what they typed before it was there. */
function AtOnce({ typed }: { typed: string }) {
  const at = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    at.current?.closest("[data-slot=dialog]")?.querySelector("input")?.focus();
    if (typed) document.execCommand("insertText", false, typed); // as if it was typed here
  }, []);
  return <span ref={at} hidden />;
}

/** Mod+Shift+K, or the "+" beside "Direct messages": to one person or a few. `ref` opens it. */
export function NewMessage({ boot, ref }: Props & { ref: Ref<Ask> }) {
  const users = boot?.users ?? [], me = boot?.me.user.id, [open, setOpen] = useState(false), [typed, setTyped] = useState(""), opener = useRef<Element>(null);
  const find = useOpenDirect(open), { contains } = useFinder(), went = useRef(false);
  const [picked, setPicked] = useState<number[]>([]), [wrong, setWrong] = useState<string>(), [failure, setFailure] = useState<ReactNode>(), [sending, setSending] = useState(false);
  const others = users.filter(({ id, deactivated_at }) => deactivated_at === null && id !== me).sort((a, b) => a.name.localeCompare(b.name));
  // Alone, for notes to yourself. With somebody else you are in it anyway.
  const self = users.filter(({ id }) => id === me && picked.every((one) => one === me)).map((user) => ({ ...user, name: `${user.name} (you)` }));

  const ask: Ask = ({ currentTarget, typed = "" }) => {
    opener.current = currentTarget;
    setTyped(typed);
    setPicked([]);
    setWrong(undefined);
    setFailure(undefined);
    setSending(false);
    setOpen(true);
  };
  useImperativeHandle(ref, () => ask);
  // Not while the conversation is asked for: who came to it now would not be in it.
  const pick = (next: number[]) => { if (!sending) { setPicked(next.length > 1 ? next.filter((id) => id !== me) : next); setWrong(undefined); } };
  const send = async () => {
    setFailure(undefined);
    if (picked.length === 0) { setWrong("Pick at least one person."); return false; }
    setSending(true);
    try {
      const go = await find(picked);
      if (!go) return true; // it was closed meanwhile
      went.current = true;
      if (!go()) setOpen(false);
      return true;
    } catch (error) {
      if (error instanceof ApiError && error.field) setWrong(words(error));
      else setFailure(said(error));
    }
    setSending(false);
    return false;
  };
  const nobody = (typed: string) => {
    const wanted = typed.trim(), one = users.find((user) => contains(user.name, wanted) || contains(`@${user.handle}`, wanted));
    if (!wanted) return others.length > 0 ? "You picked everyone." : "Nobody else is here yet.";
    if (!one) return `Nobody matches “${wanted}”`;
    return one.id === me ? "You’re in it already." : `${one.name} is ${one.deactivated_at === null ? "already picked" : "deactivated"}.`;
  };
  const back = () => {
    const gone = went.current;
    went.current = false;
    return gone ? giveBack(front(document.querySelector("main"))) : openedFrom(opener.current);
  };
  return (
    <Dialog title="New message" open={open} onOpenChange={setOpen} onSubmit={send} back={back} buttons={<><DialogClose /><Button type="submit" variant="primary" loading={sending}>Open</Button></>}>
      <AtOnce typed={typed} />
      {failure && <FormNotice kind="error">{failure}</FormNotice>}
      <Field label="To" error={wrong} hint={others.some(({ id, kind }) => kind === "bot" && picked.includes(id)) && "Admins can read what a bot can read."}>
        <Combobox many options={[...others, ...self].map((user) => ({ id: user.id, name: user.name, note: `@${user.handle}`, user }))} placeholder="Name or handle" empty={nobody} value={picked} onValueChange={pick} />
      </Field>
    </Dialog>
  );
}
