import { useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { ApiError, call } from "@/api/client";
import { said } from "@/api/failed";
import { ACCOUNT as MINE, type Mine } from "@/app/account";
import { isAdmin, useBoot } from "@/app/boot";
import { Button } from "@/components/ui/button";
import { Field, Form } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { Input } from "@/components/ui/input";
import { ListRow } from "@/components/ui/list-row";
import { OutLink } from "@/components/ui/out-link";
import { TextLink } from "@/components/ui/text-link";
import { toast } from "@/components/ui/toast";
import { base } from "@/lib/address";
import { Content } from "./Content";
import { ACCOUNT, ACTIONS, BOTS, INVITES, NOTIFICATIONS, PEOPLE, PROFILE, TOKENS, WEBHOOKS, WORKSPACE } from "./pages";

export { Account } from "./Account";
export { Bots } from "./Bots";
export { Invites } from "./Invites";
export { Notifications } from "./Notifications";
export { People } from "./People";
export { Profile } from "./Profile";
export { Tokens } from "./Tokens";
export { Webhooks } from "./Webhooks";

const DOCS = "https://github.com/helico-tech/moot#readme";

/** `/settings` on a phone, which has no room for the navigation: the way to the pages. */
export function Settings() {
  const boot = useBoot();
  return (
    <Content>
      <ul className="-mx-2 -my-2">
        <ListRow title={PROFILE.name} text="Your name, picture and status" to={PROFILE.to} onward />
        <ListRow title={ACCOUNT.name} text="Your handle, passkeys and devices" to={ACCOUNT.to} onward />
        <ListRow title={NOTIFICATIONS.name} text="What you hear about, and on which device" to={NOTIFICATIONS.to} onward />
        <ListRow title={TOKENS.name} text="For the command line, a script or an agent" to={TOKENS.to} onward />
        <ListRow title={PEOPLE.name} text={`Who is in ${boot.workspace.name}`} to={PEOPLE.to} onward />
        <ListRow title={INVITES.name} text="Links that let people in" to={INVITES.to} onward />
        {isAdmin(boot) && <ListRow title={BOTS.name} text="Accounts for programs" to={BOTS.to} onward />}
        {isAdmin(boot) && <ListRow title={WEBHOOKS.name} text="Other tools post here, or get moot’s events" to={WEBHOOKS.to} onward />}
        {isAdmin(boot) && <ListRow title={ACTIONS.name} text="Changes to this workspace" to={ACTIONS.to} onward />}
        {isAdmin(boot) && <ListRow title={WORKSPACE.name} text={boot.workspace.name} to={WORKSPACE.to} onward />}
      </ul>
    </Content>
  );
}

/** `/settings/workspace`, for admins. */
export function Workspace() {
  const { workspace: { name }, version } = useBoot(), mine = useQueryClient().getQueryData<Mine>(MINE);
  const [typed, setTyped] = useState<string>(), [wrong, setWrong] = useState<string>(), [failure, setFailure] = useState<ReactNode>(), [sending, setSending] = useState(false);
  // What stands there is the name again: it changes along when somebody else changes that.
  if (typed === name) setTyped(undefined);
  const text = typed ?? name;

  const save = async () => {
    setFailure(undefined);
    setWrong(text.trim() ? undefined : "Enter a name.");
    if (!text.trim()) return false;
    setSending(true);
    try {
      // The new name comes to every page as an event, to this one too.
      const { name: saved } = await call("workspace.update", { name: text });
      setTyped((now) => (now === text ? saved : now)); // else somebody typed on meanwhile
      toast("Saved.");
    } catch (error) {
      if (error instanceof ApiError && error.field) setWrong(error.message);
      else setFailure(said(error));
    }
    setSending(false);
    return false; // it can be sent again
  };

  return (
    <Content>
      <Form onSubmit={save} className="flex max-w-100 flex-col gap-4">
        {failure && <FormNotice kind="error">{failure}</FormNotice>}
        <Field label="Name" error={wrong}>
          <Input autoFocus autoComplete="organization" value={text} onValueChange={setTyped} />
        </Field>
        {/* It never changes, so it is no field. */}
        <p className="text-sm wrap-anywhere text-muted-foreground"><span className="sr-only">Address: </span>{location.host}{base()}</p>
        <Button type="submit" variant="primary" loading={sending} className="self-start">Save changes</Button>
      </Form>
      <p className="mt-8 border-t pt-4 text-sm text-pretty text-muted-foreground">
        {mine?.account.server_admin ? <>To delete this workspace, go to <TextLink href="/server/workspaces">Server settings</TextLink>.</> : "Only a server admin can delete this workspace."}
      </p>
      <div className="mt-4 flex flex-wrap items-center gap-x-4 border-t pt-4 text-sm max-sm:pt-2">
        <p className="text-muted-foreground">moot {version}</p>
        <OutLink href={DOCS}>Documentation</OutLink>
      </div>
    </Content>
  );
}
