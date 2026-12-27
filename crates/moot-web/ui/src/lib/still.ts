import { useEffect, useRef } from "react";

/** For an answer that takes a while. A call says that somebody waits from now on, and gives whether they still do: not once what asked has closed, or gone, and also not when it was opened again since. */
export function useStill(open: boolean) {
  const times = useRef(0);
  useEffect(() => () => { times.current++; }, [open]);
  return () => {
    const mine = times.current;
    return () => mine === times.current;
  };
}
