import { Suspense, useEffect, useRef } from "react";
import { Outlet, useLocation, useMatch } from "react-router";
import { Toasts } from "@/components/ui/toast";
import { SettingsNav } from "@/features/settings/SettingsNav";
import { Sidebar } from "@/features/sidebar/Sidebar";
import { cn } from "@/lib/utils";

/** The frame of every page: the sidebar and the main area. A phone shows one of them at a time, and its home page is the sidebar. The window itself never scrolls. */
export function Shell() {
  const { pathname } = useLocation();
  const inSettings = useMatch("/settings") !== null;
  const area = useRef<HTMLDivElement>(null);

  // A new page takes the focus with it, or it would be lost with what was pressed. Unless the page has put it somewhere itself.
  const at = useRef(pathname);
  useEffect(() => {
    if (at.current === pathname) return;
    at.current = pathname;
    const main = area.current?.querySelector("main");
    if (!main?.contains(document.activeElement)) main?.focus();
  }, [pathname]);

  return (
    <div className="flex h-dvh overflow-hidden bg-sidebar pt-[env(safe-area-inset-top)] pr-[env(safe-area-inset-right)] pl-[env(safe-area-inset-left)] max-sm:flex-col">
      <div className={cn("shrink-0 sm:w-64 sm:border-r", pathname !== "/" && "max-sm:hidden")}>{inSettings ? <SettingsNav /> : <Sidebar />}</div>
      <div ref={area} className="relative flex min-h-0 min-w-0 flex-1 flex-col">
        <Suspense><Outlet /></Suspense>
        <Toasts className="absolute inset-x-0 top-15" />
      </div>
    </div>
  );
}
