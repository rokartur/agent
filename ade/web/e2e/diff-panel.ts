import type { Locator } from "@playwright/test";

const row = (diff: Locator, name: string | RegExp) => {
  const page = diff.page();
  const exact = typeof name === "string";
  return page
    .getByRole("menuitemradio", { name, exact })
    .or(page.getByRole("menuitemcheckbox", { name, exact }))
    .or(page.getByRole("menuitem", { name, exact }));
};

export const scopeButton = (diff: Locator) => diff.getByRole("button", { name: /^Diff scope: / });

/** Chooses what the Diff tab shows: a row of its scope menu, or one of the "Turn" or "Commits" menu in it. */
export async function showScope(diff: Locator, name: string | RegExp, within?: "Turn" | "Commits") {
  await scopeButton(diff).click();
  if (within) await row(diff, within).click();
  await row(diff, name).first().click();
}

/** Chooses what the branch is compared with: "Automatic" or a ref. */
export async function compareWith(diff: Locator, base: string) {
  await diff.getByRole("button", { name: /^Change comparison target\./ }).click();
  await row(diff, base).click();
}

/** Chooses a checkout of the repository by its place in the menu. */
export async function showCheckout(diff: Locator, at: number) {
  await diff.getByRole("button", { name: /^Repository: / }).click();
  await row(diff, /./).nth(at).click();
}

/** Opens the menu of what has no button of its own and gives one of its rows. */
export async function moreAction(diff: Locator, name: string) {
  await diff.getByRole("button", { name: "More diff actions" }).click();
  return row(diff, name);
}
