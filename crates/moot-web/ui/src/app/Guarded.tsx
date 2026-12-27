import { type ReactNode, use, useMemo } from "react";
import { UNSAFE_NavigationContext as NavigationContext } from "react-router";
import { isGuarded, leaving } from "@/lib/unsaved";

/**
 * Around the pages: every link and every `navigate` goes through here, so none of them has to think of what is not saved. The browser's
 * Back does not, app/back.ts has that. The router's own `useBlocker` needs its data router, and moot has the plain one.
 */
export function Guarded({ children }: { children: ReactNode }) {
  const router = use(NavigationContext);
  const value = useMemo(() => {
    const { navigator } = router;
    type Go = typeof navigator.push;
    const asked = (go: Go): Go => (to, ...rest) => {
      const stays = !isGuarded() || new URL(navigator.createHref(to), location.href).pathname === location.pathname;
      if (stays) go(to, ...rest);
      else leaving(() => go(to, ...rest));
    };
    // The rest of it, such as its `location`, is read through.
    return { ...router, navigator: Object.assign(Object.create(navigator) as typeof navigator, { push: asked(navigator.push), replace: asked(navigator.replace) }) };
  }, [router]);
  return <NavigationContext value={value}>{children}</NavigationContext>;
}
