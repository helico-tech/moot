import { late } from "@/app/Pane";

/* The pages of who is not signed in, and the one where a person says yes to a program. They come in one file: whoever reads and writes never needs it. */

const load = () => import("./SignedOut");
export const Setup = late(async () => ({ default: (await load()).Setup }));
export const Login = late(async () => ({ default: (await load()).Login }));
export const Allow = late(async () => ({ default: (await load()).Allow }));
export const Link = late(async () => ({ default: (await load()).Link }));
export const Invite = late(async () => ({ default: (await load()).Invite }));
