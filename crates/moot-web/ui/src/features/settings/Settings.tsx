import { useState } from "react";
import { ApiError, call, words } from "@/api/client";
import { isAdmin, useBoot } from "@/app/boot";
import { setTheme, useTheme } from "@/app/theme";
import { Button } from "@/components/ui/button";
import { Field, Form } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { Input } from "@/components/ui/input";
import { ListRow } from "@/components/ui/list-row";
import { OutLink } from "@/components/ui/out-link";
import { Segmented } from "@/components/ui/segmented";
import { toast } from "@/components/ui/toast";
import { base } from "@/lib/address";
import { usePhone } from "@/lib/phone";
import { Content } from "./Content";
import { ACCOUNT, BOTS, INVITES, TOKENS, WEBHOOKS, WORKSPACE } from "./pages";

export { Account } from "./Account";
export { Bots } from "./Bots";
export { Invites } from "./Invites";
export { Tokens } from "./Tokens";
export { Webhooks } from "./Webhooks";

const THEMES = [{ value: "system", label: "System", icon: "screen" }, { value: "light", label: "Light", icon: "sun" }, { value: "dark", label: "Dark", icon: "moon" }] as const;
const DOCS = "https://github.com/helico-tech/moot#readme";

/** What `/settings` shows: what holds for this browser alone. On a phone also the way to the other pages: there is no room for the navigation. */
export function Settings() {
  const boot = useBoot(), phone = usePhone(), theme = useTheme();
  return (
    <Content>
      <h2 className="mb-4 text-sm font-semibold">On this device</h2>
      <Field label="Theme">
        <Segmented options={[...THEMES]} value={theme} onValueChange={setTheme} />
      </Field>
      {phone && (
        <ul className="-mx-2 mt-6">
          <ListRow title={ACCOUNT.name} text="Your handle, passkeys and devices" to={ACCOUNT.to} onward lined />
          <ListRow title={TOKENS.name} text="For the CLI, a script or an agent" to={TOKENS.to} onward />
          <ListRow title={INVITES.name} text="Links that let people in" to={INVITES.to} onward />
          {isAdmin(boot) && <ListRow title={BOTS.name} text="Accounts for programs" to={BOTS.to} onward />}
          {isAdmin(boot) && <ListRow title={WEBHOOKS.name} text="Other tools post here, or get moot’s events" to={WEBHOOKS.to} onward />}
          {isAdmin(boot) && <ListRow title={WORKSPACE.name} text={boot.workspace.name} to={WORKSPACE.to} onward />}
        </ul>
      )}
    </Content>
  );
}

/** `/settings/workspace`, for admins. */
export function Workspace() {
  const { workspace: { name }, version } = useBoot();
  const [typed, setTyped] = useState<string>(), [wrong, setWrong] = useState<string>(), [failure, setFailure] = useState<string>(), [sending, setSending] = useState(false);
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
      else setFailure(words(error));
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
      <div className="mt-8 flex flex-wrap items-center gap-x-4 border-t pt-4 text-sm max-sm:pt-2">
        <p className="text-muted-foreground">moot {version}</p>
        <OutLink href={DOCS}>Documentation</OutLink>
      </div>
    </Content>
  );
}
