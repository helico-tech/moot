import { useState } from "react";
import { useLocation, useNavigate } from "react-router";
import { ApiError, call } from "@/api/client";
import { makePasskey } from "@/api/passkey";
import { useAccount } from "@/app/account";
import { useServer } from "@/app/server";
import { Button } from "@/components/ui/button";
import { Code } from "@/components/ui/code";
import { Form } from "@/components/ui/field";
import { TextLink } from "@/components/ui/text-link";
import { Card, Submit } from "./Card";
import { KeySteps, useOperatorKey } from "./OperatorKey";
import { Command } from "./Passkeys";
import { usePress } from "./press";
import { forgetLink, useToken } from "./token";

/** `/link#<token>`: signs this browser in, once. It cannot say how long: 10 minutes when a program asked for the link, and else an hour. It is only used up by a press: a program that looks at links in messages opens the page too. */
export function Link() {
  const token = useToken("/link"), navigate = useNavigate(), [ended, setEnded] = useState<string>(), { press, busy, waits, notice } = usePress();
  const { cloudflare, deployment } = useServer(false); // the reply Passkeys just asked for
  const key = useOperatorKey("rescue", cloudflare, !!busy);
  const name = (useLocation().state as { name?: string } | null)?.name; // in the browser's history, so that a reload finds it
  if (name) return <NewPasskey name={name} />;
  if (ended === token) return (
    <Card title="This link doesn’t work any more" text="A sign-in link works once, and only for a short time. Make a new one where you are signed in, or ask a server admin.">
      <TextLink href="/login">Go to sign in</TextLink>
    </Card>
  );

  const signIn = () => {
    const given = token || key.take();
    if (!given) return false;
    return press(async () => {
      const { name } = await call("auth.use_link", { token: given });
      forgetLink("/link");
      navigate("/link", { replace: true, state: { name } });
    }, (error) => {
      if (!(error instanceof ApiError && (error.code === "not_found" || error.code === "gone"))) return false;
      if (token) { setEnded(token); forgetLink("/link"); }
      else key.refuse();
      return true;
    });
  };
  return (
    <Card title={!token && cloudflare ? "Sign in with a rescue key" : "Sign in on this device"} text={
      token ? "This link works once, and only for a short time."
        : cloudflare ? "For a server admin who lost their passkey. Anyone else: ask a server admin for a sign-in link."
        : <>Run this server? Run{"\u00a0"}<Command>{"sign-in-link <handle>"}</Command> on the server and open the link it prints.</>
    }>
      {!token && cloudflare && (
        <KeySteps>
          <li>Type your handle and press Make rescue key. You have 10 minutes from now.</li>
          <li>In Cloudflare, open this Worker, then Settings, then Variables and Secrets. Add a secret named <Code>MOOT_RESCUE_KEY</Code>. Paste the long text from Copy Worker secret and press Deploy.</li>
          <li>Press Copy key for moot and paste the rescue key below. It works once.</li>
        </KeySteps>
      )}
      <Form onSubmit={signIn} className="flex flex-col gap-4">
        {notice}
        {!token && key.field}
        <Submit busy={busy} disabled={waits}>Sign in on this device</Submit>
      </Form>
      {!token && (
        <div className="mt-6 flex flex-col gap-3 text-sm text-pretty text-muted-foreground">
          {cloudflare ? <p><TextLink href="/login">Go to sign in</TextLink></p> : <p>Don’t run this server? Ask a server admin for a sign-in link.</p>}
          {deployment && (
            <p className="text-xs">
              <span className="mb-1 block">Running version. It changes after you deploy.</span>
              <Code>{deployment}</Code>
            </p>
          )}
        </div>
      )}
    </Card>
  );
}

/** Whoever came in with a link has no other way back yet. */
function NewPasskey({ name }: { name: string }) {
  const navigate = useNavigate(), { press, busy, waits, notice } = usePress(), goOn = () => navigate("/", { replace: true });
  useAccount(); // the notifications of whoever was signed in here before end now, also when this page is as far as it goes
  const make = () => press(async (asking) => {
    await call("passkey.finish", await asking(makePasskey(await call("passkey.start", {}))));
    goOn();
  });
  return (
    <Card title={`You’re signed in, ${name.split(" ")[0]}`} text="Make a passkey, so that you can sign in here again.">
      <Form onSubmit={make} className="flex flex-col gap-4">
        {notice}
        <Submit busy={busy} disabled={waits} beside={<Button size="lg" onClick={goOn}>Not on this device</Button>}>Make a passkey</Submit>
      </Form>
    </Card>
  );
}
