import { useLocation } from "react-router";
import { call } from "@/api/client";
import { Page } from "@/app/Page";
import { useMine, wayBack } from "@/app/ServerShell";
import { WORKSPACES } from "@/features/server/pages";
import { type Place, TokenList } from "@/features/settings/Tokens";

const about = "A token lets the command line or an agent act as you at the server. It opens no workspace.";
const place = (admin: boolean): Place => ({
  key: ["account.list_tokens"], about, short: "It opens no workspace.", empty: about, address: location.origin,
  levels: [
    { value: "read", label: "Read", hint: "Look at your account, your passkeys and where you are signed in" },
    { value: "write", label: "Write", hint: "Also change your handle, and name your passkeys" },
    { value: "manage", label: "Manage", hint: `Do everything that you may do${admin ? ", also with workspaces and people" : ""}. For the big things it still asks you` },
  ],
  list: (signal) => call("account.list_tokens", {}, signal), create: (one) => call("account.create_token", one), revoke: (token_id) => call("account.revoke_token", { token_id, sure: true }),
});

/** `/account/tokens`: what lets a program act as whoever is here, at the server. For everybody with an account. */
export default function Tokens() {
  const mine = useMine(), from = (useLocation().state as { from?: string } | null)?.from;
  return (
    <Page title="Access tokens of the server" back={from === WORKSPACES.to ? { label: "Back to workspaces", to: from } : wayBack(mine)}>
      <TokenList of={place(mine.account.server_admin)} />
    </Page>
  );
}
