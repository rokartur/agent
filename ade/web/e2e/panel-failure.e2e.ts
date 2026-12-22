import { join } from "node:path";
import type { Candidate_Serialize } from "../src/desktop-bindings";
import { expect, invoke, test } from "./app";
import {
  buildFolder,
  composer,
  desktopHome,
  desktopState,
  FAST,
  front,
  frontendState,
  menuAction,
} from "./desktop-fixtures";

test("WIN-25: a failed panel is recoverable while drafts and the native frontend menu stay available", async ({
  launch,
}) => {
  const home = desktopHome();
  const app = await launch(home, { ...FAST, AGENT_FEATURE_FLAGS: "phones" });
  const { page } = app;
  await front(page, "a");
  await composer(page).fill("Keep this draft during recovery.");
  // Fail only the creation of a new Device panel, including React's own immediate retry.
  // Leave the shell, error view and all existing panels unaffected.
  const restore = await page.evaluateHandle(() => {
    const original = Element.prototype.setAttribute;
    Element.prototype.setAttribute = function (name, value) {
      if (name === "data-testid" && value === "device") throw new Error("Fixture device view failed");
      return original.call(this, name, value);
    };
    return () => {
      Element.prototype.setAttribute = original;
    };
  });
  const toggle = page.getByRole("button", { name: "Right panel", exact: true });
  if ((await toggle.getAttribute("aria-pressed")) === "false") await toggle.click();
  await page.getByRole("button", { name: "New panel tab", exact: true }).click();
  await page.getByRole("menuitem", { name: "Device", exact: true }).click();
  const failure = page.getByRole("alert").filter({ hasText: "Could not display this view" });
  await expect(failure).toBeVisible();
  await expect(failure.locator("pre")).toBeHidden();
  await failure.getByText("Error details").click();
  await expect(failure.locator("pre")).toHaveText("Fixture device view failed");
  await expect(composer(page)).toHaveValue("Keep this draft during recovery.");
  await composer(page).press("End");
  await composer(page).press("x");
  const input = buildFolder(join(home, "temporary-view"), "Alternate view");
  const candidate = (await invoke(page, "desktop_frontend_check", { input })) as Candidate_Serialize;
  await invoke(page, "desktop_frontend_use", { selection: candidate.selection });
  await expect.poll(async () => (await desktopState(page)).menu).toContain("View › Restore Bundled Frontend");
  await menuAction(page, "restore-frontend");
  await expect.poll(async () => (await frontendState(page)).saved).toBeNull();
  await expect(failure).toBeVisible();
  await restore.evaluate((reset) => reset());
  await restore.dispose();
  await failure.getByRole("button", { name: "Try again" }).click();
  await expect(failure).toHaveCount(0);
  await expect(page.getByTestId("device")).toBeVisible();
  await expect(composer(page)).toHaveValue("Keep this draft during recovery.x");
  await app.quit();
});
