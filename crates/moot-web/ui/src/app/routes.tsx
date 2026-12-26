import { BrowserRouter, Route, Routes } from "react-router";
import { Invite } from "@/features/auth/Invite";
import { Login } from "@/features/auth/Login";
import { Setup } from "@/features/auth/Setup";
import { Channels } from "@/features/channels/Channels";
import { Conversation } from "@/features/conversation/Conversation";
import { People } from "@/features/people/People";
import { Profile } from "@/features/people/Profile";
import { FormSkeleton } from "@/features/settings/FormSkeleton";
import { InvitesSkeleton } from "@/features/settings/InvitesSkeleton";
import { DEVICE, Invites, INVITES, Settings, SETTINGS, WORKSPACE, Workspace } from "@/features/settings/pages";
import { Thread } from "@/features/thread/Thread";
import { Home } from "./Home";
import { NotFound } from "./NotFound";
import { HOME, Page } from "./Page";
import { late, Pane } from "./Pane";
import { Admins, Booted, Shell } from "./Shell";

const Controls = late(() => import("@/features/kit/Controls"));
const Dialogs = late(() => import("@/features/kit/Dialogs"));
const Foundations = late(() => import("@/features/kit/Foundations"));
const Lists = late(() => import("@/features/kit/Lists"));
const KitMessages = late(() => import("@/features/kit/Messages"));
const Overlays = late(() => import("@/features/kit/Overlays"));

export function Pages() {
  return (
    // No transitions: until React comes to one, the page that somebody has left stays, and what comes in there counts as read.
    <BrowserRouter useTransitions={false}>
      <Pane whole>
        <Routes>
          <Route path="/kit/foundations" element={<Foundations />} />
          <Route path="/kit/controls" element={<Controls />} />
          <Route path="/kit/lists" element={<Lists />} />
          <Route path="/kit/messages" element={<KitMessages />} />
          <Route path="/kit/overlays" element={<Overlays />} />
          <Route path="/kit/dialogs" element={<Dialogs />} />
          <Route path="/setup" element={<Setup />} />
          <Route path="/login" element={<Login />} />
          <Route path="/invite" element={<Invite />} />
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
              <Route path={INVITES.to} element={<Page title={INVITES.name} back={SETTINGS} loading={<InvitesSkeleton />}><Invites /></Page>} />
              <Route element={<Admins />}>
                <Route path={WORKSPACE.to} element={<Page title={WORKSPACE.name} back={SETTINGS} loading={<FormSkeleton />}><Workspace /></Page>} />
              </Route>
            </Route>
            <Route path="*" element={<NotFound />} />
          </Route>
        </Routes>
      </Pane>
    </BrowserRouter>
  );
}
