import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import { expect, newHome, seedIndex, test } from "./app";

const ghName = process.platform === "win32" ? "gh.exe" : "gh";
let compiledGh: string | undefined;

/** A home whose `bin/gh` answers each command from `answers` (the start of its arguments, its stdout), first match wins. */
function ghHome(answers: [string, unknown][]) {
  const home = newHome();
  const bin = join(home, "bin");
  mkdirSync(bin);
  if (!compiledGh) {
    compiledGh = join(newHome(), ghName);
    execFileSync("rustc", ["e2e/fixtures/gh.rs", "-o", compiledGh]);
  }
  copyFileSync(compiledGh, join(bin, ghName));
  writeFileSync(join(bin, "commands"), answers.map(([prefix]) => prefix).join("\n"));
  answers.forEach(([, reply], index) => {
    writeFileSync(join(bin, `answer-${index}`), typeof reply === "string" ? reply : JSON.stringify(reply));
  });
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] }]);
  return { home, env: { PATH: `${bin}${delimiter}${process.env.PATH}` } };
}

test("FORGE-02: GitHub device sign-in keeps the private grant outside the window and supports sign-out", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "Uses a local POSIX curl fixture");
  const { home, env } = ghHome([]);
  writeFileSync(
    join(home, "bin", "curl"),
    `#!/bin/sh
body=$(cat)
case "$*" in
  *github.com/login/device/code) echo '{"device_code":"test-device-only","user_code":"ABCD-EFGH","verification_uri":"https://github.com/login/device","expires_in":120,"interval":5}' ;;
  *github.com/login/oauth/access_token) case "$body" in
    *test-device-only*) echo '{"access_token":"sample-local-only","expires_in":3600}' ;;
    *) exit 1 ;;
  esac ;;
  *) exit 1 ;;
esac
`,
    { mode: 0o755 },
  );
  const app = await launch(home, { ...env, AGENT_FEATURE_FLAGS: "github_app_client_id=fixture" });
  const page = app.page;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await page.keyboard.press("ControlOrMeta+Comma");
  await page
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Source control", exact: true })
    .click();
  const begin = page.getByRole("button", { name: "Sign in with GitHub App" });
  await begin.click();
  await expect(page.getByText("ABCD-EFGH")).toBeVisible();
  await expect(page.locator("body")).not.toContainText("test-device-only");
  const end = page.getByRole("button", { name: "Sign out of GitHub App" });
  await expect(end).toBeVisible({ timeout: 16000 });
  await expect(page.locator("body")).not.toContainText("sample-local-only");
  await end.click();
  await expect(begin).toBeVisible();
});
