import { useEffect, useState } from "react";
import { useLocation, useNavigate } from "react-router";

/**
 * What stands behind `#` in a link to `page`. Whoever has it gets in: it stays neither in the address bar nor in the browser's
 * history. A second link, in the same tab, takes its place.
 */
export function useToken(page: string) {
  const navigate = useNavigate(), { hash } = useLocation(), [token, setToken] = useState(hash.slice(1));
  useEffect(() => {
    if (!hash) return;
    setToken(hash.slice(1));
    navigate(page, { replace: true });
  }, [hash, navigate, page]);
  return token;
}
