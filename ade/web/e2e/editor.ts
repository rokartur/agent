// The editor of a text file. Its text is the value of a multiline field; the caret's line is on the frame around it.
import type { Locator, Page } from "@playwright/test";
import { expect } from "./app";

export const EDITOR = '[data-testid="file"] [aria-multiline="true"]';

/** The caret stands in a line of the file on screen that reads `wanted`. */
export async function onLine(scope: Page | Locator, wanted: string) {
  const file = scope.locator('[data-testid="file"][data-line]:visible');
  await expect
    .poll(async () => {
      const line = Number(await file.getAttribute("data-line"));
      return (await file.locator('[aria-multiline="true"]').inputValue()).split("\n")[line - 1];
    })
    .toBe(wanted);
}
