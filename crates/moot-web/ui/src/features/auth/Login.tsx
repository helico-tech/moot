import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useLocation, useNavigate } from "react-router";
import { ApiError, call, words } from "@/api/client";
import { INFO } from "@/api/events";
import type { Way } from "@/app/boot";
import { useServer } from "@/app/server";
import { Code } from "@/components/ui/code";
import { Field, Form } from "@/components/ui/field";
import { FormNotice } from "@/components/ui/form-notice";
import { Input } from "@/components/ui/input";
import { PasswordInput } from "@/components/ui/password-input";
import { Card, Submit } from "./Card";

/** Where everybody goes who is not signed in. */
export function Login() {
  const { name, needsSetup, isPending } = useServer(), qc = useQueryClient();
  // Whatever was read is nothing for the next one who signs in here.
  useEffect(() => qc.removeQueries({ predicate: ({ queryKey }) => queryKey[0] !== INFO[0] }), [qc]);
  if (isPending) return null;
  if (needsSetup) return <Card title="This server isn’t set up yet" text={<>Open the setup link it printed, or run <Code>moot setup-link</Code>.</>} />;
  return <Card title={`Sign in to ${name}`}><SignIn /></Card>;
}

const WHY: Partial<Record<Way["why"], string>> = {
  "signed out": "You were signed out. Sign in to go on.",
  deactivated: "This account is deactivated. Ask an admin.",
};

function SignIn() {
  const navigate = useNavigate(), way = useLocation().state as Way | null, why = way && WHY[way.why];
  const [handle, setHandle] = useState(""), [password, setPassword] = useState(""), passwordField = useRef<HTMLInputElement>(null);
  const [missing, setMissing] = useState<{ handle?: string; password?: string }>({}), [sending, setSending] = useState(false);
  // `times`: the same words again are said again.
  const [failure, setFailure] = useState<{ text: string; times: number }>(), [wait, setWait] = useState<number>();

  useEffect(() => {
    if (!wait) return;
    const over = setTimeout(() => { setWait(undefined); setFailure(undefined); }, wait * 1000);
    return () => clearTimeout(over);
  }, [wait]);

  const signIn = async () => {
    if (wait) return false;
    const missing = { handle: handle.trim() ? undefined : "Enter a handle.", password: password ? undefined : "Enter a password." };
    setMissing(missing);
    if (missing.handle || missing.password) return false;

    setSending(true);
    try {
      await call("auth.login", { handle, password });
    } catch (error) {
      setSending(false);
      setFailure((before) => ({ text: words(error), times: (before?.times ?? 0) + 1 }));
      if (error instanceof ApiError && error.code === "unauthorized") {
        setPassword("");
        passwordField.current?.focus();
      } else if (error instanceof ApiError && error.retryAfter) setWait(error.retryAfter);
      return false;
    }
    navigate(way?.from ?? "/", { replace: true });
    return true;
  };

  return (
    <>
      <Form onSubmit={signIn} className="flex flex-col gap-4">
        {failure ? <FormNotice key={failure.times} kind="error">{failure.text}</FormNotice> : why && <FormNotice>{why}</FormNotice>}
        <Field label="Handle" error={missing.handle}>
          <Input size="lg" autoFocus prefix="@" autoComplete="username" autoCapitalize="none" spellCheck={false} value={handle} onValueChange={setHandle} />
        </Field>
        <Field label="Password" error={missing.password}>
          <PasswordInput ref={passwordField} size="lg" autoComplete="current-password" value={password} onValueChange={setPassword} />
        </Field>
        <Submit loading={sending} disabled={wait !== undefined}>Sign in</Submit>
      </Form>
      <p className="mt-6 text-sm text-muted-foreground">New here? Ask for an invite.</p>
    </>
  );
}
