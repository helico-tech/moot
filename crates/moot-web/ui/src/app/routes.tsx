import { BrowserRouter, Route, Routes } from "react-router";
import { Login } from "@/features/auth/Login";
import { Setup } from "@/features/auth/Setup";
import { Conversation } from "@/features/conversation/Conversation";
import { FormSkeleton } from "@/features/settings/FormSkeleton";
import { Home } from "./Home";
import { NotFound } from "./NotFound";
import { HOME, Page } from "./Page";
import { late, Pane } from "./Pane";
import { Booted, Shell } from "./Shell";

const Controls = late(() => import("@/features/kit/Controls"));
const Dialogs = late(() => import("@/features/kit/Dialogs"));
const Foundations = late(() => import("@/features/kit/Foundations"));
const Lists = late(() => import("@/features/kit/Lists"));
const Overlays = late(() => import("@/features/kit/Overlays"));
const Settings = late(() => import("@/features/settings/Settings"));

export function Pages() {
  return (
    <BrowserRouter>
      <Pane whole>
        <Routes>
          <Route path="/kit/foundations" element={<Foundations />} />
          <Route path="/kit/controls" element={<Controls />} />
          <Route path="/kit/lists" element={<Lists />} />
          <Route path="/kit/overlays" element={<Overlays />} />
          <Route path="/kit/dialogs" element={<Dialogs />} />
          <Route path="/setup" element={<Setup />} />
          <Route path="/login" element={<Login />} />
          <Route element={<Shell />}>
            <Route element={<Booted />}>
              <Route path="/" element={<Home />} />
              <Route path="/c/:channel" element={<Conversation />} />
              <Route path="/settings" element={<Page title="Settings" back={HOME} loading={<FormSkeleton />}><Settings /></Page>} />
            </Route>
            <Route path="*" element={<NotFound />} />
          </Route>
        </Routes>
      </Pane>
    </BrowserRouter>
  );
}
