import { type ReactNode, type Ref, useEffect, useImperativeHandle, useRef, useState } from "react";

type Props = { as: "pre" | "table"; ref?: Ref<HTMLElement>; children?: ReactNode };

/** Something that can be wider than its place, and scrolls there. Then the Tab key stops at it, so that the arrow keys can scroll it. */
export function Sideways({ as: As, ref, children }: Props) {
  const box = useRef<HTMLElement>(null), [wide, setWide] = useState(false);
  useImperativeHandle(ref, () => box.current!);
  // After each change of what stands in it, and when its place gets another width. The first look comes at once.
  useEffect(() => {
    const el = box.current!, look = new ResizeObserver(() => setWide(el.scrollWidth > el.clientWidth));
    look.observe(el);
    return () => look.disconnect();
  }, [children]);
  return <As ref={box as Ref<never>} tabIndex={wide ? 0 : undefined}>{children}</As>;
}
