import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useNavigate } from "react-router";
import { ApiError, words } from "@/api/client";
import { INFO } from "@/api/events";
import { useServer } from "@/app/server";
import { Field, Form } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { Input } from "@/components/ui/input";
import { PasswordInput } from "@/components/ui/password-input";
import { handleFrom } from "@/lib/handle";
import { Submit } from "./Card";

type Account = Record<"workspace" | "name" | "handle" | "password", string>;
type Wrong = Partial<Record<"workspace_name" | "name" | "handle" | "password", string>>;

type Props = {
  /** Also names the workspace. */
  workspace?: boolean;
  button: string;
  /** Makes the account, and signs this browser in to it. */
  send: (account: Account) => Promise<unknown>;
  /** A refusal that ends it: whether the page now says so in the place of this form. */
  stopped: (error: ApiError) => boolean;
};

/** A new account: on Setup and on Invite. It leads to `#general`. */
export function AccountForm({ workspace: first = false, button, send, stopped }: Props) {
  const navigate = useNavigate(), qc = useQueryClient(), { minPassword } = useServer();
  const [workspace, setWorkspace] = useState(""), [name, setName] = useState("");
  const [typed, setTyped] = useState<string>(), [password, setPassword] = useState("");
  const [wrong, setWrong] = useState<Wrong>({}), [failure, setFailure] = useState<string>(), [sending, setSending] = useState(false);
  const handle = typed ?? handleFrom(name), shown = handle.replace("@", "").toLowerCase();

  const start = async () => {
    // All that is missing at once. The server says one thing at a time, and it knows the rest of the rules.
    const missing: Wrong = {};
    if (first && !workspace.trim()) missing.workspace_name = "Enter a name.";
    if (!name.trim()) missing.name = "Enter a name.";
    if (!handle.trim()) missing.handle = "Enter a handle.";
    if (minPassword && [...password].length < minPassword) missing.password = `Use at least ${minPassword} characters.`;
    setWrong(missing);
    setFailure(undefined);
    if (Object.keys(missing).length > 0) return false;

    setSending(true);
    try {
      await send({ workspace, name, handle, password });
    } catch (error) {
      setSending(false);
      if (error instanceof ApiError && error.field) setWrong({ [error.field]: error.message });
      else if (!(error instanceof ApiError && stopped(error))) setFailure(words(error));
      return false;
    }
    qc.removeQueries({ queryKey: INFO }); // a new workspace has a name now
    navigate("/c/general", { replace: true });
    return true;
  };

  return (
    <Form onSubmit={start} className="flex flex-col gap-4">
      {failure && <FormNotice kind="error">{failure}</FormNotice>}
      {first && (
        <Field label="Workspace name" error={wrong.workspace_name}>
          <Input size="lg" autoFocus autoComplete="organization" value={workspace} onValueChange={setWorkspace} />
        </Field>
      )}
      <Field label="Your name" error={wrong.name}>
        <Input size="lg" autoFocus={!first} autoComplete="name" value={name} onValueChange={setName} />
      </Field>
      <Field label="Handle" hint={shown ? `People use it to mention you: @${shown}` : "People use it to mention you."} error={wrong.handle}>
        <Input size="lg" prefix="@" autoComplete="username" autoCapitalize="none" spellCheck={false} value={handle} onValueChange={setTyped} />
      </Field>
      <Field label="Password" hint={minPassword && `At least ${minPassword} characters.`} error={wrong.password}>
        <PasswordInput size="lg" autoComplete="new-password" value={password} onValueChange={setPassword} />
      </Field>
      <Submit loading={sending}>{button}</Submit>
    </Form>
  );
}
