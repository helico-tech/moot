import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { useLocation, useNavigate } from "react-router";
import { ApiError, call, words } from "@/api/client";
import { INFO } from "@/api/events";
import { useServer } from "@/app/server";
import { Button } from "@/components/ui/button";
import { Code } from "@/components/ui/code";
import { Field, Form } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { Input } from "@/components/ui/input";
import { PasswordInput } from "@/components/ui/password-input";
import { handleFrom } from "@/lib/handle";
import { Card } from "./Card";

const NEW_LINK = <>Run <Code>moot setup-link</Code> on the server for a new one.</>;

/** `/setup#<token>`: whoever runs the server names the workspace, and is its owner. */
export function Setup() {
  const navigate = useNavigate(), { hash } = useLocation(), { needsSetup, isPending } = useServer();
  const [token, setToken] = useState(hash.slice(1)), [refused, setRefused] = useState(false);
  // Whoever has the link owns the server: it stays neither in the address bar nor in the browser's history. A second link, in the same tab, starts over.
  useEffect(() => {
    if (!hash) return;
    setToken(hash.slice(1));
    setRefused(false);
    navigate("/setup", { replace: true });
  }, [hash, navigate]);

  if (isPending) return null;
  if (needsSetup === false) return <Card title="moot is already set up"><Button variant="primary" size="lg" className="w-full" onClick={() => navigate("/")}>Sign in</Button></Card>;
  if (refused) return <Card title="This setup link doesn’t work" text={NEW_LINK} />;
  if (!token) return <Card title="Open the setup link" text={<>The server printed it when it started. {NEW_LINK}</>} />;
  return (
    <Card title="Set up moot" text="Name your workspace and make your account. You can change both later.">
      <SetupForm token={token} onRefused={() => setRefused(true)} />
    </Card>
  );
}

type Wrong = Partial<Record<"workspace_name" | "name" | "handle" | "password", string>>;

function SetupForm({ token, onRefused }: { token: string; onRefused: () => void }) {
  const navigate = useNavigate(), qc = useQueryClient(), { minPassword } = useServer();
  const [workspace, setWorkspace] = useState(""), [name, setName] = useState("");
  const [typed, setTyped] = useState<string>(), [password, setPassword] = useState("");
  const [wrong, setWrong] = useState<Wrong>({}), [failure, setFailure] = useState<string>(), [sending, setSending] = useState(false);
  const handle = typed ?? handleFrom(name);

  const start = async () => {
    // All that is missing at once. The server says one thing at a time, and it knows the rest of the rules.
    const missing: Wrong = {};
    if (!workspace.trim()) missing.workspace_name = "Enter a name.";
    if (!name.trim()) missing.name = "Enter a name.";
    if (!handle.trim()) missing.handle = "Enter a handle.";
    if (minPassword && [...password].length < minPassword) missing.password = `Use at least ${minPassword} characters.`;
    setWrong(missing);
    setFailure(undefined);
    if (Object.keys(missing).length > 0) return false;

    setSending(true);
    try {
      await call("setup.complete", { token, workspace_name: workspace, name, handle, password });
    } catch (error) {
      setSending(false);
      if (error instanceof ApiError && error.code === "not_found") onRefused();
      else if (error instanceof ApiError && error.code === "conflict") void qc.invalidateQueries({ queryKey: INFO }); // somebody else was first
      else if (error instanceof ApiError && error.field) setWrong({ [error.field]: error.message });
      else setFailure(words(error));
      return false;
    }
    qc.removeQueries({ queryKey: INFO }); // it has a name now
    navigate("/c/general", { replace: true });
    return true;
  };

  return (
    <Form onSubmit={start} className="flex flex-col gap-4">
      {failure && <FormNotice kind="error">{failure}</FormNotice>}
      <Field label="Workspace name" error={wrong.workspace_name}>
        <Input size="lg" autoFocus autoComplete="organization" value={workspace} onValueChange={setWorkspace} />
      </Field>
      <Field label="Your name" error={wrong.name}>
        <Input size="lg" autoComplete="name" value={name} onValueChange={setName} />
      </Field>
      <Field label="Handle" hint={`People use it to mention you: @${handle.replace("@", "").toLowerCase() || "mia"}`} error={wrong.handle}>
        <Input size="lg" prefix="@" autoComplete="username" autoCapitalize="none" spellCheck={false} value={handle} onValueChange={setTyped} />
      </Field>
      <Field label="Password" hint={minPassword && `At least ${minPassword} characters.`} error={wrong.password}>
        <PasswordInput size="lg" autoComplete="new-password" value={password} onValueChange={setPassword} />
      </Field>
      <Button type="submit" variant="primary" size="lg" loading={sending} className="mt-2 w-full">Start moot</Button>
    </Form>
  );
}
