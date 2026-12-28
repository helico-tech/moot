import { useQuery } from "@tanstack/react-query";
import { type MouseEvent, useState } from "react";
import { useNavigate } from "react-router";
import { ApiError, call, words } from "@/api/client";
import { said } from "@/api/failed";
import type { Way } from "@/app/boot";
import { useServer } from "@/app/server";
import { Button } from "@/components/ui/button";
import { Form } from "@/components/ui/field";
import { base, goTo } from "@/lib/address";
import { AccountForm } from "./AccountForm";
import { Card, CardSkeleton, Submit } from "./Card";
import { usePress } from "./press";
import { NotYou } from "./SignOut";
import { forgetLink, useToken } from "./token";

const isSignedOut = (error: unknown) => error instanceof ApiError && error.status === 401;

/** Who is signed in, and what this workspace is called when they are in it. `null`: nobody is. The browser alone cannot tell. */
const whoIsHere = (signal: AbortSignal) => call("account.show", {}, signal).then(({ account, workspaces }) => (
  { name: account.name, workspace: workspaces.find(({ address, deleted_at }) => `/${address}` === base() && deleted_at === null)?.name }
), (error: unknown) => {
  if (isSignedOut(error)) return null;
  throw error;
});

/** The whole link, as it was sent: with it the server knows the workspace, for a page as for a command. */
const linkOf = (token: string) => `${location.origin}${base()}/invite#${token}`;

/** Whether this link lets nobody in, now or later. */
const isOver = (error: unknown) => error instanceof ApiError && (error.code === "gone" || error.code === "not_found");

/** `/invite#<token>`: whoever was sent the link is in with one press, or makes an account first. */
export function Invite() {
  const navigate = useNavigate(), token = useToken("/invite"), { provider } = useServer();
  const here = useQuery({ queryKey: ["who is here"], queryFn: ({ signal }) => whoIsHere(signal), gcTime: 0 });
  const { data: invite, error, isFetching, refetch } = useQuery({
    queryKey: ["invite.show", token], queryFn: ({ signal }) => call("invite.show", { url: linkOf(token) }, signal), enabled: token !== "", staleTime: Infinity, gcTime: 0,
  });
  const [over, setOver] = useState<{ token: string; why: string }>(); // while they typed

  const waits = here.isPending;
  if (here.data?.workspace) return (
    <Card title={`You’re already in ${here.data.workspace}`} text={`You’re signed in as ${here.data.name}.`}>
      <Button variant="primary" size="lg" className="w-full" onClick={() => navigate("/")}>Open moot</Button>
    </Card>
  );
  if (!token) return waits ? <CardSkeleton /> : <Card title="Open the invite link" text="It is in the message that somebody sent you. Ask them for a new one if it is gone." />;
  const why = over?.token === token ? over.why : isOver(error) && words(error);
  if (why && !waits) return <Card title={why.replace(/\.$/, "")} text="Ask the person who sent it for a new one." />;
  const failure = here.isLoadingError ? here.error : error;
  if (failure && !waits) return (
    <Card title="Can’t open this invite" text={said(failure)}>
      <Button size="lg" className="w-full" loading={isFetching || here.isFetching} onClick={() => { if (here.isLoadingError) void here.refetch(); if (error) void refetch(); }}>Try again</Button>
    </Card>
  );
  if (!invite || waits) return <CardSkeleton />;
  if (here.data && invite.me === "out") return <Card title="You were taken out of this workspace" text="Ask an admin to let you back in." />;

  const stopped = (error: ApiError) => {
    if (isOver(error)) setOver({ token, why: error.message });
    return isOver(error);
  };
  /** And back to here: the tab keeps the token. */
  const signIn = (event: MouseEvent) => {
    event.preventDefault();
    goTo("/login", { from: `${base()}/invite`, why: "nobody" } satisfies Way, true);
  };
  const by = invite.invited_by_name && `${invite.invited_by_name} invited you to the team chat.`;
  if (here.data) return (
    <Card title={`Join ${invite.workspace_name}`} text={by}>
      <Join token={token} name={here.data.name} refused={(error) => {
        if (isSignedOut(error)) void here.refetch(); // since the page came
        return isSignedOut(error) || stopped(error);
      }} />
    </Card>
  );
  return (
    <Card title={`Join ${invite.workspace_name}`} text={by}>
      <AccountForm
        key={token}
        page="/invite"
        start={({ name, handle }) => call("invite.start", { token, name, handle })}
        finish={(passkey) => call("invite.finish", passkey).then(base)}
        provider={provider === undefined ? undefined : { name: provider, start: ({ name, handle }) => call("invite.use_provider", { token, name, handle }) }}
        stopped={stopped}
      />
      <p className="mt-6 flex items-center gap-1 text-sm text-muted-foreground max-sm:mt-3">
        Already have an account?
        <a href="/login" onClick={signIn} className="flex min-h-6 items-center rounded-sm text-link underline underline-offset-2 max-sm:min-h-11">Sign in</a>
      </p>
    </Card>
  );
}

type JoinProps = {
  token: string;
  /** Who is signed in. */
  name: string;
  /** Whether the page now says something else in the place of this. */
  refused: (error: ApiError) => boolean;
};

/** Whoever has an account joins with that: nothing to type, and no second one. */
function Join({ token, name, refused }: JoinProps) {
  const { press, busy, waits, notice } = usePress();
  const join = () => press(async () => {
    await call("invite.join", { url: linkOf(token) });
    forgetLink("/invite");
    goTo(`${base()}/c/general`);
  }, (error) => error instanceof ApiError && refused(error));
  return (
    <>
      <Form onSubmit={join} className="flex flex-col gap-4">
        {notice}
        <p className="text-sm wrap-anywhere">You’re signed in as {name}.</p>
        <Submit busy={busy} disabled={waits}>Join</Submit>
      </Form>
      <NotYou />
    </>
  );
}
