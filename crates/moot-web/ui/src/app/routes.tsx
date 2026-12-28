import { createRoutesFromElements, matchRoutes, Navigate, Route, Routes, useLocation } from "react-router";
import type { Input } from "@/api/client";
import { ListSkeleton } from "@/components/ui/list-row";
import { CardSkeleton } from "@/features/auth/Card";
import { Allow, Invite, Link, Login, Setup } from "@/features/auth/pages";
import { Channels } from "@/features/channels/Channels";
import { Conversation } from "@/features/conversation/Conversation";
import { PeoplePane } from "@/features/people/PeoplePane";
import { Profile } from "@/features/people/Profile";
import { Actions as ServerActions, ACTIONS as SERVER_ACTIONS, Health, HEALTH, People as Accounts, PEOPLE, Tokens as ServerTokens, Workspaces, WORKSPACES } from "@/features/server/pages";
import { Search, SEARCH } from "@/features/search/pages";
import { SearchSkeleton } from "@/features/search/SearchSkeleton";
import { BotsSkeleton } from "@/features/settings/BotsSkeleton";
import { FormSkeleton, NotificationsSkeleton } from "@/features/settings/FormSkeleton";
import { InvitesSkeleton } from "@/features/settings/InvitesSkeleton";
import { TokensLoading } from "@/features/settings/TokensSkeleton";
import { WebhooksSkeleton } from "@/features/settings/WebhooksSkeleton";
import { Account, ACCOUNT, Actions, ACTIONS, Bots, BOTS, Invites, INVITES, Notifications, NOTIFICATIONS, OF_SERVER, People as Everyone, PEOPLE as EVERYONE, Profile as ProfileSettings, PROFILE, Settings, SETTINGS, Tokens, TOKENS, Webhooks, WEBHOOKS, WORKSPACE, Workspace } from "@/features/settings/pages";
import { Thread } from "@/features/thread/Thread";
import { base } from "@/lib/address";
import { usePhone } from "@/lib/phone";
import { Guarded } from "./Guarded";
import { Home } from "./Home";
import { NoPage, NotFound } from "./NotFound";
import { HOME, Page } from "./Page";
import { late, Pane } from "./Pane";
import { PressedNotification } from "./push";
import { Router } from "./Router";
import { Admins, Booted, Shell } from "./Shell";

const Entrance = late(() => import("./Entrance"));
const ServerShell = late(() => import("./ServerShell"));
const Controls = late(() => import("@/features/kit/Controls"));
const Dialogs = late(() => import("@/features/kit/Dialogs"));
const Foundations = late(() => import("@/features/kit/Foundations"));
const Lists = late(() => import("@/features/kit/Lists"));
const KitMessages = late(() => import("@/features/kit/Messages"));
const Overlays = late(() => import("@/features/kit/Overlays"));

/** The pages of the server. */
export const OfServer = () => (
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
    <Route path="/account/allow" element={<Allow />} />
    <Route path="/" element={<Entrance />} />
    <Route element={<ServerShell />}>
      <Route path="/server" element={<Navigate to={WORKSPACES.to} replace />} />
      <Route path={WORKSPACES.to} element={<Workspaces />} />
      <Route path={PEOPLE.to} element={<Accounts />} />
      <Route path={HEALTH.to} element={<Health />} />
      <Route path={SERVER_ACTIONS.to} element={<ServerActions />} />
      <Route path="/server/*" element={<NoPage />} />
      <Route path={OF_SERVER.to} element={<ServerTokens />} />
    </Route>
    <Route path="*" element={<NoPage />} />
  </Routes>
);

/** `/settings`: the list on a phone, and the first page in a wider window, which has the list beside it. */
function AllSettings() {
  const { state } = useLocation();
  if (!usePhone()) return <Navigate to={PROFILE.to} replace state={state} />;
  return <Page title="Settings" back={HOME} loading={<ListSkeleton rows={3} className="px-2 py-4" />}><Settings /></Page>;
}

