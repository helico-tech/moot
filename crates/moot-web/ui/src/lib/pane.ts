import { useLocation } from "react-router";

/**
 * What leads to a pane of the conversation at `base`, for a link or for `navigate`. The pane closes in the browser's history. One that
 * comes in place of another pane takes over its place there.
 */
export function usePaneLink(base: string, pane: string) {
  const { pathname, state } = useLocation(), to = `${base}/${pane}`;
  return pathname === base ? { to, state: { from: base } } : { to, replace: true, state };
}
