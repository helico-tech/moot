import { type Ref, useImperativeHandle, useRef, useState } from "react";
import { ApiError, call, words } from "@/api/client";
import type { Ask } from "@/app/later";
import { Button } from "@/components/ui/button";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { Field } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { Input } from "@/components/ui/input";
import { addressFrom } from "@/lib/handle";

type Wrong = { name?: string; address?: string; other?: string };

/** The dialog that makes a workspace and goes there, for a server admin. `ref` opens it. */
export function NewWorkspace({ ref }: { ref: Ref<Ask> }) {
  const [open, setOpen] = useState(false), [sending, setSending] = useState(false), [wrong, setWrong] = useState<Wrong>({});
  const [name, setName] = useState(""), [typed, setTyped] = useState<string>(); // none: suggested from the name, until somebody types one
  const address = typed ?? addressFrom(name), [judged, setJudged] = useState(""); // what is wrong with an address is about the one that was sent
  // What was pressed to open it: an item of a menu is gone by the time it closes.
  const opener = useRef<Element>(null), back = () => (opener.current?.isConnected ? opener.current : null);

  const ask: Ask = ({ currentTarget }) => {
    opener.current = currentTarget;
    setName("");
    setTyped(undefined);
    setWrong({});
    setSending(false);
    setOpen(true);
  };
  useImperativeHandle(ref, () => ask);
  const create = async () => {
    const missing: Wrong = { ...(!name.trim() && { name: "Enter a name." }), ...(!address.trim() && { address: "Enter an address." }) };
    setWrong(missing);
    setJudged(address);
    if (missing.name || missing.address) return false;
    setSending(true);
    try {
      const made = await call("workspace.create", { name, address });
      location.assign(`/${made.address}/c/general`); // and it says that it is on its way until that page is there
      return true;
    } catch (error) {
      const field = error instanceof ApiError && (error.field === "name" || error.field === "address") ? error.field : "other";
      setWrong({ [field]: words(error) });
      setSending(false);
      return false;
    }
  };

  return (
    <Dialog
      title="New workspace"
      text="You’ll be its owner. Invite people from there. The address can’t be changed later."
      open={open}
      onOpenChange={setOpen}
      onSubmit={create}
      back={back}
      buttons={<><DialogClose /><Button type="submit" variant="primary" loading={sending}>Create workspace</Button></>}
    >
      {wrong.other && <FormNotice kind="error">{wrong.other}</FormNotice>}
      <Field label="Name" error={wrong.name}>
        <Input autoComplete="off" value={name} onValueChange={setName} />
      </Field>
      <Field label="Address" error={judged === address ? wrong.address : undefined}>
        <Input before={`${location.host}/`} autoComplete="off" autoCapitalize="none" spellCheck={false} value={address} onValueChange={setTyped} />
      </Field>
    </Dialog>
  );
}
