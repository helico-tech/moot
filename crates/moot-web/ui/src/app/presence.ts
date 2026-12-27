import { call } from "@/api/client";

const MINUTE = 60_000, THERE = 10 * MINUTE; // ms
const SIGNS = ["pointerdown", "pointermove", "wheel", "keydown", "focus"] as const;

/** Says whether somebody is at this page, until `stop`: contract.md, section 6, "Presence". */
export function tellPresence() {
  // When this page last said "active". Never: it has said "away" since, or the server has.
  let said = -Infinity, touched = Date.now(), connected = false;
  const say = (state: "active" | "away") => {
    said = state === "active" ? Date.now() : -Infinity;
    if (connected) void call("presence.set", { state }).catch(() => {}); // the next touch or the next connection says it again
  };
  const here = (event: Event) => {
    // Chrome also tells of a mouse that lies still, when something moves under it.
    if (document.hidden || (event.type === "pointermove" && !(event as PointerEvent).movementX && !(event as PointerEvent).movementY)) return;
    touched = Date.now();
    if (connected && touched - said >= MINUTE) say("active");
  };
  const leave = () => { if (said > -Infinity) say("away"); };
  const turned = (event: Event) => (document.hidden ? leave() : here(event));

  for (const sign of SIGNS) window.addEventListener(sign, here, { capture: true, passive: true });
  document.addEventListener("visibilitychange", turned);
  window.addEventListener("pagehide", leave);
  return {
    /** A new connection is up to date. A server that has started again knows of nobody. */
    connected: () => {
      connected = true;
      if (document.hidden) say("away");
      else if (Date.now() - touched < THERE) say("active");
    },
    lost: () => { connected = false; },
    /** The server says that you are away, as another tab or a long wait can make you: the next touch says otherwise. */
    away: () => { said = -Infinity; },
    stop: () => {
      for (const sign of SIGNS) window.removeEventListener(sign, here, { capture: true });
      document.removeEventListener("visibilitychange", turned);
      window.removeEventListener("pagehide", leave);
    },
  };
}
