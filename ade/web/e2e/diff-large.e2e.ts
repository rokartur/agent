import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { closeTarget, expect, newHome, poppedTab, readSession, seedIndex, test } from "./app";

// Exercise both ways a review grows: many files and a single hunk larger than the viewport.
function changedRepo(home: string) {
  const cwd = join(home, "repo");
  mkdirSync(cwd);
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=test", "-c", "user.email=test@example.invalid", ...args], { cwd });
  git("init", "-q", "-b", "main");
  const names = Array.from({ length: 24 }, (_, i) => `file-${String(i).padStart(2, "0")}.txt`);
  for (const name of [...names, "zz-large.txt"]) writeFileSync(join(cwd, name), "before\n");
  git("add", ".");
  git("commit", "-qm", "base");
  for (const name of names) {
    const lines = Array.from({ length: 200 }, (_, i) => `Change ${i} in ${name}`);
    writeFileSync(join(cwd, name), lines.join("\n") + "\n");
  }
  const lines = Array.from({ length: 16_000 }, (_, i) => `Line ${i + 1}`);
  lines[10] = "Review marker near start";
  lines[15_900] = "Review marker near end";
  writeFileSync(join(cwd, "zz-large.txt"), lines.join("\n") + "\n");
  return cwd;
}

test("a large diff remains navigable across pop-out, line search and comments", async ({ launch }) => {
  const home = newHome();
  const id = "large-diff";
  seedIndex(home, [
    { id, title: "Many edits", cwd: changedRepo(home), updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const app = await launch(home, {}, { inheritEnv: false });
  try {
    const page = app.page;
    const diff = page.getByTestId("diff");
    const files = diff.locator("[data-slot=diff-review-files]");
    await expect(files.getByText("Change 1 in file-00.txt", { exact: true })).toBeVisible();
    // A real renderer used over 4 GB when every line was mounted in every window.
    const mounted = () => files.locator("[data-line]").count();
    const initialRows = await mounted();
    expect(initialRows).toBeLessThan(800);
    const tab = page.locator('[data-tab="diff"]');
    await tab.click({ button: "right" });
    await page.getByRole("menuitem", { name: "Pop out" }).click();
    await expect(tab).toHaveCount(0);
    const detached = await poppedTab(app.port, "diff", 2);
    const closedAt = Date.now();
    await closeTarget(app.port, detached);
    await expect(tab).toHaveCount(1);
    await expect(files.getByText("Change 1 in file-00.txt", { exact: true })).toBeVisible();
    const restoredMs = Date.now() - closedAt;
    await files.getByText("Change 1 in file-00.txt", { exact: true }).click();
    const focused = files.locator("[data-line]:focus [data-slot=code-line-content]");
    await page.keyboard.press("End");
    await expect(focused).toHaveText("Change 199 in file-00.txt");
    await page.keyboard.press("Home");
    await expect(focused).toHaveText("before");

    await page.keyboard.press("ControlOrMeta+f");
    const search = diff.getByRole("search", { name: "Find in diff" });
    const input = search.getByRole("textbox");
    await input.fill("review MARKER");
    await expect(search).toContainText("1/2");
    const near = files.getByText("Review marker near start", { exact: true });
    const far = files.getByText("Review marker near end", { exact: true });
    await expect(near).toBeInViewport();
    await input.press("Enter");
    await expect(search).toContainText("2/2");
    await expect(far).toBeInViewport();
    await expect(near).toHaveCount(0);
    const distantRows = await mounted();
    expect(distantRows).toBeLessThan(800);
    await test.info().attach("mounted-lines", {
      body: JSON.stringify({ initialRows, distantRows, restoredMs }),
      contentType: "application/json",
    });
    await input.press("Shift+Enter");
    await expect(near).toBeInViewport();
    await input.press("Shift+Enter");
    await expect(far).toBeInViewport();
    await input.press("Escape");

    await far.click();
    await page.keyboard.press("c");
    await page.keyboard.type("keep this line");
    await diff.getByRole("button", { name: "Send comment" }).click();
    await files.evaluate((node) => node.scrollTo({ top: 0 }));
    await expect(files.getByText("Change 1 in file-00.txt", { exact: true })).toBeInViewport();
    await diff.getByRole("button", { name: "Send 1 comment" }).click();
    await expect
      .poll(
        () =>
          readSession(home, id)
            .map(({ event }) => event as { type: string; text?: string })
            .find((event) => event.type === "user" && event.text?.includes("Review comments"))?.text,
      )
      .toContain("- zz-large.txt:15901: keep this line");
  } finally {
    await app.quit();
  }
});

test("folded files are searchable and staging a virtual hunk applies its entire original patch", async ({ launch }) => {
  const home = newHome();
  const cwd = join(home, "repo");
  mkdirSync(cwd);
  const path = join(cwd, "multi.txt");
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=test", "-c", "user.email=test@example.invalid", ...args], {
      cwd,
      encoding: "utf8",
    });
  git("init", "-q", "-b", "main");
  const base = Array.from({ length: 1300 }, (_, i) => `Base line ${i + 1}\n`);
  const first = base.map((line, i) => (i < 510 ? `First section ${i + 1}\n` : line));
  const both = first.map((line, i) => (i >= 1110 ? `Last section ${i + 1}\n` : line));
  writeFileSync(path, base.join(""));
  git("add", "multi.txt");
  git("commit", "-qm", "base");
  writeFileSync(path, both.join(""));
  seedIndex(home, [
    { id: "large-hunks", cwd, title: "Two hunks", updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const app = await launch(home, {}, { inheritEnv: false });
  try {
    const diff = app.page.getByTestId("diff");
    const source = diff.getByRole("combobox", { name: "Git scope" });
    await source.selectOption("unstaged");
    await diff.getByRole("button", { name: "Collapse multi.txt" }).click();
    await expect(diff.getByRole("button", { name: "Expand multi.txt" })).toBeVisible();
    await expect(diff.locator("[data-line]")).toHaveCount(0);
    await diff.getByRole("button", { name: "Find in diff" }).click();
    const search = diff.getByRole("textbox", { name: "Search diff lines" });
    await search.fill("Last section 1250");
    await expect(diff.getByText("Last section 1250", { exact: true })).toBeInViewport();
    await search.press("Escape");
    const list = diff.locator("[data-slot=diff-review-files]");
    await list.evaluate((node) => node.scrollTo({ top: 0 }));
    await diff.getByRole("button", { name: "Stage hunk 1 in multi.txt" }).click();
    await expect.poll(() => git("show", ":multi.txt") === first.join("")).toBe(true);
    expect(readFileSync(path, "utf8")).toBe(both.join(""));
    await source.selectOption("staged");
    await diff.getByRole("button", { name: "Unstage hunk 1 in multi.txt" }).click();
    await expect.poll(() => git("show", ":multi.txt") === base.join("")).toBe(true);
    expect(readFileSync(path, "utf8")).toBe(both.join(""));
  } finally {
    await app.quit();
  }
});
