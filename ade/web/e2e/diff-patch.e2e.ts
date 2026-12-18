import { execFileSync } from "node:child_process";
import { mkdirSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, readSession, seedIndex, test } from "./app";

test("SQL comments that resemble patch headers keep their file and review anchor", async ({ launch }) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=test", "-c", "user.email=test@example.invalid", ...args], { cwd: repo });
  git("init", "-q", "-b", "main");
  writeFileSync(join(repo, "query.sql"), "select 1;\n-- old comment\n");
  git("add", ".");
  git("commit", "-qm", "base");
  writeFileSync(join(repo, "query.sql"), "select 1;\n-- new comment\n");
  writeFileSync(join(repo, "second.txt"), "another file\n");
  seedIndex(home, [
    { id: "review", title: "Review", cwd: repo, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const app = await launch(home);
  const diff = app.page.getByTestId("diff");
  await expect(diff.locator("[data-slot=diff-review-file-header]")).toHaveText([/query\.sql/, /second\.txt/]);
  await expect(diff.locator('[data-slot="diff-review-hunk"] span[style*="--shiki-light"]').first()).toBeVisible();
  const line = diff.getByText("-- new comment", { exact: true });
  await line.click();
  await app.page.keyboard.press("c");
  await app.page.keyboard.type("keep this");
  await diff.getByRole("button", { name: "Send comment" }).click();
  await diff.getByRole("button", { name: "Send 1 comment" }).click();
  await expect
    .poll(
      () =>
        readSession(home, "review")
          .map(({ event }) => event as { type: string; text?: string })
          .find((event) => event.type === "user")?.text,
    )
    .toContain("- query.sql:2: keep this");
  await app.quit();
});

test("find in diff visits occurrences in folded deleted files and unloaded large files", async ({ launch }) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=test", "-c", "user.email=test@example.invalid", ...args], { cwd: repo });
  git("init", "-q", "-b", "main");
  writeFileSync(join(repo, "a.sql"), "select 3, SELECT 3;\n");
  writeFileSync(join(repo, "b.sql"), "select 0;\n");
  git("add", ".");
  git("commit", "-qm", "base");
  unlinkSync(join(repo, "a.sql"));
  writeFileSync(join(repo, "c.sql"), "select 42; select 42;\n");
  writeFileSync(join(repo, "b.sql"), "select 0;\n".repeat(450) + " ".repeat(250) + "Select 3;\n");
  seedIndex(home, [
    { id: "find", title: "Find", cwd: repo, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const app = await launch(home);
  try {
    const diff = app.page.getByTestId("diff");
    const toggle = diff.getByRole("button", { name: "Find in diff", exact: true });
    await toggle.click();
    const search = diff.getByRole("search");
    const box = search.getByRole("textbox");
    await box.fill("42;");
    await expect
      .poll(() =>
        app.page.evaluate(() => Array.from(CSS.highlights.get("diff-find") ?? [], (range) => range.toString())),
      )
      .toEqual(["42;", "42;"]);
    await box.fill("sElEcT 3");
    await expect(search.getByText("3", { exact: true })).toBeVisible();
    const selected = () =>
      app.page.evaluate(() => {
        const current = CSS.highlights.get("diff-find-current")?.values().next().value as Range | undefined;
        const line = current?.startContainer.parentElement?.closest<HTMLElement>("[data-line]");
        return [current?.toString(), line?.dataset.oldLine, line?.dataset.newLine, !!line?.closest("[inert]")];
      });
    await box.press("Enter");
    await expect.poll(selected).toEqual(["select 3", "1", undefined, false]);
    await box.press("Enter");
    await expect.poll(selected).toEqual(["SELECT 3", "1", undefined, false]);
    await box.press("Enter");
    await expect.poll(selected).toEqual(["Select 3", undefined, "451", false]);
    await expect
      .poll(() =>
        app.page.evaluate(() => {
          const current = CSS.highlights.get("diff-find-current")?.values().next().value as Range;
          const element = current.startContainer.parentElement!;
          const box = current.getBoundingClientRect();
          const bounds = element.closest('[data-slot="diff-review-files"]')!.getBoundingClientRect();
          return (
            box.left >= bounds.left && box.right <= bounds.right && box.top >= bounds.top && box.bottom <= bounds.bottom
          );
        }),
      )
      .toBe(true);
    await search.getByRole("button", { name: "Next match" }).click();
    await expect(search.getByText("1/3")).toBeVisible();
    await box.press("Shift+Enter");
    await expect(search.getByText("3/3")).toBeVisible();
    await box.press("Escape");
    await expect(search).toHaveCount(0);
    await expect(toggle).toBeFocused();
    await toggle.press(process.platform === "darwin" ? "Meta+f" : "Control+f");
    await expect(box).toBeFocused();
    await search.getByRole("button", { name: "Previous match" }).press("Enter");
    await expect(search.getByText("3/3")).toBeVisible();
    await search.getByRole("button", { name: "Close find" }).press("Enter");
    await expect(toggle).toBeFocused();
  } finally {
    await app.quit();
  }
});
