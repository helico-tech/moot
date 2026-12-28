import { type QueryClient, useQueryClient } from "@tanstack/react-query";
import { Component, type ComponentType, createContext, type MouseEvent, type ReactNode, use, useEffect, useState } from "react";
import { useLocation } from "react-router";
import { report } from "@/api/report";
import { UNSENT } from "@/api/unsent";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";

/**
 * Somebody leaves the page. It is for all parts, and heard from the start: a part can be asked for, or shown anew, between the word
 * that one leaves and the moment that the page is gone.
 */
let leaving = false;
if (typeof window !== "undefined") window.addEventListener("beforeunload", () => { leaving = true; });

/** What stands in the place of a late part until it has come. */
const Waiting = createContext<ReactNode>(null);

/**
 * A part of the app that is loaded when it is first shown, in a `Pane`. `fetch` gets it before that. Not React's `lazy`: that
 * keeps a failure for good, and holds back for 300 ms what is there already.
 */
export function late<P extends object>(load: () => Promise<{ default: ComponentType<P> }>) {
  let Part: ComponentType<P> | undefined;
  const get = async () => { Part ??= (await load()).default; };
  function Late(props: P) {
    const waiting = use(Waiting), [there, setThere] = useState(Part !== undefined), [failed, setFailed] = useState<{ why: unknown }>();
    useEffect(() => {
      if (there) return;
      /** Safari stops what still loads when one leaves the page: that is no failure. If the page stays after all, as for a download, it asks again. */
      const come = async (): Promise<void> => {
        try {
          await get();
        } catch (why) {
          if (!leaving) throw why;
          await new Promise((later) => setTimeout(later, 5000)); // a page that goes does not get past this
          leaving = false;
          await come();
        }
      };
      come().then(() => setThere(true), async (why: unknown) => { if (!(await renew(why))) setFailed({ why }); }); // else this page is on its way out
    }, [there]);
    if (failed) throw failed.why;
    return there && Part ? <Part {...props} /> : waiting;
  }
  return Object.assign(Late, { fetch: () => void get().catch(() => {}) }); // whoever then shows it hears of a failure
}

/**
 * After an upgrade of the server the parts of this app are gone: get the new app. Once for each app, or a part that never comes
 * reloads the page without end. And only when the server answers, or the browser's own error page takes the place of the app.
 */
export async function renew(why: unknown) {
  report("asset", why);
  const app = import.meta.url; // its name changes with what is in it
  try {
    if (sessionStorage.getItem("moot.renewed") === app) return false;
    if (!(await fetch("/", { method: "HEAD", signal: AbortSignal.timeout(5000) })).ok) return false;
    sessionStorage.setItem("moot.renewed", app);
  } catch {
    return false; // no answer, or a browser that keeps nothing
  }
  location.reload();
  return true;
}

type Props = {
  /** What stands there until a late part has come. */
  loading?: ReactNode;
  /** `h2` where the page has a title already. */
  as?: "h1" | "h2";
  /** Around whole pages: what nothing in them has caught. */
  whole?: boolean;
  children: ReactNode;
};
type State = { at: string; broken: boolean };

class Boundary extends Component<Props & { at: string; qc: QueryClient }, State> {
  state: State = { at: this.props.at, broken: false };
  componentDidCatch(error: Error) { report("crash", error); }
  static getDerivedStateFromError = () => ({ broken: true });
  /** Another page is another try. */
  static getDerivedStateFromProps = ({ at }: { at: string }, state: State) => (at === state.at ? null : { at, broken: false });

  again = (event: MouseEvent) => {
    // The button goes, and the focus would go with it.
    (event.currentTarget.closest<HTMLElement>("main, aside") ?? document.querySelector("main"))?.focus();
    // An answer that it cannot show would break it again. What is not on the screen now is asked for once more.
    this.props.qc.removeQueries({ type: "inactive", predicate: ({ queryKey }) => queryKey[0] !== UNSENT[0] });
    this.setState({ broken: false });
  };

  render() {
    const { loading, as = "h1", whole = false, children } = this.props;
    if (!this.state.broken) return <Waiting value={loading}>{children}</Waiting>;
    const said = <EmptyState as={as} icon="warning" title="Something broke here" text="Try again. If it keeps happening, reload the page." action={<Button onClick={this.again}>Try again</Button>} />;
    return whole ? <main tabIndex={-1} className="h-(--screen) overflow-y-auto bg-background outline-none">{said}</main> : said;
  }
}

/** What can break, or not load, without taking the rest of the app with it: it then says so in its own place. */
export const Pane = (props: Props) => <Boundary at={useLocation().pathname} qc={useQueryClient()} {...props} />;
