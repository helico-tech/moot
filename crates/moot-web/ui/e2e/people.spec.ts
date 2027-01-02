import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";
import { SANNE, Person, PRIYA, DAAN, signIn } from "./person";

// Who is here (ui.md, 5.8), and the settings of the workspace (5.13).

const PHONE = { width: 390, height: 844 };
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const pane = (page: Page) => page.getByRole("complementary", { name: "People in #general" });
const names = (page: Page) => pane(page).getByRole("list", { name: "People" }).getByRole("listitem").locator("[title]:not([title^='@'])");
const chat = (page: Page) => page.getByRole("main", { name: "#general" });

test.use({ serve: { kind: "team" } });

test.describe("the people of a channel", () => {
  test.beforeEach(({ context, server }) => signIn(context, server));

  test("open beside it, who is there first and then by name, and are found by a name or a handle", async ({ page, server, browser }) => {
    // The native demo keeps these two online. On the Worker they need real connections.
    const online = server.worker ? [new Person(browser, server, PRIYA), new Person(browser, server, DAAN)] : [];
    for (const person of online) await expect(chat(await person.open("/"))).toBeVisible();
    await page.goto("/");
    const people = button(page, "11 people"), find = pane(page).getByRole("textbox", { name: "Find someone" });
    await expect(people).toHaveAttribute("aria-expanded", "false");
    await people.click();
    await expect(page).toHaveURL(/\/c\/\d+\/people$/);
    await expect(pane(page)).toBeFocused();
    await expect(people).toHaveAttribute("aria-expanded", "true");
    // Noor is deactivated, so she is not among them.
    await expect(names(page)).toHaveText([
      "Daan Visser", "Priya Nair", "Sanne de Vries",
      "Aiko Tanaka 田中愛子", "Bram Jansen", "Deploys", "Fleur Daniëls", "Jeroen van Oldenbarnevelt-Hoogendoorn", "Lee", "Sam O'Neill", "عمر حداد",
    ]);
    await expect(pane(page).getByRole("listitem").filter({ hasText: "Deploys" })).toContainText("Bot@deploys-bot");
    const [chatBox, paneBox] = [await chat(page).boundingBox(), await pane(page).boundingBox()];
    expect([chatBox!.x + chatBox!.width, paneBox!.width]).toEqual([paneBox!.x, 400]);

    for (const [typed, found] of [["DANIELS", ["Fleur Daniëls"]], ["@omar", ["عمر حداد"]], [" de ", ["Sanne de Vries", "Deploys", "Jeroen van Oldenbarnevelt-Hoogendoorn"]]] as const) {
      await find.fill(typed);
      await expect(names(page)).toHaveText([...found]);
    }
    await find.fill("zzz");
    await expect(pane(page).getByRole("heading", { name: "Nobody matches “zzz”" })).toBeVisible();
    await pane(page).getByRole("button", { name: "Clear" }).click();
    await expect(find).toBeFocused();
    await expect(names(page)).toHaveCount(11);
    for (const person of online) {
      expect(person.watch.take()).toEqual([]);
      await person.close();
    }
  });

  test("close to where they were opened, in every way @webkit", async ({ page }) => {
    await page.goto("/");
    const people = button(page, "11 people");
    const closed = async (way: string) => {
      await expect(pane(page), way).toHaveCount(0);
      await expect(page, way).toHaveURL(/\/c\/\d+$/);
      await expect(people, way).toBeFocused();
    };
    await people.press("Enter");
    await expect(pane(page)).toBeFocused();
    await page.keyboard.press("Escape");
    await closed("Esc");
    await people.click();
    await pane(page).getByRole("textbox").press("Escape");
    await closed("Esc in the field");
    await people.click();
    await button(page, "Close").click();
    await closed("✕");
    await people.click();
    await expect(pane(page)).toBeVisible();
    await people.click();
    await closed("the button that opened them");
    await people.click();
    await expect(pane(page)).toBeVisible();
    await page.goBack();
    await closed("the browser's Back");
    await page.goForward();
    await expect(pane(page)).toBeFocused();

    // A tooltip does not keep the Esc for itself.
    await button(page, "Close").hover();
    await expect(page.locator("[data-slot=tooltip]")).toHaveText("Close");
    await page.keyboard.press("Escape");
    await closed("Esc with a tooltip in sight");
    await people.click();

    // An Esc that closes a menu leaves them open.
    await page.getByRole("button", { name: "Stroopwafel Software" }).click();
    await expect(page.getByRole("menu")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("menu")).toHaveCount(0);
    await expect(pane(page)).toBeVisible();
    // An address of its own, also with the name of the channel in it.
    await page.goto("/c/general/people");
    await expect(page).toHaveURL(/\/c\/\d+\/people$/);
    await expect(names(page)).toHaveCount(11);
    await button(page, "Close").click();
    await closed("✕, where nothing came before");
  });

  test("lie over the conversation when there is no room beside it, and are a page on a phone", async ({ page }) => {
    for (const [width, opener, x] of [[1099, "11 people", 256], [700, "11 people", 256], [390, "general, 11 people", 0]] as const) {
      await page.setViewportSize({ width, height: 844 });
      await page.goto("/c/general");
      await button(page, opener).click();
      await expect(pane(page).getByRole("heading", { name: "People", level: 1 })).toBeVisible();
      expect(await pane(page).boundingBox(), `${width}`).toEqual({ x, y: 0, width: width - x, height: 844 });
      // Nobody gets to what is under it.
      await expect(chat(page)).toHaveCount(0);
      await expect(page.getByRole("heading", { level: 1 })).toHaveCount(1);
      await button(page, "Back to #general").click();
      await expect(chat(page)).toBeVisible();
      await expect(button(page, opener)).toBeFocused();
    }
    // A window that changes keeps the focus: on the one way out, and off what is now covered.
    await page.setViewportSize({ width: 1100, height: 844 });
    await page.goto("/c/general");
    await button(page, "11 people").click();
    await button(page, "Close").focus();
    await page.setViewportSize({ width: 900, height: 844 });
    await expect(button(page, "Back to #general")).toBeFocused();
    await page.setViewportSize({ width: 1100, height: 844 });
    await expect(button(page, "Close")).toBeFocused();
    await button(page, "11 people").focus();
    await expect(button(page, "11 people")).toBeFocused();
    await page.setViewportSize({ width: 900, height: 844 });
    await expect(pane(page)).toBeFocused();
    // The arrow went back in the history, so the list of conversations is one step away.
    await page.setViewportSize(PHONE);
    await page.goto("/");
    await page.getByRole("link", { name: "general" }).click();
    await button(page, "general, 11 people").click();
    await button(page, "Back to #general").click();
    await page.goBack();
    await expect(page.getByRole("main", { name: "Stroopwafel Software" })).toBeVisible();
  });

  test("that do not come: say so, and try again", async ({ page, expectErrors }) => {
    expectErrors(/500/);
    await page.route("**/api/v1/channel.list_members", (route) => route.fulfill({ status: 500 }));
    await page.goto("/c/general/people");
    await expect(pane(page).getByRole("status", { name: "Loading" })).toBeVisible();
    await expect(pane(page).getByRole("heading", { name: "Can’t load these people" })).toBeVisible();
    await expect(chat(page)).toBeVisible();
    await page.unroute("**/api/v1/channel.list_members");
    await button(page, "Try again").click();
    await expect(names(page)).toHaveCount(11);
    await expect(pane(page)).toBeFocused();
  });
});

