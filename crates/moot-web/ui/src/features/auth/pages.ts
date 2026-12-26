import { late } from "@/app/Pane";

/* The pages of who is not signed in. They come in one file: whoever is signed in never needs it. */

const load = () => import("./SignedOut");
export const Setup = late(async () => ({ default: (await load()).Setup }));
export const Login = late(async () => ({ default: (await load()).Login }));
export const Link = late(async () => ({ default: (await load()).Link }));
export const Invite = late(async () => ({ default: (await load()).Invite }));
