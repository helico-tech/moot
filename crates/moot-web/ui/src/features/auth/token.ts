import { useEffect, useState } from "react";
import { useLocation, useNavigate } from "react-router";
import { base } from "@/lib/address";
import { keepInTab, keptInTab } from "@/lib/tab";

/** What this tab keeps of a page until somebody has an account: what the link had behind `#`, and what they typed but for the password. */
const PARTS = ["token", "workspace", "address", "name", "handle"];
/** By which name: each workspace has an invite page of its own. */
export const nameIn = (page: string, part: string) => base() + page + part;
export const forgetLink = (page: string) => { for (const part of PARTS) keepInTab(nameIn(page, part), ""); };

/**
 * What stands behind `#` in a link to `page`. Whoever has it gets in: it stays neither in the address bar nor in the browser's
 * history, but in this tab, so that a reload finds it. A second link, in the same tab, takes its place.
 */
export function useToken(page: string) {
  const navigate = useNavigate(), { hash } = useLocation(), [token, setToken] = useState(() => hash.slice(1) || keptInTab(nameIn(page, "token")));
  useEffect(() => {
    if (!hash) return;
    setToken(hash.slice(1));
    keepInTab(nameIn(page, "token"), hash.slice(1));
    navigate(page, { replace: true });
  }, [hash, navigate, page]);
  return token;
}
