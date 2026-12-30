import { useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { useNavigate } from "react-router";
import { type ApiError, call } from "@/api/client";
import { INFO, useServer } from "@/app/server";
import { Button } from "@/components/ui/button";
import { Code } from "@/components/ui/code";
import { Form } from "@/components/ui/field";
import { keepInTab } from "@/lib/tab";
import { AccountForm } from "./AccountForm";
import { Card, Submit } from "./Card";
import { useOperatorKey } from "./OperatorKey";
import { Command } from "./Passkeys";
import { nameIn, useToken } from "./token";

/** `/setup#<token>`: whoever runs the server names the workspace, and is its owner. */
export function Setup() {
  const navigate = useNavigate(), { needsSetup, cloudflare } = useServer();
  const token = useToken("/setup");
  if (needsSetup === false) return <Card title="moot is already set up"><Button variant="primary" size="lg" className="w-full" onClick={() => navigate("/")}>Sign in</Button></Card>;
  return <FirstAccount key={token} token={token} cloudflare={cloudflare} />;
}

function FirstAccount({ token, cloudflare }: { token: string; cloudflare?: boolean }) {
  const qc = useQueryClient(), [refused, setRefused] = useState(false);
  const key = useOperatorKey("setup"), held = useRef(""), [step, setStep] = useState<"choose" | "enter" | "ready" | "retry">("choose");
  const next = () => {
    held.current = key.take() ?? "";
    if (!held.current) return false;
    setStep("ready");
    return true;
  };
  const take = () => {
    const value = held.current || key.take();
    held.current = "";
    setStep("retry");
    return value;
  };

  const stopped = ({ code }: ApiError) => {
    if (code === "not_found") {
      if (token) {
        keepInTab(nameIn("/setup", "token"), ""); // do not let an old link hide key entry on the next visit
        setRefused(true);
      } else key.refuse();
    } else if (code === "conflict") void qc.invalidateQueries({ queryKey: INFO }); // somebody else was first
    else return false;
    return true;
  };

  if (!token && step === "choose") return (
    <Card title={cloudflare === false ? "Open the setup link" : "Set up moot"} text={
      cloudflare ? <>Add <Code>MOOT_SETUP_KEY</Code> as a secret in your Worker’s Cloudflare settings.</>
        : cloudflare === false ? <>Run{"\u00a0"}<Command>setup-link</Command> on the server. It prints the link.</>
        : "Use the setup key from your deployment, or open the link from the server."
    }>
      <Button size="lg" className="w-full" onClick={() => setStep("enter")}>Use a setup key</Button>
    </Card>
  );
  if (!token && step === "enter") return (
    <Card title="Set up moot" text="Use the key you set when you deployed moot.">
      <Form onSubmit={next} className="flex flex-col gap-4">
        {key.field}
        <Submit>Continue</Submit>
      </Form>
    </Card>
  );
  if (refused) return <Card title="This setup link doesn’t work" text={
    cloudflare ? "Reload this page and use your Cloudflare setup key."
      : cloudflare === false ? <>Run{"\u00a0"}<Command>setup-link</Command> on the server for a new one.</>
      : "Ask whoever runs the server for new setup instructions."
  } />;
  return (
    <Card title="Set up moot" text="Name your first workspace and make your account. The address can’t be changed later.">
      <AccountForm
        page="/setup"
        workspace
        setupKey={token ? undefined : { field: step === "retry" && key.field, take }}
        start={({ workspace, address, ...you }, pasted) => call("setup.start", { token: pasted ?? token, workspace_name: workspace, workspace_address: address, ...you })}
        finish={(passkey) => call("setup.finish", passkey).then((made) => `/${made.workspace.address}`)}
        stopped={stopped}
      />
    </Card>
  );
}
