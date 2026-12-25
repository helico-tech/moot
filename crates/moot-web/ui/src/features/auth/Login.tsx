import { useServer } from "@/app/server";
import { Code } from "@/components/ui/code";
import { Card } from "./Card";

/** Where everybody goes who is not signed in. */
export function Login() {
  const { name, needsSetup, isPending } = useServer();
  if (isPending) return null;
  if (needsSetup) return <Card title="This server isn’t set up yet" text={<>Open the setup link it printed, or run <Code>moot setup-link</Code>.</>} />;
  // shortcut: no form, so nobody gets in here; M1-02 builds it.
  return <Card title={`Sign in to ${name}`} />;
}
