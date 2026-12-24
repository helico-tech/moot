import { lazy, Suspense } from "react";
import { BrowserRouter, Route, Routes } from "react-router";
import { NotFound } from "./NotFound";
import { Shell } from "./Shell";
import { Start } from "./Start";

const Controls = lazy(() => import("@/features/kit/Controls"));
const Dialogs = lazy(() => import("@/features/kit/Dialogs"));
const Foundations = lazy(() => import("@/features/kit/Foundations"));
const Lists = lazy(() => import("@/features/kit/Lists"));
const Overlays = lazy(() => import("@/features/kit/Overlays"));
const Settings = lazy(() => import("@/features/settings/Settings"));

export function Pages() {
  return (
    <BrowserRouter>
      <Suspense>
        <Routes>
          <Route path="/kit/foundations" element={<Foundations />} />
          <Route path="/kit/controls" element={<Controls />} />
          <Route path="/kit/lists" element={<Lists />} />
          <Route path="/kit/overlays" element={<Overlays />} />
          <Route path="/kit/dialogs" element={<Dialogs />} />
          <Route element={<Shell />}>
            <Route path="/" element={<Start />} />
            <Route path="/settings" element={<Settings />} />
            <Route path="*" element={<NotFound />} />
          </Route>
        </Routes>
      </Suspense>
    </BrowserRouter>
  );
}
