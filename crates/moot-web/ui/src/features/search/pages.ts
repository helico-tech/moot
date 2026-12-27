import { late } from "@/app/Pane";

/** Where it is. What stands there comes when somebody looks for something, or opens the palette. */
export const SEARCH = "/search";
/** Its field, for the key that goes to it. */
export const FIELD = "main input[name=search]";

export const Search = late(async () => ({ default: (await import("./Search")).Search }));
