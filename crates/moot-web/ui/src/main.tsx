import "@/styles/index.css";
import { CSPProvider } from "@base-ui/react/csp-provider";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { ApiError } from "@/api/client";
import { watchFailures } from "@/api/report";
import { fetchLater } from "@/app/later";
import { endPushes } from "@/app/push";
import { Pages, pagePattern } from "@/app/routes";
import { ToastProvider } from "@/components/ui/toast";
import { TooltipProvider } from "@/components/ui/tooltip";
import { loadOnBack } from "@/lib/address";
import { followKeyboard } from "@/lib/screen";

/** Once more after no answer, or after a fault of the server's. What the server refused it refuses again. */
const retry = (times: number, error: Error) => times < 1 && !(error instanceof ApiError && error.status >= 400 && error.status < 500);
// `always`: with the network gone it fails and says so, and does not wait. moot can be on this very computer.
const queries = new QueryClient({ defaultOptions: { queries: { retry, networkMode: "always", refetchOnWindowFocus: false } } });

watchFailures(pagePattern, import.meta.url);
loadOnBack();
followKeyboard();
fetchLater(queries);
endPushes().catch(() => {}); // a browser that keeps nothing: then there are none
createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {/* Our policy refuses a <style> in the page; what Base UI would put in one is in our own style sheet. */}
    <CSPProvider disableStyleElements>
      <QueryClientProvider client={queries}>
        <TooltipProvider>
          <ToastProvider>
            <Pages />
          </ToastProvider>
        </TooltipProvider>
      </QueryClientProvider>
    </CSPProvider>
  </StrictMode>,
);
