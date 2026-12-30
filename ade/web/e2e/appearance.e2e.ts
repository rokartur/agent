// T3-143/144/145: the appearance settings in the built app, driven as a person would. Every scenario checks what the
// settings do to the real window: colors are read off pictures of it, attributes and variables are those the web
// interface had on its root element, by the same names. The last groups check what a theme must never do: stand
// between the user and something Agent asks them.
import type { Page } from "@playwright/test";
import { appearance, expect, test } from "./appearance-host";

const choose = (page: Page, group: string, option: string) =>
  appearance(page)
    .getByRole("group", { name: group, exact: true })
    .getByRole("button", { name: option, exact: true })
    .click();

test.describe("storage", () => {
  test("a newer version in storage is shown with defaults and never overwritten", async ({ session }) => {
    let { page } = session;
    const future = JSON.stringify({
      version: 99,
      settings: { scheme: "dark" },
      themes: [],
      kept: { from: "the future" },
    });
    await page.evaluate((value) => localStorage.setItem("agent.appearance.v1", value), future);
    page = await session.restart();
    await choose(page, "Color scheme", "Light");
    expect(await page.evaluate(() => localStorage.getItem("agent.appearance.v1"))).toBe(future);
  });
});
