import { Component, type ComponentType, lazy, type MouseEvent, type ReactNode, Suspense } from "react";
import { useLocation } from "react-router";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";

type Load = () => Promise<{ default: ComponentType }>;

/** The parts that did not come. Whoever says so clears this, so that the next try asks for them again: `lazy` keeps a failure for good. */
const lost = new Set<() => void>();

/** A part of the app that is loaded when it is first shown, in a `Pane`. */
export function late(load: Load) {
  const ask = () => lazy(() => load().catch(async (error: unknown) => {
    if (await renew()) return new Promise<never>(() => {}); // this page is on its way out
    lost.add(() => { Part = ask(); });
    throw error;
  }));
  let Part = ask();
  return () => <Part />;
}

/**
 * After an upgrade of the server the parts of this app are gone: get the new app. Once for each app, or a part that never comes
 * reloads the page without end. And only when the server answers, or the browser's own error page takes the place of the app.
 */
async function renew() {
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
  /** Around the whole app: what nothing in it has caught. */
  whole?: boolean;
  children: ReactNode;
};
type State = { at: string; broken: boolean };

class Boundary extends Component<Props & { at: string }, State> {
  state: State = { at: this.props.at, broken: false };
  static getDerivedStateFromError = () => ({ broken: true });
  /** Another page is another try. */
  static getDerivedStateFromProps = ({ at }: { at: string }, state: State) => (at === state.at ? null : { at, broken: false });

  componentDidCatch() {
    for (const forget of lost) forget();
    lost.clear();
  }

  again = (event: MouseEvent) => {
    event.currentTarget.closest("main")?.focus(); // the button goes, and the focus would go with it
    this.setState({ broken: false });
  };

  render() {
    const { loading, as = "h1", whole = false, children } = this.props;
    if (!this.state.broken) return <Suspense fallback={loading}>{children}</Suspense>;
    const said = <EmptyState as={as} icon="warning" title="Something broke here" text="Try again. If it keeps happening, reload the page." action={<Button onClick={this.again}>Try again</Button>} />;
    return whole ? <main tabIndex={-1} className="h-dvh overflow-y-auto outline-none">{said}</main> : said;
  }
}

/** What can break, or not load, without taking the rest of the app with it: it then says so in its own place. */
export const Pane = (props: Props) => <Boundary at={useLocation().pathname} {...props} />;
