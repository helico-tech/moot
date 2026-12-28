import { useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { useLocation } from "react-router";
import { ApiError, call, upload } from "@/api/client";
import { said } from "@/api/failed";
import { putUser } from "@/api/events";
import { useBoot } from "@/app/boot";
import { setTheme, useTheme } from "@/app/theme";
import { Unsaved } from "@/app/Unsaved";
import { Button } from "@/components/ui/button";
import { Field, Form } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { Input } from "@/components/ui/input";
import { Segmented } from "@/components/ui/segmented";
import { toast } from "@/components/ui/toast";
import { Content, OnlyHere } from "./Content";
import { type Picked, PictureField } from "./PictureField";

const THEMES = [{ value: "system", label: "System", icon: "screen" }, { value: "light", label: "Light", icon: "sun" }, { value: "dark", label: "Dark", icon: "moon" }] as const;

/** `/settings/profile`: who you are in this workspace, and what holds for this browser alone. */
export function Profile() {
  const theme = useTheme();
  return (
    <Content>
      <OnlyHere />
      <You />
      <section className="mt-8 border-t pt-6">
        <h2 className="mb-4 text-sm font-semibold">On this device</h2>
        <Field label="Theme">
          <Segmented options={[...THEMES]} value={theme} onValueChange={setTheme} />
        </Field>
      </section>
    </Content>
  );
}

function You() {
  const { user } = useBoot().me, qc = useQueryClient(), { state, key } = useLocation();
  const [name, setName] = useState<string>(), [status, setStatus] = useState<string>(), [picked, setPicked] = useState<Picked>();
  const [wrong, setWrong] = useState<{ name?: string; status?: string }>({}), [failure, setFailure] = useState<ReactNode>(), [sending, setSending] = useState(false);
  const line = useRef<HTMLInputElement>(null);
  // What stands there is what is saved again: it changes along when it is changed in another tab.
  if (name === user.name) setName(undefined);
  if (status === user.status) setStatus(undefined);
  const shown = { name: name ?? user.name, status: status ?? user.status };

  // "Set a status" leads here, also from this page itself.
  useEffect(() => { if (state?.focus === "status") line.current?.focus(); }, [state, key]);

  const save = async () => {
    setFailure(undefined);
    setWrong(shown.name.trim() ? {} : { name: "Enter a name." });
    if (!shown.name.trim()) return false;
    setSending(true);
    try {
      const { user } = await call("user.update", { name, status, ...(picked ? { avatar_id: (await upload(picked.file)).id } : { remove_avatar: picked === null }) });
      putUser(qc, user);
      await new Promise((then) => setTimeout(then)); // the page hears of it a moment later: until then the old picture would be back
      // Else somebody went on meanwhile.
      setName((now) => (now === name ? undefined : now));
      setStatus((now) => (now === status ? undefined : now));
      setPicked((now) => (now === picked ? undefined : now));
      toast("Saved.");
    } catch (error) {
      if (error instanceof ApiError && (error.field === "name" || error.field === "status")) setWrong({ [error.field]: error.message });
      else setFailure(said(error));
    }
    setSending(false);
    return false; // it can be sent again
  };

  return (
    <Form onSubmit={save} className="flex max-w-100 flex-col gap-4">
      {failure && <FormNotice kind="error">{failure}</FormNotice>}
      <PictureField user={user} picked={picked} setPicked={setPicked} setFailure={setFailure} />
      <Field label="Name" error={wrong.name}>
        <Input autoComplete="name" value={shown.name} onValueChange={setName} />
      </Field>
      <Field label="Status" hint="What you are doing, such as “At the workshop”." error={wrong.status}>
        <Input ref={line} autoComplete="off" value={shown.status} onValueChange={setStatus} />
      </Field>
      <Button type="submit" variant="primary" loading={sending} className="self-start">Save changes</Button>
      <Unsaved when={name !== undefined || status !== undefined || picked !== undefined} />
    </Form>
  );
}
