import { late } from "@/app/Pane";

/* The pages of the server's settings. */

export const WORKSPACES = { name: "Workspaces", to: "/server/workspaces" };
export const ACTIONS = { name: "Who did what", to: "/server/actions" };
export const PEOPLE = { name: "People", to: "/server/people" };
export const HEALTH = { name: "How it is", to: "/server/health" };

export const Health = late(() => import("./Health"));
export const Actions = late(async () => ({ default: (await import("../settings/Actions")).ServerActions }));
export const Workspaces = late(() => import("./Workspaces"));
export const People = late(() => import("./People"));
export const Tokens = late(() => import("./Tokens"));
/** All of them, or the first look at another one would find nothing there yet, and nothing would take the focus. */
export const fetchServer = () => { for (const page of [Workspaces, People, Health, Actions, Tokens]) page.fetch(); };
