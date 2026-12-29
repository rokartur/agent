import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { chat, input, openSource, replies, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

test("CHAT-86: star, shortcut, order and visibility in the active model picker", async ({ shared }) => {
  const { page } = await openSource(shared);
  const path = join(shared.home, ".agents", "app", "settings.json");
  const favorites = () => (existsSync(path) ? (JSON.parse(readFileSync(path, "utf8")).favorite_models ?? []) : []);
  const model = (name: string) => chat(page).getByRole("button", { name: "Model: fixture/" + name, exact: true });
  const row = (name: string) => page.getByRole("menuitemradio", { name: "fixture/" + name, exact: true });
  const item = (name: string) => page.getByRole("menuitem", { name, exact: true });
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const close = async () => {
    await page.keyboard.press("Escape");
    await expect(page.getByRole("menuitemradio")).toHaveCount(0);
  };
  const open = async (name = "first") => {
    if (!(await row(name).isVisible())) await model(name).click();
    await expect(row(name)).toHaveAttribute("aria-checked", "true");
  };
  const act = async (name: string, action: string) => {
    await row(name).hover();
    await button("Manage fixture/" + name).click();
    await item(action).click();
    await close();
  };
  await input(page).fill("Leave this draft alone");
  await open();
  await row("second").hover();
  await button("Favorite fixture/second").click();
  await expect.poll(favorites).toEqual(["agent serve/fixture/second"]);
  await open();
  await expect(page.getByRole("menuitemradio").first()).toHaveAccessibleName("fixture/second");
  await expect(button("Unfavorite fixture/second")).toBeVisible();
  await row("second").hover();
  await page.keyboard.press("ControlOrMeta+d");
  await expect.poll(favorites).toEqual([]);
  await open();
  await act("second", "Move up");
  await open();
  await expect(page.getByRole("menuitemradio").first()).toHaveAccessibleName("fixture/second");
  await act("first", "Hide model");
  await open();
  await expect(row("first")).toContainText("Hidden");
  await row("second").click();
  await expect(page.getByRole("menuitemradio")).toHaveCount(0);
  await open("second");
  await expect(row("first")).toHaveCount(0);
  await item("Show more").click();
  await expect(item("Show less")).toBeVisible();
  await act("first", "Show model");
  await open("second");
  await expect(row("first")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(input(page)).toHaveValue("Leave this draft alone");
  shared.model.replies.push({ text: "Selected second." });
  await submit(page, "Verify provider.");
  await expect(replies(page).last()).toContainText("Selected second.");
  expect(shared.model.requests.map((request) => request.model)).toEqual(["first", "second"]);
});

test("CHAT-90: changing effort display never changes the effort selected by the provider", async ({ shared }) => {
  const { page } = await openSource(shared);
  const effort = chat(page).getByRole("button", { name: /^Effort: / });
  await expect(effort).toBeVisible();
  const before = await effort.getAttribute("aria-label");
  const change = async (value: string) => {
    await page.keyboard.press("ControlOrMeta+Comma");
    const nav = page.getByRole("navigation", { name: "Settings pages" });
    await nav.getByRole("button", { name: "Appearance", exact: true }).click();
    await page.getByRole("combobox", { name: "Effort display" }).click();
    await page.getByRole("option", { name: value, exact: true }).click();
    // The Appearance page has one of its own under the one of the settings.
    await page
      .getByRole("region", { name: "Settings", exact: true })
      .getByRole("button", { name: "Done", exact: true })
      .first()
      .click();
    await expect(nav).toHaveCount(0);
    await expect(effort).toHaveAttribute("aria-label", before!);
  };
  await change("Bars");
  const bars = effort.locator("[data-effort-bars]");
  await expect(bars).toBeVisible();
  await expect(bars.locator("span")).toHaveCount(5);
  await effort.click();
  const choice = page.getByRole("menuitemradio", { checked: true });
  await expect(choice).toContainText(before!.slice("Effort: ".length));
  await page.keyboard.press("Escape");
  await change("Label");
  await expect(bars).toHaveCount(0);
  await expect(effort).toHaveText(before!.slice("Effort: ".length));
  expect(shared.model.requests).toHaveLength(1);
});
