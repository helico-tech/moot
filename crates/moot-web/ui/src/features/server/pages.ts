import { late } from "@/app/Pane";

/* The pages of the server's settings. */

export const Actions = late(async () => ({ default: (await import("../settings/Actions")).ServerActions }));
export const Workspaces = late(() => import("./Workspaces"));
export const People = late(() => import("./People"));
export const Tokens = late(() => import("./Tokens"));
/** All of them, or the first look at another one would find nothing there yet, and nothing would take the focus. */
export const fetchServer = () => { for (const page of [Workspaces, People, Actions, Tokens]) page.fetch(); };
