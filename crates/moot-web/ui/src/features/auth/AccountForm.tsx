import { type ReactNode, useState } from "react";
import { ApiError, type Output, type Schema } from "@/api/client";
import { makePasskey } from "@/api/passkey";
import { Field, Form } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { goTo } from "@/lib/address";
import { addressFrom, handleFrom } from "@/lib/handle";
import { keepInTab, keptInTab } from "@/lib/tab";
import { Submit } from "./Card";
import { usePress } from "./press";
import { byProvider, leaveFor, useCameBack, WithProvider } from "./provider";
import { forgetLink, nameIn } from "./token";

type Account = Record<"workspace" | "address" | "name" | "handle", string>;
type Wrong = Partial<Record<"workspace_name" | "workspace_address" | "name" | "handle", string>>;

type Props = {
  /** Where it stands: `/setup` or `/invite`. */
  page: string;
  /** Also names the workspace. */
  workspace?: boolean;
  /** A pasted setup key is used for one attempt, even if a field needs correcting. */
  setupKey?: { field: ReactNode; take: () => string | undefined };
  /** Checks what was typed. Nothing is made yet. */
  start: (account: Account, key?: string) => Promise<Output<"passkey.start">>;
  /** Makes the account with its passkey, and signs this browser in to it. Gives where its workspace is: `/harbour-bikes`. */
  finish: (passkey: Awaited<ReturnType<typeof makePasskey>>) => Promise<string>;
  /** The login provider in the place of the passkey. `start` checks what was typed there too. */
  provider?: { name: string; start: (account: Account) => Promise<Schema<"ToProvider">> };
  /** A refusal that ends it: whether the page now says so in the place of this form. */
  stopped: (error: ApiError) => boolean;
};

/** A text that a reload of the page does not lose. */
function useKept(key: string) {
  const [text, setText] = useState(() => keptInTab(key));
  return [text, (now: string) => { setText(now); keepInTab(key, now); }] as const;
}

/** A new account: on Setup and on Invite. It leads to `#general`. */
export function AccountForm({ page, workspace: first = false, setupKey, start, finish, provider, stopped }: Props) {
  const [workspace, setWorkspace] = useKept(nameIn(page, "workspace")), [name, setName] = useKept(nameIn(page, "name")), [typed, type] = useKept(nameIn(page, "handle"));
  const [place, setPlace] = useKept(nameIn(page, "address")), [ownPlace, setOwnPlace] = useState(place !== ""), address = ownPlace ? place : addressFrom(workspace);
  const [own, setOwn] = useState(typed !== ""), [wrong, setWrong] = useState<Wrong>({}), { press, busy, waits, notice, say, forget } = usePress();
  // Suggested from the name, until somebody types one; who empties the field has done that too.
  const handle = own ? typed : handleFrom(name), setHandle = (now: string) => { setOwn(true); type(now); };
  const [judged, setJudged] = useState({ handle, address }); // what is wrong with these is about what was sent: with another name they can be others
  const shown = handle.replace("@", "").toLowerCase();

  useCameBack(say);

  const send = async (by?: HTMLElement | null) => {
    // All that is missing at once. The server says one thing at a time, and it knows the rest of the rules.
    const key = setupKey?.take(), missing: Wrong = {};
    if (first && !workspace.trim()) missing.workspace_name = "Enter a name for the workspace.";
    if (first && !address.trim()) missing.workspace_address = "Enter an address.";
    if (!name.trim()) missing.name = "Enter a name.";
    if (!handle.trim()) missing.handle = first ? "Enter a handle. People use it to mention you." : "Enter a handle.";
    setWrong(missing);
    setJudged({ handle, address });
    if ((setupKey && !key) || Object.keys(missing).length > 0) { forget(); return false; }

    const account = { workspace, address, name, handle }, other = byProvider(by) ? provider : undefined;
    return press(async (asking) => {
      if (other) return leaveFor(await other.start(account));
      const at = await finish(await asking(makePasskey(await start(account, key))));
      forgetLink(page);
      goTo(`${at}/c/general`);
    }, (error) => {
      if (!(error instanceof ApiError)) return false;
      if (error.field) setWrong({ [error.field]: error.message });
      return error.field !== null || stopped(error);
    }, other && "provider");
  };

  return (
    <Form onSubmit={send} className="flex flex-col gap-4">
      {notice}
      {!busy && setupKey?.field}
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
      <Field label="Handle" hint={shown ? `People use it to mention you: @${shown}` : "People use it to mention you."} error={judged.handle === handle ? wrong.handle : undefined}>
        <Input size="lg" prefix="@" autoComplete="username" autoCapitalize="none" spellCheck={false} value={handle} onValueChange={setHandle} />
      </Field>
      <p className="text-sm text-pretty text-muted-foreground">{provider ? "With a passkey you" : "You"} sign in with your finger, your face or a PIN. There is no password.</p>
      <Submit busy={busy} disabled={waits} below={provider && <WithProvider name={provider.name} busy={busy} disabled={waits} />}>Make a passkey</Submit>
    </Form>
  );
}
