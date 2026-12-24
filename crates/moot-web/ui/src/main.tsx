import "@/styles/index.css";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { Pages } from "@/app/routes";

// A part of the app that loads late is gone after an upgrade of the server: get the new app.
window.addEventListener("vite:preloadError", () => location.reload());

const queries = new QueryClient({ defaultOptions: { queries: { retry: 1, refetchOnWindowFocus: false } } });

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <QueryClientProvider client={queries}>
      <Pages />
    </QueryClientProvider>
  </StrictMode>,
);