/** `/settings/profile`: "Set a status" and "Edit profile" lead there too, and then the arrow leads back to where one pressed that. */
function ProfilePage() {
  const from = (useLocation().state as { from?: string } | null)?.from;
  const back = !from || from.startsWith(SETTINGS.to) ? SETTINGS : from === HOME.to ? HOME : { label: "Back", to: from };
  return <Page title={PROFILE.name} back={back} loading={<FormSkeleton picture />}><ProfileSettings /></Page>;
}

/** Those of a workspace. Their addresses leave out the workspace's own, which the router puts in front. */
export const OfWorkspace = () => (
  <Routes>
    <Route path="/invite" element={<Pane whole loading={<CardSkeleton />}><Invite /></Pane>} />
    <Route element={<Shell />}>
      <Route element={<Booted />}>
        <Route path="/" element={<Home />} />
        <Route path="/c/:channel" element={<Conversation />}>
          <Route path="people" element={<PeoplePane />} />
          <Route path="t/:root" element={<Thread />} />
          <Route path="u/:user" element={<Profile />} />
        </Route>
        <Route path="/channels" element={<Channels />} />
        <Route path={SEARCH} element={<Page title="Search" back={HOME} loading={<SearchSkeleton />}><Search /></Page>} />
        <Route path={SETTINGS.to} element={<AllSettings />} />
        <Route path={PROFILE.to} element={<ProfilePage />} />
        <Route path={ACCOUNT.to} element={<Page title={ACCOUNT.name} back={SETTINGS} loading={<FormSkeleton />}><Account /></Page>} />
        <Route path={NOTIFICATIONS.to} element={<Page title={NOTIFICATIONS.name} back={SETTINGS} loading={<NotificationsSkeleton />}><Notifications /></Page>} />
        <Route path={TOKENS.to} element={<Page title={TOKENS.name} back={SETTINGS} loading={<TokensLoading />}><Tokens /></Page>} />
        <Route path={EVERYONE.to} element={<Page title={EVERYONE.name} back={SETTINGS} loading={<InvitesSkeleton face />}><Everyone /></Page>} />
        <Route path={INVITES.to} element={<Page title={INVITES.name} back={SETTINGS} loading={<InvitesSkeleton />}><Invites /></Page>} />
        <Route path="/files/*" element={<NotFound file />} />
        <Route element={<Admins />}>
          <Route path={BOTS.to} element={<Page title={BOTS.name} back={SETTINGS} loading={<BotsSkeleton />}><Bots /></Page>} />
          <Route path={WEBHOOKS.to} element={<Page title={WEBHOOKS.name} back={SETTINGS} loading={<WebhooksSkeleton />}><Webhooks /></Page>} />
          <Route path={ACTIONS.to} element={<Page title={ACTIONS.name} back={SETTINGS} loading={<ListSkeleton />}><Actions /></Page>} />
          <Route path={WORKSPACE.to} element={<Page title={WORKSPACE.name} back={SETTINGS} loading={<FormSkeleton />}><Workspace /></Page>} />
        </Route>
      </Route>
      <Route path="*" element={<NotFound />} />
    </Route>
  </Routes>
);

/** Only the patterns in the route table, never the address, search, or any of the matched values. */
export function pagePattern() {
  const at = base(), routes = createRoutesFromElements((at ? OfWorkspace() : OfServer()).props.children);
  const matches = matchRoutes(routes, location.pathname, at || "/");
  const parts = matches?.map(({ route }) => route.path).filter(Boolean) ?? [];
  return (`/${parts.join("/")}`.replace(/^\/\//, "/")) as Input<"client.report">["page"];
}

/** A page never goes from one to the other, or to another workspace, without being loaded again: `goTo`. */
export function Pages() {
  const at = base();
  return <Router basename={at || "/"}><Guarded><PressedNotification /><Pane whole>{at ? <OfWorkspace /> : <OfServer />}</Pane></Guarded></Router>;
}
