// FORGE-07: a review written in a private session is that session's own. An ordinary session of the same project never
// shows it or stores it, and keeps its own draft of the same pull request on disk.
import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import type { Page } from "@playwright/test";
import { join } from "node:path";
import { EXE, PR, record } from "./agent-bridge";
import { backToThread } from "./app";
import { expect, openExisting, test } from "./serve-fixture";

const PRIVATE = "Cobalt private review";
const ORDINARY = "Ordinary review";

async function draft(page: Page) {
  await page.keyboard.press("ControlOrMeta+k");
  await page.keyboard.type("Show pull requests");
  await page.keyboard.press("Enter");
  const region = page.getByRole("region", { name: "Pull requests and issues" });
  await region.getByRole("button", { name: /#9 Add API/ }).click();
  await region.getByRole("button", { name: "Comment or review", exact: true }).click();
  await page
    .getByRole("group", { name: "What to send" })
    .getByRole("button", { name: /^Review/ })
    .click();
  return page.getByRole("textbox", { name: "Review comment", exact: true });
}

test("FORGE-07: a private session's review draft stays its own and off the disk", async ({ shared }) => {
  const bin = join(shared.home, "bin");
  execFileSync("rustc", ["e2e/fixtures/forge-gh.rs", "-o", join(bin, "gh" + EXE)]);
  writeFileSync(join(bin, "calls"), "");
  record(bin, [
    ["pr list", [PR]],
    ["pr view 9", PR],
    ["pr diff 9", "diff --git a/a b/a\n"],
    ["api graphql", { data: { repository: { pullRequest: { reviewThreads: { nodes: [] }, files: { nodes: [] } } } } }],
  ]);
  shared.startCLI({ noSession: true });
  const server = await shared.attach();
  const app = await shared.open();
  const { page } = app;
  const chat = page.getByTestId("chat");
  const stored = () => page.evaluate(() => JSON.stringify({ ...localStorage }));
  await openExisting(page, server.session, "Running");
  await expect(page.getByRole("button", { name: "Thread actions for Private session" })).toBeVisible();
  const hidden = (await chat.getAttribute("data-thread"))!;
  await (await draft(page)).fill(PRIVATE);
  expect(await stored()).not.toContain(PRIVATE);
  await page.keyboard.press("Escape");

  await page.keyboard.press("ControlOrMeta+n");
  await expect(chat).toBeVisible();
  await expect(chat).not.toHaveAttribute("data-thread", hidden);
  // It has no thread at all until the new one is made.
  await expect(chat).toHaveAttribute("data-thread", /.+/);
  const ordinary = (await chat.getAttribute("data-thread"))!;
  const own = await draft(page);
  await expect(own).toHaveValue("");
  await own.fill(ORDINARY);
  await expect.poll(stored).toContain(ORDINARY);
  await page.keyboard.press("Escape");

  // One more word in the private session neither stores its draft nor drops the ordinary one.
  await backToThread(page);
  await page.locator(`[data-session="${hidden}"]`).click();
  await expect(chat).toHaveAttribute("data-thread", hidden);
  const back = await draft(page);
  await expect(back).toHaveValue(PRIVATE);
  await back.fill(PRIVATE + ", more");
  expect(await stored()).toContain(ORDINARY);
  expect(await stored()).not.toContain(PRIVATE);
  await app.quit();

  const next = await shared.open();
  await next.page.locator(`[data-session="${ordinary}"]`).click();
  await expect(next.page.getByTestId("chat")).toHaveAttribute("data-thread", ordinary);
  await expect(await draft(next.page)).toHaveValue(ORDINARY);
  expect(await next.page.evaluate(() => JSON.stringify({ ...localStorage }))).not.toContain(PRIVATE);
  await next.quit();
});
