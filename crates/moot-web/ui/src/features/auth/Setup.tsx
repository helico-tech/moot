import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useNavigate } from "react-router";
import { type ApiError, call } from "@/api/client";
import { INFO } from "@/api/events";
import { useServer } from "@/app/server";
import { Button } from "@/components/ui/button";
import { Code } from "@/components/ui/code";
import { AccountForm } from "./AccountForm";
import { Card } from "./Card";
import { useToken } from "./token";

const NEW_LINK = <>Run{"\u00a0"}<Code>moot setup-link</Code> on the server for a new one.</>;

/** `/setup#<token>`: whoever runs the server names the workspace, and is its owner. */
export function Setup() {
  const navigate = useNavigate(), qc = useQueryClient(), { needsSetup, isPending } = useServer();
  const token = useToken("/setup"), [refused, setRefused] = useState<string>();

  const stopped = ({ code }: ApiError) => {
    if (code === "not_found") setRefused(token);
    else if (code === "conflict") void qc.invalidateQueries({ queryKey: INFO }); // somebody else was first
    else return false;
    return true;
  };

  if (isPending) return null;
  if (needsSetup === false) return <Card title="moot is already set up"><Button variant="primary" size="lg" className="w-full" onClick={() => navigate("/")}>Sign in</Button></Card>;
  if (!token) return <Card title="Open the setup link" text={<>The server printed it when it started. {NEW_LINK}</>} />;
  if (refused === token) return <Card title="This setup link doesn’t work" text={NEW_LINK} />;
  return (
    <Card title="Set up moot" text="Name your workspace and make your account. You can change the workspace’s name later.">
      <AccountForm page="/setup" workspace button="Start moot" send={({ workspace, ...you }) => call("setup.complete", { token, workspace_name: workspace, ...you })} stopped={stopped} />
    </Card>
  );
}
