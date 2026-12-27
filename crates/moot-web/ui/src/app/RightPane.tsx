import { type ReactNode, useEffect, useEffectEvent } from "react";
import { Link, useLocation, useNavigate } from "react-router";
import { IconButton } from "@/components/ui/icon-button";
import { taken } from "@/lib/esc";
import { useNarrow } from "@/lib/phone";
import { cn } from "@/lib/utils";
import { ConnectionBar } from "./ConnectionBar";
import { useLeave } from "./Page";
import { Pane } from "./Pane";

type Props = {
  title: string;
  /** The conversation it belongs to: "#general". */
  of: string;
  /** It is about more than that, so its header does not name it. */
  alone?: boolean;
  /** Another pane that this one was opened from, and its name. */
  before?: { label: string; to: string };
  /** Where that is. The pane closes to there. */
  to: string;
  /** Where its name leads. Without it that is only text. */
  link?: string;
  children: ReactNode;
};

const ARROW = "-mr-1 -ml-2 max-sm:-ml-3 max-sm:justify-start max-sm:pl-[5px]";

/** What the main area has to be while a right pane is open: in a narrow window that lies over it. It keeps its place in the list. */
export const BEHIND = "max-lg:invisible";

/** Beside the conversation, or over it when there is no room. It has a route of its own, so the browser's Back closes it too. */
export function RightPane({ title, of, alone = false, before, to, link, children }: Props) {
  const narrow = useNarrow(), navigate = useNavigate(), { state } = useLocation(), close = useLeave(to), Title = narrow ? "h1" : "h2";
  // A menu or a dialog above it stops its Esc before it gets here. That of an edit is on the window too, before this one or after it.
  const onKey = useEffectEvent((event: KeyboardEvent) => {
    if (event.key === "Escape" && !event.isComposing && !taken.has(event) && !document.querySelector("article [data-slot=composer]")) close();
  });
  useEffect(() => {
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  return (
    <aside
      aria-label={alone ? title : `${title} in ${of}`}
      tabIndex={-1}
      className="flex min-h-0 flex-col bg-background pb-[env(safe-area-inset-bottom)] outline-none max-lg:absolute max-lg:inset-0 max-lg:z-20 lg:relative lg:w-100 lg:shrink-0 lg:border-l"
    >
      <header data-slot="page-header" className="flex h-13 shrink-0 items-center gap-1 border-b px-(--gutter)">
        {before && <IconButton icon="chevron-left" label={`Back to ${before.label}`} onClick={() => navigate(-1)} className={cn(ARROW, "-ml-2")} />}
        {/* One button, so that it keeps the focus when the window changes. The arrow stands where that of a page does. */}
        <IconButton
          hidden={narrow && before !== undefined}
          icon={narrow ? "chevron-left" : "close"}
          label={narrow ? `Back to ${of}` : "Close"}
          onClick={close}
          className={narrow ? ARROW : "order-last -mr-2"}
        />
        <div className="flex min-w-0 flex-1 items-baseline gap-2">
          <Title className="shrink-0 text-title">{title}</Title>
          {alone ? null : link === undefined ? <p title={of} className="truncate text-xs text-muted-foreground">{of}</p>
            // The padding is for the finger and the mouse, and moves nothing. The conversation still knows the way back to the search.
            : <Link to={link} replace state={state} title={of} className="-my-3.5 truncate py-3.5 text-xs text-muted-foreground hover:text-link hover:underline">{of}</Link>}
        </div>
      </header>
      {/* In a wide window it is beside this one, in the conversation. */}
      <ConnectionBar className="lg:hidden" />
      <div className="flex min-h-0 flex-1 flex-col"><Pane as="h2">{children}</Pane></div>
    </aside>
  );
}
