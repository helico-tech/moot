import { lazy, Suspense } from "react";
import { BrowserRouter, Route, Routes } from "react-router";
import { Start } from "./Start";

const Foundations = lazy(() => import("@/features/kit/Foundations"));

export function Pages() {
  return (
    <BrowserRouter>
      <Suspense>
        <Routes>
          <Route path="/kit/foundations" element={<Foundations />} />
          <Route path="*" element={<Start />} />
        </Routes>
      </Suspense>
    </BrowserRouter>
  );
}
