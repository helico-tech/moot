import { BrowserRouter, Navigate, Route, Routes } from "react-router";
import { CardSkeleton } from "@/features/auth/Card";
import { Invite, Link, Login, Setup } from "@/features/auth/pages";
import { Channels } from "@/features/channels/Channels";
import { Conversation } from "@/features/conversation/Conversation";
import { People } from "@/features/people/People";
import { Profile } from "@/features/people/Profile";
import { People as Accounts, Workspaces } from "@/features/server/pages";
import { BotsSkeleton } from "@/features/settings/BotsSkeleton";
import { FormSkeleton } from "@/features/settings/FormSkeleton";
import { InvitesSkeleton } from "@/features/settings/InvitesSkeleton";
import { TokensSkeleton } from "@/features/settings/TokensSkeleton";
import { WebhooksSkeleton } from "@/features/settings/WebhooksSkeleton";
import { Account, ACCOUNT, Bots, BOTS, DEVICE, Invites, INVITES, Settings, SETTINGS, Tokens, TOKENS, Webhooks, WEBHOOKS, WORKSPACE, Workspace } from "@/features/settings/pages";
import { Thread } from "@/features/thread/Thread";
import { base } from "@/lib/address";
import { Entrance } from "./Entrance";
import { Home } from "./Home";
import { NoPage, NotFound } from "./NotFound";
import { HOME, Page } from "./Page";
import { late, Pane } from "./Pane";
import { PEOPLE, ServerShell, WORKSPACES } from "./ServerShell";
import { Admins, Booted, Shell } from "./Shell";

const Controls = late(() => import("@/features/kit/Controls"));
const Dialogs = late(() => import("@/features/kit/Dialogs"));
const Foundations = late(() => import("@/features/kit/Foundations"));
const Lists = late(() => import("@/features/kit/Lists"));
const KitMessages = late(() => import("@/features/kit/Messages"));
const Overlays = late(() => import("@/features/kit/Overlays"));

/** The pages of the server. */
const OfServer = () => (
  <Routes>
    <Route path="/kit/foundations" element={<Foundations />} />
    <Route path="/kit/controls" element={<Controls />} />
    <Route path="/kit/lists" element={<Lists />} />
    <Route path="/kit/messages" element={<KitMessages />} />
    <Route path="/kit/overlays" element={<Overlays />} />
    <Route path="/kit/dialogs" element={<Dialogs />} />
    <Route path="/setup" element={<Setup />} />
    <Route path="/login" element={<Login />} />
    <Route path="/link" element={<Link />} />
    <Route path="/" element={<Entrance />} />
    <Route path="/server" element={<ServerShell />}>
      <Route index element={<Navigate to={WORKSPACES.to} replace />} />
      <Route path={WORKSPACES.to} element={<Workspaces />} />
      <Route path={PEOPLE.to} element={<Accounts />} />
      <Route path="*" element={<NoPage />} />
    </Route>
    <Route path="*" element={<NoPage />} />
  </Routes>
);

/** Those of a workspace. Their addresses leave out the workspace's own, which the router puts in front. */
const OfWorkspace = () => (
  <Routes>
    <Route path="/invite" element={<Pane whole loading={<CardSkeleton />}><Invite /></Pane>} />
    <Route element={<Shell />}>
      <Route element={<Booted />}>
        <Route path="/" element={<Home />} />
        <Route path="/c/:channel" element={<Conversation />}>
          <Route path="people" element={<People />} />
          <Route path="t/:root" element={<Thread />} />
          <Route path="u/:user" element={<Profile />} />
        </Route>
        <Route path="/channels" element={<Channels />} />
        <Route path={DEVICE.to} element={<Page title="Settings" back={HOME} loading={<FormSkeleton heading />}><Settings /></Page>} />
        <Route path={ACCOUNT.to} element={<Page title={ACCOUNT.name} back={SETTINGS} loading={<FormSkeleton />}><Account /></Page>} />
        <Route path={TOKENS.to} element={<Page title={TOKENS.name} back={SETTINGS} loading={<TokensSkeleton />}><Tokens /></Page>} />
        <Route path={INVITES.to} element={<Page title={INVITES.name} back={SETTINGS} loading={<InvitesSkeleton />}><Invites /></Page>} />
        <Route element={<Admins />}>
          <Route path={BOTS.to} element={<Page title={BOTS.name} back={SETTINGS} loading={<BotsSkeleton />}><Bots /></Page>} />
          <Route path={WEBHOOKS.to} element={<Page title={WEBHOOKS.name} back={SETTINGS} loading={<WebhooksSkeleton />}><Webhooks /></Page>} />
          <Route path={WORKSPACE.to} element={<Page title={WORKSPACE.name} back={SETTINGS} loading={<FormSkeleton />}><Workspace /></Page>} />
        </Route>
      </Route>
      <Route path="*" element={<NotFound />} />
    </Route>
  </Routes>
);

/** A page never goes from one to the other, or to another workspace, without being loaded again: `goTo`. */
export function Pages() {
  const at = base();
  // No transitions: until React comes to one, the page that somebody has left stays, and what comes in there counts as read.
  return <BrowserRouter basename={at || "/"} useTransitions={false}><Pane whole>{at ? <OfWorkspace /> : <OfServer />}</Pane></BrowserRouter>;
}
