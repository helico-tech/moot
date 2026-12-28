import { late } from "@/app/Pane";

/* The pages of settings: where they are, and what they show. They come in one file, which the menus with Settings in them fetch when they open. */

export const PROFILE = { name: "Profile", to: "/settings/profile" };
export const ACCOUNT = { name: "Account", to: "/settings/account" };
export const NOTIFICATIONS = { name: "Notifications", to: "/settings/notifications" };
export const TOKENS = { name: "Access tokens", to: "/settings/tokens" };
/** Those of the server: another page, for everybody with an account. */
export const OF_SERVER = { name: TOKENS.name, to: "/account/tokens" };
export const PEOPLE = { name: "People", to: "/settings/people" };
export const INVITES = { name: "Invites", to: "/settings/invites" };
export const BOTS = { name: "Bots", to: "/settings/bots" };
export const WEBHOOKS = { name: "Webhooks", to: "/settings/webhooks" };
export const ACTIONS = { name: "Who did what", to: "/settings/actions" };
export const WORKSPACE = { name: "Workspace", to: "/settings/workspace" };

/** The way back from each of them on a phone. */
export const SETTINGS = { label: "Back to settings", to: "/settings" };

const load = () => import("./Settings");
export const Settings = late(async () => ({ default: (await load()).Settings }));
export const Profile = late(async () => ({ default: (await load()).Profile }));
export const Account = late(async () => ({ default: (await load()).Account }));
export const Notifications = late(async () => ({ default: (await load()).Notifications }));
export const Tokens = late(async () => ({ default: (await load()).Tokens }));
export const People = late(async () => ({ default: (await load()).People }));
export const Invites = late(async () => ({ default: (await load()).Invites }));
export const Bots = late(async () => ({ default: (await load()).Bots }));
export const Webhooks = late(async () => ({ default: (await load()).Webhooks }));
export const Actions = late(async () => ({ default: (await import("./Actions")).WorkspaceActions }));
export const Workspace = late(async () => ({ default: (await load()).Workspace }));
/** All of them, or the first look at each of the others would say that it is loading. */
export const fetchSettings = () => { for (const page of [Settings, Profile, Account, Notifications, Tokens, People, Invites, Bots, Webhooks, Actions, Workspace]) page.fetch(); };
