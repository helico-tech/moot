import type { Page } from "@playwright/test";
import type { Serve, Server } from "../server";

/**
 * The last milestone whose rows of the catalogue are all in `screens`. The story that builds the last screen of a milestone
 * raises it, not the first one (docs/design/testing.md, section 3).
 */
export const MILESTONE: `M${number}` = "M0";

export type Screen = {
  /** The row in the screen catalogue of docs/design/ui.md, section 10. */
  id: string;
  path: string;
  /** Which server: the demo team, unless this says otherwise. */
  server?: Serve["kind"];
  /** Before the page opens: `page.route`, for an answer that is slow, wrong, or has a random link in it. */
  before?: (page: Page, server: Server) => Promise<unknown>;
  /** From the open page to the state: clicks and types as a person would. Never sets state inside the app. */
  reach?: (page: Page, server: Server) => Promise<unknown>;
  /** Something on it stays busy: a loading state, or a spinner in the kit. */
  busy?: true;
  /** What the browser may complain about, because this state needs a fault. */
  allow?: RegExp[];
};

export const screens: Screen[] = [
  { id: "home/default", path: "/" },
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
