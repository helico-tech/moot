import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useLocation } from "react-router";
import { ApiError, call, upload, words } from "@/api/client";
import { putUser } from "@/api/events";
import { ACCOUNT, type Mine } from "@/app/account";
import { useBoot } from "@/app/boot";
import { setTheme, useTheme } from "@/app/theme";
import { Unsaved } from "@/app/Unsaved";
import { Avatar } from "@/components/ui/avatar";
import { Button } from "@/components/ui/button";
import { Field, Form } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { Input } from "@/components/ui/input";
import { Segmented } from "@/components/ui/segmented";
import { toast } from "@/components/ui/toast";
import { Content } from "./Content";
import { PICTURES, square } from "./picture";

const THEMES = [{ value: "system", label: "System", icon: "screen" }, { value: "light", label: "Light", icon: "sun" }, { value: "dark", label: "Dark", icon: "moon" }] as const;

/** `/settings/profile`: who you are in this workspace, and what holds for this browser alone. */
export function Profile() {
  const { workspace } = useBoot(), theme = useTheme(), mine = useQueryClient().getQueryData<Mine>(ACCOUNT);
  return (
    <Content>
      {mine && mine.workspaces.items.length > 1 && <p className="mb-6 text-sm wrap-anywhere text-muted-foreground">For {workspace.name} only.</p>}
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

/** What was picked and is not saved. `null`: no picture any more. */
type Picked = { file: File; url: string } | null;

function You() {
  const { user } = useBoot().me, qc = useQueryClient(), { state, key } = useLocation();
  const [name, setName] = useState<string>(), [status, setStatus] = useState<string>(), [picked, setPicked] = useState<Picked>();
  const [wrong, setWrong] = useState<{ name?: string; status?: string }>({}), [failure, setFailure] = useState<string>(), [sending, setSending] = useState(false);
  const file = useRef<HTMLInputElement>(null), change = useRef<HTMLButtonElement>(null), line = useRef<HTMLInputElement>(null);
  // What stands there is what is saved again: it changes along when it is changed in another tab.
  if (name === user.name) setName(undefined);
  if (status === user.status) setStatus(undefined);
  const shown = { name: name ?? user.name, status: status ?? user.status }, face = picked === undefined ? user.avatar_url : picked?.url;

  // "Set a status" leads here, also from this page itself.
  useEffect(() => { if (state?.focus === "status") line.current?.focus(); }, [state, key]);
  useEffect(() => () => { if (picked) URL.revokeObjectURL(picked.url); }, [picked]);

  const pick = async (from: File) => {
    setFailure(undefined);
    try {
      const file = await square(from);
      setPicked({ file, url: URL.createObjectURL(file) });
    } catch {
      setFailure("That picture can’t be opened. Use a PNG, JPEG, GIF or WebP picture.");
    }
  };
  const remove = () => {
    change.current?.focus(); // the button goes, and the focus would go with it
    setPicked(user.avatar_url ? null : undefined);
  };
  const save = async () => {
    setFailure(undefined);
    setWrong(shown.name.trim() ? {} : { name: "Enter a name." });
    if (!shown.name.trim()) return false;
    setSending(true);
    try {
      const { user } = await call("user.update", { name, status, ...(picked ? { avatar: (await upload(picked.file)).id } : { remove_avatar: picked === null }) });
      putUser(qc, user);
      // Else somebody went on meanwhile.
      setName((now) => (now === name ? undefined : now));
      setStatus((now) => (now === status ? undefined : now));
      setPicked((now) => (now === picked ? undefined : now));
      toast("Saved.");
    } catch (error) {
      if (error instanceof ApiError && (error.field === "name" || error.field === "status")) setWrong({ [error.field]: error.message });
      else setFailure(words(error));
    }
    setSending(false);
    return false; // it can be sent again
  };

  return (
    <Form onSubmit={save} className="flex max-w-100 flex-col gap-4">
      {failure && <FormNotice kind="error">{failure}</FormNotice>}
      <div role="group" aria-label="Picture" className="flex items-center gap-4">
        <Avatar user={{ ...user, avatar_url: face }} size={72} />
        <div className="flex flex-wrap gap-2">
          <Button ref={change} onClick={() => file.current?.click()}>Change picture</Button>
          {face && <Button variant="ghost" onClick={remove}>Remove</Button>}
        </div>
        <input
          ref={file}
          type="file"
          hidden
          accept={PICTURES}
          onChange={({ currentTarget }) => {
            const [one] = currentTarget.files ?? [];
            currentTarget.value = ""; // or the same one again would be no change
            if (one) void pick(one);
          }}
        />
      </div>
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
