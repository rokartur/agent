import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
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
