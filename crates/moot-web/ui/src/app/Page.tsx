import { type ReactNode, use, useEffect, useRef } from "react";
import { useLocation, useNavigate } from "react-router";
import { IconButton } from "@/components/ui/icon-button";
import { endsHere } from "@/lib/press";
import { leaving } from "@/lib/unsaved";
import { cn } from "@/lib/utils";
import { ConnectionBar } from "./ConnectionBar";
import { hasBar, useConnection } from "./connection";
import { Pane } from "./Pane";
import { ForYou, titled, WorkspaceName } from "./title";

/** The way to the messages, from a page that has none. */
export const HOME = { label: "Back to chat", to: "/" };

/** The way back to `to`. In the browser's history when this page was opened from there, or the browser's own Back would open it again. */
export function useLeave(to: string) {
  const navigate = useNavigate(), { state, key, pathname } = useLocation(), left = useRef(false);
  useEffect(() => { left.current = false; }, [key]);
  return () => leaving(() => {
    if (left.current) return; // the browser takes a moment to go back, and two quick presses would go twice
    left.current = true;
    if (state?.from === to) navigate(-1);
    // A thread that was opened from the search closes to its conversation, and that still knows the way back to the search.
    else navigate(to, { replace: true, state: pathname.startsWith(`${to}/`) ? state : undefined });
  });
}

type Props = {
  /** What it shows, for the browser's tab and for screen readers. Without one: the workspace's name. */
  title?: string;
  /** A header with the title, and on a phone the way back to `to`. Without one only a phone has a header: the workspace's name and the way home. */
  back?: { label: string; to: string; /** Messages for you there. */ count?: number; /** Goes there, when that is not a page of this part of moot. */ leave?: () => void };
  /** One button in the header, beside the title. */
  action?: ReactNode;
  /** In place of the title in the header, for a page of the conversations. It has the first-level heading, once there is one. */
  header?: ReactNode;
  /** What stands there until the rest of it has loaded. */
  loading?: ReactNode;
  /** What is in it fills the page, and scrolls by itself. */
  fill?: boolean;
  className?: string;
  children: ReactNode;
};

/** The main area. What is in it scrolls, and its header stays. */
export function Page({ title, back, action, header, loading, fill = false, className, children }: Props) {
  const { pathname } = useLocation();
  const name = use(WorkspaceName);
  const { label, to, count: there } = { count: 0, ...(back ?? HOME) }, within = useLeave(to), leave = back?.leave ?? within;
  const count = use(ForYou), under = hasBar(useConnection()) && fill;
  useEffect(() => { document.title = titled(title ? `${title} · ${name}` : name, count); }, [title, name, count]);
  return (
    <main aria-label={title ?? name} tabIndex={-1} className={cn("flex min-h-0 min-w-0 flex-1 flex-col bg-background pb-(--safe-bottom) outline-none", className)}>
      {(back || header || pathname !== "/") && (
        <header data-slot="page-header" className={cn("flex h-13 shrink-0 items-center gap-1 border-b max-sm:px-(--gutter)", header ? "px-(--gutter)" : "px-8", !back && !header && "sm:hidden")}>
          {/* The arrow stands on the gutter; the 44 px that take the press begin at the edge of the screen. The title starts where the workspace's name does at home. */}
          <IconButton icon="chevron-left" label={label} count={there} onClick={leave} onPointerUp={(event) => { if (endsHere(event)) leave(); }} className={cn("-mr-1 -ml-3 justify-start max-sm:pl-[5px] sm:hidden", there > 0 && "mr-0")} />
          {/* A group: a button with the same name can be in the sidebar and on the page. */}
          {header ?? (back && action ? <div role="group" aria-label={title} className="flex min-w-0 flex-1 items-center justify-between gap-4"><h1 className="truncate text-title">{title}</h1>{action}</div> : back ? <h1 className="truncate text-title">{title}</h1> : <p title={name} className="truncate text-title">{name}</p>)}
        </header>
      )}
      <ConnectionBar over={fill} />
      {/* What a bar lies over is cut off below it, at the inner edge of a border, and stays where it is: nobody presses a name that is half under it. */}
      <div className={cn("flex min-h-0 flex-1 flex-col", under && "overflow-y-clip border-t-36 border-transparent")}>
        <div className={cn("min-h-0 flex-1", fill ? "flex flex-col" : "scroll-py-2 overflow-y-auto" /* room for the ring of what gets the focus at an edge */, under && "-mt-9")}><Pane as={back ? "h2" : "h1"} loading={loading}>{children}</Pane></div>
      </div>
    </main>
  );
}
