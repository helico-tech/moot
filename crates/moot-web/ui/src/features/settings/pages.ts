import { late } from "@/app/Pane";

/* The pages of settings: where they are, and what they show. They come in one file, which the menus with Settings in them fetch when they open. */

export const DEVICE = { name: "On this device", to: "/settings" };
export const ACCOUNT = { name: "Account", to: "/settings/account" };
export const TOKENS = { name: "Access tokens", to: "/settings/tokens" };
export const INVITES = { name: "Invites", to: "/settings/invites" };
export const BOTS = { name: "Bots", to: "/settings/bots" };
export const WEBHOOKS = { name: "Webhooks", to: "/settings/webhooks" };
export const WORKSPACE = { name: "Workspace", to: "/settings/workspace" };

/** The way back from each of them on a phone. */
export const SETTINGS = { label: "Back to settings", to: DEVICE.to };

const load = () => import("./Settings");
export const Settings = late(async () => ({ default: (await load()).Settings }));
export const Account = late(async () => ({ default: (await load()).Account }));
export const Tokens = late(async () => ({ default: (await load()).Tokens }));
export const Invites = late(async () => ({ default: (await load()).Invites }));
export const Bots = late(async () => ({ default: (await load()).Bots }));
export const Webhooks = late(async () => ({ default: (await load()).Webhooks }));
export const Workspace = late(async () => ({ default: (await load()).Workspace }));
/** All of them, or the first look at each of the others would say that it is loading. */
export const fetchSettings = () => { for (const page of [Settings, Account, Tokens, Invites, Bots, Webhooks, Workspace]) page.fetch(); };
