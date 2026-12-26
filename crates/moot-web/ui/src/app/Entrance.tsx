import { useQuery } from "@tanstack/react-query";
import { useEffect } from "react";
import { Navigate } from "react-router";
import { ApiError, call } from "@/api/client";
import { Button } from "@/components/ui/button";
import { Card } from "@/features/auth/Card";
import { goTo } from "@/lib/address";
import { lastWorkspace } from "@/lib/kept";

/** `/`: on to the workspace that this browser had last, or else to the first one. */
export function Entrance() {
  const { data, error, isFetching, refetch } = useQuery({ queryKey: ["account.show"], queryFn: ({ signal }) => call("account.show", {}, signal), gcTime: 0 });
  const workspaces = data?.workspaces.items, last = data && lastWorkspace(data.account.id);
  const to = (workspaces?.find(({ address }) => address === last) ?? workspaces?.[0])?.address;
  useEffect(() => { if (to) goTo(`/${to}`); }, [to]);

  if (error instanceof ApiError && error.status === 401) return <Navigate to="/login" replace />;
  if (error) return <Card title="Can’t load your messages" text="moot didn’t answer. Check your connection and try again."><Button size="lg" className="w-full" loading={isFetching} onClick={() => void refetch()}>Try again</Button></Card>;
  if (!workspaces || to) return null;
  return (
    <Card title="You’re in no workspace" text="Ask somebody for an invite.">
      <Button size="lg" className="w-full" onClick={() => void call("auth.logout", {}).then(() => goTo("/login"), () => void refetch())}>Sign out</Button>
    </Card>
  );
}

/** In place of a workspace that is not there for you. The server does not say which of the two it is. */
export const NoWorkspace = () => (
  <Card title="There’s no workspace here for you" text="The address may be wrong, or you were taken out of it.">
    <Button variant="primary" size="lg" className="w-full" onClick={() => goTo("/")}>Go to your workspaces</Button>
  </Card>
);
