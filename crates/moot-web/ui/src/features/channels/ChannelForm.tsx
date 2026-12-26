import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useNavigate } from "react-router";
import { ApiError, call, words } from "@/api/client";
import { putChannel } from "@/api/events";
import { Button } from "@/components/ui/button";
import { Dialog, DialogClose } from "@/components/ui/dialog";
import { Field } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { toast } from "@/components/ui/toast";
import type { Channel } from "@/features/conversation/channels";
import { openedFrom } from "@/lib/focus";

/** What the server makes of a name (contract.md, section 6), as far as one can say it while somebody types. */
export const asName = (typed: string) => typed.replace(/^[\s#]+/, "").toLowerCase().replace(/\s+/g, "-");

/** Puts the name right in the field itself, so that the caret stays where it is. */
function putRight(field: HTMLInputElement) {
  const { value, selectionStart } = field, name = asName(value);
  if (name === value) return;
  const at = asName(value.slice(0, selectionStart ?? value.length)).length;
  field.value = name;
  field.setSelectionRange(at, at);
}

/** The dialog for the name and the topic of a new channel, or of the one that is given: `dialog` stands beside what opens it, and `ask` opens it. */
export function useChannelForm(channel?: Channel) {
  const qc = useQueryClient(), navigate = useNavigate(), [open, setOpen] = useState(false), [sending, setSending] = useState(false);
  const [name, setName] = useState(""), [topic, setTopic] = useState(""), [secret, setSecret] = useState(false), [wrong, setWrong] = useState<{ field: string | null; text: string }>();
  // What was there when it opened, and what was pressed to open it: an item of a menu is gone by the time it closes.
  const before = useRef({ name: "", topic: "" }), opener = useRef<Element>(null), made = useRef(false);
  // The name up to a dash at its end that was a space: the keyboard of a phone puts one behind each word.
  const spaced = useRef("");
  // Whoever has closed it meanwhile is somewhere else when the answer comes, or has opened it for another one.
  const asked = useRef(0);
  useEffect(() => () => { asked.current++; }, [open]);
  const back = () => !made.current && openedFrom(opener.current);

  const ask = ({ currentTarget }: { currentTarget: Element | null }) => {
    opener.current = currentTarget;
    made.current = false;
    before.current = { name: channel?.name ?? "", topic: channel?.topic ?? "" };
    spaced.current = "";
    setName(before.current.name);
    setTopic(before.current.topic);
    setSecret(false);
    setWrong(undefined);
    setSending(false);
    setOpen(true);
  };
  const type = (field: HTMLInputElement) => {
    const space = /\s$/.test(field.value);
    putRight(field);
    if (space) spaced.current = field.value;
    else if (!field.value.startsWith(spaced.current)) spaced.current = "";
    setName(field.value);
  };
  /** Nobody types on: the name without a space at its end, as the server takes it too. */
  const finish = () => {
    const whole = name === spaced.current ? name.replace(/-+$/, "") : name;
    setName(whole);
    return whole;
  };
  const send = async () => {
    const name = finish();
    if (!name) { setWrong({ field: "name", text: "Enter a name." }); return false; }
    setWrong(undefined);
    setSending(true);
    const mine = asked.current;
    let done = false;
    try {
      // Only what was changed here: somebody else can have changed the rest meanwhile.
      const { name: oldName, topic: oldTopic } = before.current;
      const saved = channel
        ? await call("channel.update", { channel: channel.id, name: name === oldName ? null : name, topic: topic === oldTopic ? null : topic })
        : await call("channel.create", { name, topic, kind: secret ? "private" : "public" });
      putChannel(qc, saved);
      if (mine !== asked.current) return false;
      made.current = !channel;
      done = true;
      setOpen(false);
      if (!channel) navigate(`/c/${saved.id}`);
    } catch (error) {
      if (mine !== asked.current) { toast(words(error), { kind: "error" }); return false; }
      setWrong({ field: error instanceof ApiError ? error.field : null, text: words(error) });
    }
    setSending(false);
    return done;
  };

  const of = (field: string) => (wrong?.field === field ? wrong.text : undefined);
  const dialog = (
    <Dialog
      title={channel ? "Edit channel" : "New channel"}
      open={open}
      onOpenChange={setOpen}
      onSubmit={send}
      back={back}
      buttons={<><DialogClose /><Button type="submit" variant="primary" loading={sending}>{channel ? "Save" : "Create channel"}</Button></>}
    >
      {wrong && !of("name") && !of("topic") && <FormNotice kind="error">{wrong.text}</FormNotice>}
      <Field label="Name" error={of("name")}>
        <Input
          prefix="#"
          autoCapitalize="none"
          autoComplete="off"
          spellCheck={false}
          value={name}
          onChange={({ target, nativeEvent }) => {
            // An input method still works on what is there: that is put right when it is done.
            if ((nativeEvent as InputEvent).isComposing) setName(target.value);
            else type(target);
          }}
          onCompositionEnd={({ currentTarget }) => type(currentTarget)}
          onBlur={finish}
        />
      </Field>
      <Field label="Topic (optional)" hint="What is this channel for?" error={of("topic")}><Input value={topic} onValueChange={setTopic} /></Field>
      {!channel && <Switch label="Private" hint="Only people you add can find and read it." checked={secret} onCheckedChange={setSecret} />}
    </Dialog>
  );
  return { ask, dialog };
}