test.describe("the workspace", () => {
  let sanne: Person, priya: Person;
  test.beforeEach(({ browser, server }) => { sanne = new Person(browser, server, SANNE); priya = new Person(browser, server, PRIYA); });
  test.afterEach(async () => {
    for (const person of [sanne, priya]) {
      expect(person.watch.take(), `what went wrong in the browser of ${person.handle}`).toEqual([]);
      await person.close();
    }
  });

  test("gets another name from an admin, and everyone sees it at once", async () => {
    const page = await sanne.open("/"), other = await priya.open("/");
    await expect(other.getByRole("button", { name: "Stroopwafel Software" })).toBeVisible();
    await button(page, "Settings").click();
    await page.getByRole("link", { name: "Workspace" }).click();
    await expect(page).toHaveTitle("(2) Workspace · Stroopwafel Software");
    await expect(page.getByRole("link", { name: "Workspace" })).toHaveAttribute("aria-current", "page");
    const name = page.getByRole("textbox", { name: "Name" }), save = button(page, "Save changes");
    await expect(name).toBeFocused();
    await expect(name).toHaveValue("Stroopwafel Software");
    await expect(page.getByRole("link", { name: "Documentation" })).toHaveAttribute("rel", "noopener noreferrer");

    await name.fill("  ");
    await save.click();
    await expect(name).toHaveAccessibleDescription("Enter a name.");
    await expect(name).toBeFocused();
    sanne.expectErrors(/400/);
    await name.fill("é".repeat(81));
    await save.click();
    await expect(name).toHaveAccessibleDescription("Use at most 80 characters.");

    await name.fill("  Stroopwafel   Invoice Software ");
    await name.press("Enter");
    await expect(page.getByText("Saved.")).toBeVisible();
    await expect(name).toHaveValue("Stroopwafel Invoice Software");
    await expect(page).toHaveTitle("(2) Workspace · Stroopwafel Invoice Software");
    await expect(button(other, "Stroopwafel Invoice Software")).toBeVisible();
    await expect(other).toHaveTitle("#general · Stroopwafel Invoice Software");

    // It can be saved again. And what nobody has typed in changes along with the name.
    await name.fill("Stroopwafel Software");
    await save.click();
    await expect(other.getByRole("button", { name: "Stroopwafel Software" })).toBeVisible();
    await sanne.api("workspace.update", { name: "Stroopwafel Software & Co" });
    await expect(name).toHaveValue("Stroopwafel Software & Co");
  });

  test("has no page for who is not an admin", async () => {
    const page = await priya.open("/settings");
    await expect(page.getByRole("navigation", { name: "Settings" }).getByRole("link")).toHaveText([/Back to chat/, /Profile/, /Account/, /Notifications/, /Access tokens/, /People/, /Invites/]);
    await page.goto("/settings/workspace");
    await expect(page.getByRole("main").getByRole("heading", { name: "This page doesn’t exist", level: 1 })).toBeVisible();
    await expect(page.getByRole("textbox")).toHaveCount(0);
    const phone = await priya.open("/settings", { size: "phone" });
    await expect(phone.getByRole("link")).toHaveText([/Profile/, /Account/, /Notifications/, /Access tokens/, /People/, /Invites/]);
  });

  test("is one step further on a phone, and back", async () => {
    const page = await sanne.open("/settings", { size: "phone" }), workspace = page.getByRole("link", { name: "Workspace Stroopwafel Software", exact: true });
    await workspace.click();
    await expect(page.getByRole("main", { name: "Workspace" }).getByRole("textbox", { name: "Name" })).toHaveValue("Stroopwafel Software");
    await button(page, "Back to settings").click();
    await expect(workspace).toBeVisible();
    await page.goForward(); // the arrow went back, as the browser does
    await expect(page.getByRole("heading", { name: "Workspace", level: 1 })).toBeVisible();
  });
});
