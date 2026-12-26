import { useState } from "react";
import { ApiError, words } from "@/api/client";
import { useServer } from "@/app/server";
import { Field, Form } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { Input } from "@/components/ui/input";
import { PasswordInput } from "@/components/ui/password-input";
import { goTo } from "@/lib/address";
import { addressFrom, handleFrom } from "@/lib/handle";
import { keepInTab, keptInTab } from "@/lib/tab";
import { Submit } from "./Card";
import { forgetLink, nameIn } from "./token";

type Account = Record<"workspace" | "address" | "name" | "handle" | "password", string>;
type Wrong = Partial<Record<"workspace_name" | "workspace_address" | "name" | "handle" | "password", string>>;

type Props = {
  /** Where it stands: `/setup` or `/invite`. */
  page: string;
  /** Also names the workspace. */
  workspace?: boolean;
  button: string;
  /** Makes the account, and signs this browser in to it. Gives where its workspace is: `/harbour-bikes`. */
  send: (account: Account) => Promise<string>;
  /** A refusal that ends it: whether the page now says so in the place of this form. */
  stopped: (error: ApiError) => boolean;
};

/** A text that a reload of the page does not lose. */
function useKept(key: string) {
  const [text, setText] = useState(() => keptInTab(key));
  return [text, (now: string) => { setText(now); keepInTab(key, now); }] as const;
}

/** A new account: on Setup and on Invite. It leads to `#general`. */
export function AccountForm({ page, workspace: first = false, button, send, stopped }: Props) {
  const { minPassword } = useServer();
  const [workspace, setWorkspace] = useKept(nameIn(page, "workspace")), [name, setName] = useKept(nameIn(page, "name")), [typed, type] = useKept(nameIn(page, "handle"));
  const [place, setPlace] = useKept(nameIn(page, "address")), [ownPlace, setOwnPlace] = useState(place !== ""), address = ownPlace ? place : addressFrom(workspace);
  const [own, setOwn] = useState(typed !== ""), [password, setPassword] = useState("");
  const [wrong, setWrong] = useState<Wrong>({}), [failure, setFailure] = useState<string>(), [sending, setSending] = useState(false);
  // Suggested from the name, until somebody types one; who empties the field has done that too.
  const handle = own ? typed : handleFrom(name), setHandle = (now: string) => { setOwn(true); type(now); };
  const [judged, setJudged] = useState({ handle, address }); // what is wrong with these is about what was sent: with another name they can be others
  const shown = handle.replace("@", "").toLowerCase();

  const start = async () => {
    // All that is missing at once. The server says one thing at a time, and it knows the rest of the rules.
    const missing: Wrong = {};
    if (first && !workspace.trim()) missing.workspace_name = "Enter a name for the workspace.";
    if (first && !address.trim()) missing.workspace_address = "Enter an address.";
    if (!name.trim()) missing.name = "Enter a name.";
    if (!handle.trim()) missing.handle = "Enter a handle.";
    if (minPassword && [...password].length < minPassword) missing.password = `Use at least ${minPassword} characters.`;
    setWrong(missing);
    setJudged({ handle, address });
    setFailure(undefined);
    if (Object.keys(missing).length > 0) return false;

    setSending(true);
    try {
      const at = await send({ workspace, address, name, handle, password });
      forgetLink(page);
      goTo(`${at}/c/general`);
      return true;
    } catch (error) {
      setSending(false);
      if (error instanceof ApiError && error.field) setWrong({ [error.field]: error.message });
      else if (!(error instanceof ApiError && stopped(error))) setFailure(words(error));
      return false;
    }
  };

  return (
    <Form onSubmit={start} className="flex flex-col gap-4">
      {failure && <FormNotice kind="error">{failure}</FormNotice>}
      {first && (
        <>
          <Field label="Workspace name" error={wrong.workspace_name}>
            <Input size="lg" autoFocus autoComplete="organization" value={workspace} onValueChange={setWorkspace} />
          </Field>
          <Field label="Address" error={judged.address === address ? wrong.workspace_address : undefined}>
            <Input size="lg" before={`${location.host}/`} autoComplete="off" autoCapitalize="none" spellCheck={false} value={address} onValueChange={(now) => { setOwnPlace(true); setPlace(now); }} />
          </Field>
        </>
      )}
      <Field label="Your name" error={wrong.name}>
        <Input size="lg" autoFocus={!first} autoComplete="name" value={name} onValueChange={setName} />
      </Field>
      <Field label="Handle" hint={shown ? `You sign in with it, and people use it to mention you: @${shown}` : "You sign in with it."} error={judged.handle === handle ? wrong.handle : undefined}>
        <Input size="lg" prefix="@" autoComplete="username" autoCapitalize="none" spellCheck={false} value={handle} onValueChange={setHandle} />
      </Field>
      <Field label="Password" hint={minPassword && `At least ${minPassword} characters.`} error={wrong.password}>
        <PasswordInput size="lg" autoComplete="new-password" value={password} onValueChange={setPassword} />
      </Field>
      <Submit loading={sending} loose={first}>{button}</Submit>
    </Form>
  );
}
