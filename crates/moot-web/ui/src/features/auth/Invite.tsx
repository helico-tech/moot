import { useQuery } from "@tanstack/react-query";
import { type MouseEvent, useState } from "react";
import { useNavigate } from "react-router";
import { ApiError, call, words } from "@/api/client";
import type { Way } from "@/app/boot";
import { Button } from "@/components/ui/button";
import { base, goTo } from "@/lib/address";
import { AccountForm } from "./AccountForm";
import { Card, CardSkeleton } from "./Card";
import { useToken } from "./token";

/** Who is signed in and in this workspace, and what it is called, or `null`: the browser alone cannot tell. */
const whoIsHere = (signal: AbortSignal) => call("client.boot", {}, signal).then(({ me, workspace }) => ({ name: me.user.name, workspace: workspace.name }), (error: unknown) => {
  if (error instanceof ApiError && (error.status === 401 || error.status === 404)) return null;
  throw error;
});

/** Whether this link lets nobody in, now or later. */
const isOver = (error: unknown) => error instanceof ApiError && (error.code === "gone" || error.code === "not_found");

/** `/invite#<token>`: whoever was sent the link makes an account, and is in. */
export function Invite() {
  const navigate = useNavigate(), token = useToken("/invite");
  const here = useQuery({ queryKey: ["who is here"], queryFn: ({ signal }) => whoIsHere(signal), gcTime: 0 });
  const { data: invite, error, isFetching, refetch } = useQuery({
    queryKey: ["invite.show", token], queryFn: ({ signal }) => call("invite.show", { token }, signal), enabled: token !== "", staleTime: Infinity, gcTime: 0,
  });
  const [over, setOver] = useState<{ token: string; why: string }>(); // while they typed

  const waits = here.isPending;
  if (!waits && here.data) return (
    <Card title={`You’re already in ${here.data.workspace}`} text={`You’re signed in as ${here.data.name}.`}>
      <Button variant="primary" size="lg" className="w-full" onClick={() => navigate("/")}>Open moot</Button>
    </Card>
  );
  if (!token) return waits ? <CardSkeleton /> : <Card title="Open the invite link" text="It is in the message that somebody sent you. Ask them for a new one if it is gone." />;
  const why = over?.token === token ? over.why : isOver(error) && words(error);
  if (why && !waits) return <Card title={why.replace(/\.$/, "")} text="Ask the person who sent it for a new one." />;
  if (error && !waits) return (
    <Card title="Can’t open this invite" text={words(error)}>
      <Button size="lg" className="w-full" loading={isFetching} onClick={() => void refetch()}>Try again</Button>
    </Card>
  );
  if (!invite || waits) return <CardSkeleton />;

  const stopped = (error: ApiError) => {
    if (isOver(error)) setOver({ token, why: error.message });
    return isOver(error);
  };
  /** And back to here: the tab keeps the token. */
  const signIn = (event: MouseEvent) => {
    event.preventDefault();
    goTo("/login", { from: `${base()}/invite`, why: "nobody" } satisfies Way, true);
  };
  return (
    <Card title={`Join ${invite.workspace_name}`} text={invite.invited_by && `${invite.invited_by} invited you to the team chat.`}>
      <AccountForm key={token} page="/invite" start={({ name, handle }) => call("invite.start", { token, name, handle })} finish={(passkey) => call("invite.finish", passkey).then(base)} stopped={stopped} />
      <p className="mt-6 flex items-center gap-1 text-sm text-muted-foreground max-sm:mt-3">
        Already have an account?
        <a href="/login" onClick={signIn} className="flex min-h-6 items-center rounded-sm text-link underline underline-offset-2 max-sm:min-h-11">Sign in</a>
      </p>
    </Card>
  );
}
