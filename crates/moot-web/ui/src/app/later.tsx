import { type ComponentType, type ReactNode, type Ref, useLayoutEffect, useRef, useState } from "react";
import { words } from "@/api/client";
import { toast } from "@/components/ui/toast";
import { late, renew } from "./Pane";

/* What the first screen has no use for, and which has to be there at once when somebody wants it: the dialogs that make or change something, and the list of all channels. It comes in one file of its own. */

type Pressed = { currentTarget: Element | null };
/** Opens a dialog. What was pressed has the focus again when it closes. */
export type Ask = (event: Pressed) => void;

const load = () => import("./later-parts");
type Parts = Awaited<ReturnType<typeof load>>;
let parts: Parts | undefined;
const get = async () => (parts ??= await load());

/** Gets it at the first sign that somebody is here. That is before they can ask for any of it: so it is there by then. And soon without one: it is there too when the connection is gone by then. */
export function fetchLater() {
  const fetch = () => void get().catch(() => {}); // whoever asks for some of it hears of a failure
  for (const sign of ["pointermove", "pointerdown", "keydown"]) addEventListener(sign, fetch, { once: true, passive: true });
  setTimeout(fetch, 5000);
}

/** The hook of a dialog: `ask` opens it, and `dialog` stands beside what does. */
const dialog = <P extends object>(which: (parts: Parts) => ComponentType<P & { ref: Ref<Ask> }>) => (props: P): { ask: Ask; dialog: ReactNode } => {
  const [first, setFirst] = useState<Pressed>(), here = useRef<Ask>(null), Part = first && parts && which(parts);
  useLayoutEffect(() => { if (first) here.current?.(first); }, [first]); // in the same step as the press: who types on right behind it types in the dialog
  const ask: Ask = ({ currentTarget }) => {
    const open = () => here.current ? here.current({ currentTarget }) : setFirst({ currentTarget });
    if (parts) return open();
    get().then(open, async (why: unknown) => { if (!(await renew())) toast(words(why), { kind: "error" }); }); // else this page is on its way out
  };
  return { ask, dialog: Part && <Part {...props} ref={here} /> };
};

export const useInvite = dialog(({ InvitePeople }) => InvitePeople);
export const useAddPeople = dialog(({ AddPeople }) => AddPeople);
export const useNewWorkspace = dialog(({ NewWorkspace }) => NewWorkspace);
/** Of a new channel, or of the one that is given. */
export const useChannelForm = dialog(({ ChannelForm }) => ChannelForm);

/** On `/channels`. */
export const ChannelList = late(async () => ({ default: (await get()).ChannelList }));
