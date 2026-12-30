import type { Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, seedDocked as seedIndex, test } from "./app";
import { seedPrefs } from "./sidebar-helpers";

function fixture() {
  const home = newHome(),
    repo = join(realpathSync(home), "repo");
  mkdirSync(repo);
  const git = (...args: string[]) => execFileSync("git", args, { cwd: repo, encoding: "utf8" }).trim();
  git("init", "-q", "-b", "main");
  git("config", "user.name", "Test");
  git("config", "user.email", "test@example.invalid");
  writeFileSync(join(repo, "one.txt"), "base\n");
  writeFileSync(join(repo, ".gitignore"), "ignored.cache\n");
  git("add", ".");
  git("commit", "-qm", "base");
  const row = { id: "s", title: "Review", cwd: repo, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] };
  seedIndex(home, [row]);
  seedPrefs(home, { threadDetailsItems: { gitActions: true } });
  return { home, repo, git, row };
}

async function actions(page: Page) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 2200,
    height: 950,
    deviceScaleFactor: 1,
    mobile: false,
  });
  const region = page.getByRole("region", { name: "Git actions", exact: true });
  await expect(region).toBeVisible();
  return region;
}

test("DIFF-12: cancelling an in-flight local push ends its programs and preserves the finished commit", async ({
  launch,
}) => {
  const { home, repo, git } = fixture();
  const bare = join(home, "upstream.git");
  git("init", "--bare", "-q", bare);
  git("remote", "add", "origin", bare);
  git("switch", "-qc", "feature");
  writeFileSync(join(repo, "one.txt"), "changed\n");
  const hook = join(repo, ".git", "hooks", "pre-push");
  // Git for Windows numbers its shell's processes itself, and /proc has the number Windows knows.
  writeFileSync(
    hook,
    `#!/bin/sh
sleep 60 &
for pid in $$ $!; do cat /proc/$pid/winpid 2>/dev/null || echo $pid; done > ../pids.new
mv ../pids.new ../pids
wait
`,
  );
  chmodSync(hook, 0o755);
  const running = () =>
    readFileSync(join(repo, "..", "pids"), "utf8")
      .trim()
      .split(/\s+/)
      .filter((pid) => {
        try {
          return process.kill(Number(pid), 0);
        } catch {
          return false;
        }
      });
  const { page } = await launch(home);
  const card = await actions(page);
  await card.getByRole("button", { name: "Commit & push" }).click();
  const form = card.getByRole("group", { name: "Commit", exact: true });
  await form.getByLabel("Commit message").fill("keep this");
  await form.getByRole("button", { name: "Commit & push" }).click();
  await expect.poll(() => existsSync(join(repo, "..", "pids"))).toBe(true);
  expect(running()).toHaveLength(2);
  await card.getByRole("button", { name: "Cancel", exact: true }).click({ timeout: 8000 });
  await expect.poll(running, { timeout: 2000 }).toEqual([]);
  await expect(card).toContainText(/Push cancelled\. The commit \w+ is kept\./);
  expect(git("log", "-1", "--format=%s")).toBe("keep this");
  expect(git("--git-dir", bare, "branch", "--list")).toBe("");
});
