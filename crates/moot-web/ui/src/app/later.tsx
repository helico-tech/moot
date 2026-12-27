import type { QueryClient } from "@tanstack/react-query";
import { type ComponentType, type ReactNode, type Ref, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import { words } from "@/api/client";
import { toast } from "@/components/ui/toast";
import { LAYERS } from "./back";
import { late, renew } from "./Pane";

/* What the first screen has no use for, and which has to be there at once when somebody wants it: the dialogs that make or change something, the list of all channels, and pictures at their full size. It comes in one file of its own. */

type Pressed = { currentTarget: Element | null };
/** Opens a dialog. What was pressed has the focus again when it closes. */
export type Ask = (event: Pressed) => void;

const load = () => import("./later-parts");
type Parts = Awaited<ReturnType<typeof load>>;
let parts: Parts | undefined;
const get = async () => (parts ??= await load());

/** Safari has no word for an idle browser. */
const whenIdle = (run: () => void) => { if ("requestIdleCallback" in window) requestIdleCallback(run); else setTimeout(run, 200); };

/** Gets it as soon as the first screen has all that it asked the server for, and the browser has nothing to do: so it is there before somebody asks for any of it, and also when the connection is gone by then. */
export function fetchLater(queries: QueryClient) {
  let asked = false;
  const look = () => {
    if (asked || queries.isFetching() > 0) return; // the next answer asks again
    asked = true;
    stop();
    get().catch(() => {}); // whoever asks for some of it hears of a failure
  };
  const stop = queries.getQueryCache().subscribe(() => whenIdle(look));
}

/** Whether there is nothing to wait for. */
export const isHere = () => parts !== undefined;

/** Gets it for somebody who waits for it, and says whether it can open. When it does not come they hear of it, unless they are not `still` there. */
export async function come(still: () => boolean) {
  try {
    await get();
    return still();
  } catch (why) {
    if (still() && !(await renew())) toast(words(why), { kind: "error" }); // else this page is on its way out
    return false;
  }
}

/** The last press that waits for it, and what it was on. One that comes after it takes its place, and it is over once somebody goes on: then nothing may open over what they do. */
let waiting: { by: object } | undefined;
const watchers = new Set<() => void>();
const watch = (tell: () => void) => { watchers.add(tell); return () => void watchers.delete(tell); };

const wait = (press: typeof waiting) => {
  waiting = press;
  for (const on of ["pointerdown", "keydown"] as const) {
    if (press) addEventListener(on, goesOn, { capture: true, passive: true });
    else removeEventListener(on, goesOn, { capture: true });
  }
  for (const tell of watchers) tell();
};

/** A press somewhere else, or a key. Not once more on what is busy, and not a key that only goes with another one. */
function goesOn(event: PointerEvent | KeyboardEvent) {
  const again = event.target instanceof Element && event.target.closest("[aria-busy=true]") !== null;
  if (event instanceof KeyboardEvent ? event.repeat || ["Shift", "Control", "Alt", "Meta"].includes(event.key) || (again && ["Enter", " "].includes(event.key)) : again) return;
  wait(undefined);
}

/** The place in the browser's history, as the router counts. An address that gives way to another one keeps it: nobody has gone anywhere. */
const place = () => history.state?.idx as unknown;

/** The hook of a dialog: `ask` opens it, and `dialog` stands beside what does. While it `waits` for the file, what was pressed is busy. */
const dialog = <P extends object>(which: (parts: Parts) => ComponentType<P & { ref: Ref<Ask> }>) => (props: P): { ask: Ask; dialog: ReactNode; waits: boolean } => {
  const [first, setFirst] = useState<Pressed>(), here = useRef<Ask>(null), Part = first && parts && which(parts);
  const waits = useSyncExternalStore(watch, () => waiting?.by === here);
  useLayoutEffect(() => { if (first) here.current?.(first); }, [first]); // in the same step as the press: who types on right behind it types in the dialog
  const ask: Ask = ({ currentTarget }) => {
    const open = () => here.current ? here.current({ currentTarget }) : setFirst({ currentTarget });
    if (parts) return open();
    const press = { by: here }, at = place();
    wait(press);
    void come(() => waiting === press && place() === at && !document.querySelector(LAYERS)).then((opens) => {
      if (waiting === press) wait(undefined);
      if (opens) open();
    });
  };
  return { ask, dialog: Part && <Part {...props} ref={here} />, waits };
};

export const useInvite = dialog(({ InvitePeople }) => InvitePeople);
export const useAddPeople = dialog(({ AddPeople }) => AddPeople);
export const useNewWorkspace = dialog(({ NewWorkspace }) => NewWorkspace);
/** Of a new channel, or of the one that is given. */
export const useChannelForm = dialog(({ ChannelForm }) => ChannelForm);
/** Of the pictures of a message. */
export const useImageViewer = dialog(({ ImageViewer }) => ImageViewer);

/** On `/channels`. */
export const ChannelList = late(async () => ({ default: (await get()).ChannelList }));
/** In the dialog with all keys. */
export const ShortcutList = late(async () => ({ default: (await get()).ShortcutList }));
