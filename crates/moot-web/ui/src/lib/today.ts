import { useEffect, useState } from "react";

/** The start of this day, and again when the next one begins: for what says "Today". */
export function useToday() {
  const start = (days = 0) => { const now = new Date(); return new Date(now.getFullYear(), now.getMonth(), now.getDate() + days).getTime(); };
  const [today, setToday] = useState(start);
  useEffect(() => {
    const look = () => setToday(start());
    const midnight = setTimeout(look, start(1) - Date.now() + 100);
    document.addEventListener("visibilitychange", look); // a computer that slept has not counted the time
    return () => { clearTimeout(midnight); document.removeEventListener("visibilitychange", look); };
  }, [today]);
  return today;
}
