import { type TouchEvent, useEffect, useRef } from "react";

const PRESS = 400; // ms that a finger stays
const SLIP = 10; // px that it may move meanwhile

/** For a finger that stays on something. `starts` says whether this one is for it. */
export function useHold(held: () => void, starts: (event: TouchEvent) => boolean = () => true) {
  const finger = useRef<{ x: number; y: number; timer: ReturnType<typeof setTimeout>; held: boolean }>(undefined);
  const lift = () => { clearTimeout(finger.current?.timer); finger.current = undefined; };
  useEffect(() => lift, []);
  return {
    onTouchStart: (event: TouchEvent) => {
      lift();
      if (event.touches.length > 1 || !starts(event)) return;
      const { clientX: x, clientY: y } = event.touches[0]!;
      const timer = setTimeout(() => { if (finger.current) finger.current.held = true; held(); }, PRESS);
      finger.current = { x, y, timer, held: false };
    },
    onTouchMove: ({ touches }: TouchEvent) => {
      const from = finger.current, { clientX: x, clientY: y } = touches[0]!;
      if (from && Math.hypot(x - from.x, y - from.y) > SLIP) lift();
    },
    onTouchCancel: lift,
    // The press is over: without this what lies under the finger by now, such as an item of the menu, gets a click.
    onTouchEnd: (event: TouchEvent) => { if (finger.current?.held) event.preventDefault(); lift(); },
    // Android's own menu for a link that a finger stays on.
    onContextMenu: (event: { preventDefault: () => void }) => { if (finger.current) event.preventDefault(); },
  };
}
