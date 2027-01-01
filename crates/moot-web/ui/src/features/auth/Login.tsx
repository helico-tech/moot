import { type ReactNode, useLayoutEffect, useState } from "react";
import { useLocation, useNavigate } from "react-router";
import { call, type Schema } from "@/api/client";
import { showPasskey } from "@/api/passkey";
import type { Way } from "@/app/boot";
import { hidePushes } from "@/app/push";
import { useServer } from "@/app/server";
import { Avatar } from "@/components/ui/avatar";
import { Button } from "@/components/ui/button";
import { Form } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { ListRow } from "@/components/ui/list-row";
import { Tag } from "@/components/ui/tag";
import { TextLink } from "@/components/ui/text-link";
import { goTo, pathFor } from "@/lib/address";
import { keepInTab, keptInTab } from "@/lib/tab";
import { Card, Submit } from "./Card";
import { Command } from "./Passkeys";
import { usePress } from "./press";
import { leaveFor, useCameBack, WithProvider } from "./provider";

/** Where everybody goes who is not signed in. */
export function Login() {
  const { needsSetup, demo, cloudflare } = useServer(), navigate = useNavigate(), way = useLocation().state as Way | null;
  const [saves, setSaves] = useState(false);
  useLayoutEffect(() => { hidePushes().catch(() => {}); }, []); // a browser that keeps nothing: then there are none
  if (needsSetup && cloudflare) return (
    <Card title="This server isn’t set up yet" text="Set up moot to create the first account.">
      <TextLink href="/setup">Set up moot</TextLink>
    </Card>
  );
  if (needsSetup) return (
    <Card title="This server isn’t set up yet" text={<>Run{"\u00a0"}<Command>setup-link</Command> on the server, and open the link it prints.</>}>
      <p className="text-sm text-muted-foreground">If you already have a setup key, you can use it instead. <span className="whitespace-nowrap"><TextLink href="/setup">Set up moot</TextLink></span></p>
    </Card>
  );

  // Only seen when the browser saves the file: one that it shows takes the place of this page.
  if (saves) return <Card title="You’re signed in" text="Your file is on its way."><Button variant="primary" size="lg" className="w-full" onClick={() => goTo("/")}>Go to your messages</Button></Card>;

  /** To where one was going. */
  const goOn = () => {
    if (!way) return navigate("/", { replace: true });
    setSaves(/^\/[^/]+\/files\//.test(way.from));
    goTo(way.from);
  };
  const out = way?.why === "signed out" && <FormNotice>You were signed out. Sign in to go on.</FormNotice>;
  return demo ? <Demo people={demo} out={out} goOn={goOn} /> : <SignIn out={out} goOn={goOn} from={way?.from} />;
}

type Props = { out: ReactNode; goOn: () => void };

/** Where the tab keeps where somebody was going, while they are at the login provider. */
const GOING = "login.from";

function SignIn({ out, goOn, from }: Props & { from?: string }) {
  const { press, busy, waits, notice, say } = usePress(), { provider } = useServer(), navigate = useNavigate();
  const signIn = () => press(async (asking) => {
    await call("auth.finish", await asking(showPasskey(await call("auth.start", {}), "No passkey was used. Try again, or see below.")));
    goOn();
  });
  const useProvider = () => press(async () => {
    keepInTab(GOING, from ?? "");
    leaveFor(await call("auth.use_provider", { to: pathFor(from) }));
  }, undefined, "provider");
  useCameBack((why) => {
    say(why);
    const from = keptInTab(GOING);
    if (from) navigate("/login", { replace: true, state: { from, why: "nobody" } satisfies Way });
  });
  return (
    <Card title="Sign in to moot">
      <Form onSubmit={signIn} className="flex flex-col gap-4">
        {notice || out}
        <Submit busy={busy} disabled={waits} below={provider && <WithProvider name={provider} busy={busy} disabled={waits} onClick={() => void useProvider()} />}>Sign in with a passkey</Submit>
      </Form>
      <div className="mt-6 flex flex-col gap-3 text-sm text-pretty text-muted-foreground">
        <p>No passkey on this device? On a device where you are signed in, open Settings, Account, and press Add a device.</p>
        <p>Lost them all? Ask a server admin for a <span className="whitespace-nowrap">sign-in</span> link. If you run this server: <Command>{"sign-in-link <handle>"}</Command></p>
        <p>New here? Ask for an invite.</p>
      </div>
    </Card>
  );
}

const ROLES: Record<string, string | undefined> = { owner: "Owner", admin: "Admin" };

/** `moot serve --demo`: nobody of the made-up team has a passkey, and anybody can be any of them. */
function Demo({ people, out, goOn }: Props & { people: Schema<"DemoPerson">[] }) {
  const { press, busy, notice } = usePress();
  const be = (handle: string) => { if (!busy) void press(async () => { await call("auth.demo", { handle }); goOn(); }); };
  return (
    <Card title="Look around as">
      <div className="flex flex-col gap-4">
        {notice || out}
        <ul className="-mx-2" aria-busy={busy !== undefined}>
          {people.map(({ id, handle, name, role }) => (
            <ListRow key={handle} start={<Avatar user={{ id, name }} size={28} />} title={name} tags={ROLES[role] && <Tag>{ROLES[role]}</Tag>} onClick={() => be(handle)} />
          ))}
        </ul>
      </div>
      <p className="mt-6 text-sm text-pretty text-muted-foreground">This is a made-up team. Nothing you do here is kept.</p>
    </Card>
  );
}
