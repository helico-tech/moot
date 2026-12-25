import type { Page } from "@playwright/test";
import type { TestServer } from "../fixtures";
import { OWNER, signIn } from "../person";
import type { Serve } from "../server";

/**
 * The last milestone whose rows of the catalogue are all in `screens`. The story that builds the last screen of a milestone
 * raises it, not the first one (docs/design/testing.md, section 3).
 */
export const MILESTONE: `M${number}` = "M0";

export type Screen = {
  /** The row in the screen catalogue of docs/design/ui.md, section 10. */
  id: string;
  path: string | ((server: TestServer) => Promise<string>);
  /** Which server: the demo team, signed in as Mia, unless this says otherwise. */
  server?: Serve["kind"];
  /** Before the page opens: `page.route`, for an answer that is slow, wrong, or has a random link in it. */
  before?: (page: Page, server: TestServer) => Promise<unknown>;
  /** From the open page to the state: clicks and types as a person would. Never sets state inside the app. */
  reach?: (page: Page, server: TestServer) => Promise<unknown>;
  /** Something on it stays busy: a loading state, or a spinner in the kit. */
  busy?: true;
  /** What the browser may complain about, because this state needs a fault. */
  allow?: RegExp[];
};

const start = (page: Page) => page.getByRole("button", { name: "Start moot" }).click();

export const screens: Screen[] = [
  { id: "setup/empty", path: (server) => server.setupLink, server: "empty" },
  { id: "setup/errors", path: (server) => server.setupLink, server: "empty", reach: start },
  { id: "setup/no-token", path: "/setup", server: "empty" },
  {
    id: "setup/bad-token",
    path: "/setup#wrong",
    server: "empty",
    reach: async (page) => {
      for (const [name, text] of [["Workspace name", "Harbour Bikes"], ["Your name", "Mia Larsen"], ["Password", "ten or more"]] as const) {
        await page.getByRole("textbox", { name, exact: true }).fill(text);
      }
      await start(page);
      await page.getByRole("heading", { name: "This setup link doesn’t work" }).waitFor();
    },
    allow: [/404/],
  },
  { id: "home/default", path: "/" },
  { id: "home/loading", path: "/", busy: true, before: (page) => page.route("**/api/v1/client.boot", () => {}) },
  {
    id: "home/failed",
    path: "/",
    before: (page) => page.route("**/api/v1/client.boot", (route) => route.fulfill({ status: 500 })),
    reach: (page) => page.getByRole("button", { name: "Try again" }).waitFor(), // it asks twice, a second apart
    allow: [/500/],
  },
  {
    id: "home/first-day",
    path: "/",
    server: "empty",
    before: async (page, server) => { await server.setup(); await signIn(page.context(), server, OWNER); },
  },
  { id: "home/workspace-menu", path: "/", reach: (page) => page.getByRole("button", { name: "Harbour Bikes" }).click() },
  { id: "settings/list", path: "/settings" },
  { id: "not-found/page", path: "/nothing/here" },
  { id: "no-ui/page", path: "/", server: "no-ui" },
  { id: "kit/foundations", path: "/kit/foundations" },
  {
    id: "kit/controls",
    path: "/kit/controls",
    busy: true,
    reach: async (page) => {
      await page.getByRole("listitem").filter({ hasText: "Copying failed" }).locator("code").click({ clickCount: 3 }); // selects it, as the field does
      await page.getByRole("combobox", { name: "Role for new people" }).click();
    },
  },
  { id: "kit/lists", path: "/kit/lists", busy: true },
  {
    id: "kit/overlays",
    path: "/kit/overlays",
    busy: true,
    reach: async (page) => {
      const people = page.getByRole("combobox", { name: "People to add" });
      await people.evaluate((field) => field.scrollIntoView({ block: "center" })); // so that there is room for the list below it
      await people.fill("m");
    },
  },
  {
    id: "kit/dialog",
    path: "/kit/dialogs",
    reach: async (page) => {
      await page.getByRole("button", { name: "New channel" }).click();
      await page.getByRole("button", { name: "Create channel" }).click();
    },
  },
  { id: "kit/confirm", path: "/kit/dialogs", reach: (page) => page.getByRole("button", { name: "Delete message" }).click() },
];

/** Also scanned, without a picture, at every width where the layout changes. Counts from the day the screen is in the list. */
export const SWEPT = ["signin/empty", "conversation/long", "conversation/thread-open", "search/results", "settings/profile"];
/** Also photographed at 900 × 900, where the right pane lies over the conversation. */
export const IN_BETWEEN = ["conversation/long", "conversation/thread-open"];
