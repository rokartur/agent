import type { Locator, Page } from "@playwright/test";
import { expect } from "./app";

/** Opens the More menu of the pull request in `place` and gives its item `name`. */
export async function more(page: Page, place: Locator, name: string) {
  await place.getByRole("button", { name: "More", exact: true }).click();
  return page
    .getByRole("menuitem", { name, exact: true })
    .or(page.getByRole("menuitemradio", { name, exact: true }))
    .first();
}

export async function choose(page: Page, place: Locator, name: string) {
  await (await more(page, place, name)).click();
}

/** Waits until the menu of the pull request in `place` offers `name`, and closes the menu. */
export async function offers(page: Page, place: Locator, name: string) {
  await expect(await more(page, place, name)).toBeVisible({ timeout: 15_000 });
  await page.keyboard.press("Escape");
}

/** Opens the bubble of the pull request in `place` and gives the field of its review. */
export async function openReview(page: Page, place: Locator) {
  await place.getByRole("button", { name: "Comment or review", exact: true }).click();
  await page
    .getByRole("group", { name: "What to send" })
    .getByRole("button", { name: /^Review/ })
    .click();
  return page.getByRole("textbox", { name: "Review comment", exact: true });
}

export async function submitReview(page: Page, verdict: "comment" | "approve" | "request-changes") {
  await page.getByRole("combobox", { name: "Verdict", exact: true }).selectOption(verdict);
  await page.getByRole("button", { name: "Submit review", exact: true }).click();
}

/** Opens the bubble of the pull request in `place` and gives the field of a plain comment. */
export async function openComment(page: Page, place: Locator) {
  await place.getByRole("button", { name: "Comment or review", exact: true }).click();
  const kinds = page.getByRole("group", { name: "What to send" });
  await kinds.getByRole("button", { name: "Comment", exact: true }).click();
  return page.getByRole("textbox", { name: "Comment", exact: true });
}

/** The button under the field, not the choice of the same name above it. */
export const sendComment = (page: Page) => page.getByRole("button", { name: "Comment", exact: true }).last();
