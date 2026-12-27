import { useState } from "react";
import { useLocation, useNavigate } from "react-router";
import { ApiError, call } from "@/api/client";
import { makePasskey } from "@/api/passkey";
import { useAccount } from "@/app/account";
import { Button } from "@/components/ui/button";
import { Form } from "@/components/ui/field";
import { Card, Submit } from "./Card";
import { usePress } from "./press";
import { forgetLink, useToken } from "./token";

/** `/link#<token>`: signs this browser in, once. It cannot say how long: 10 minutes when a program asked for the link, and else an hour. It is only used up by a press: a program that looks at links in messages opens the page too. */
export function Link() {
  const token = useToken("/link"), navigate = useNavigate(), [ended, setEnded] = useState<string>(), { press, busy, waits, notice } = usePress();
  const name = (useLocation().state as { name?: string } | null)?.name; // in the browser's history, so that a reload finds it
  if (name) return <NewPasskey name={name} />;
  if (!token || ended === token) return <Card title="This link doesn’t work any more" text="It works once, and only for a short time. Make a new one where you are signed in, or ask a server admin." />;

  const signIn = () => press(async () => {
    const { name } = await call("auth.use_link", { token });
    forgetLink("/link");
    navigate("/link", { replace: true, state: { name } });
  }, (error) => {
    const over = error instanceof ApiError && (error.code === "not_found" || error.code === "gone");
    if (over) { setEnded(token); forgetLink("/link"); }
    return over;
  });
  return (
    <Card title="Sign in on this device" text="This link works once, and only for a short time.">
      <Form onSubmit={signIn} className="flex flex-col gap-4">
        {notice}
        <Submit busy={busy} disabled={waits}>Sign in on this device</Submit>
      </Form>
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
