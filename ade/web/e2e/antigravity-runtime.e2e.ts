import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, readSession, seedIndex, seedSession, test } from "./app";

test.skip(process.platform === "win32", "The fake CLI is a POSIX executable.");
test("AGT-10: removing the disabled shared Antigravity runtime preserves conversation and profile", async ({
  launch,
}) => {
  const home = newHome(),
    root = join(home, ".agents", "app"),
    runtime = join(root, "antigravity-runtime");
  const account = join(home, ".gemini", "profile-marker");
  mkdirSync(join(home, ".gemini"));
  writeFileSync(account, "kept");
  mkdirSync(runtime, { recursive: true });
  writeFileSync(join(runtime, "version"), "1.5.22");
  writeFileSync(join(runtime, "agy"), '#!/bin/sh\nif [ "$1" = "--version" ]; then echo "agy 1.5.22";fi\nexit 0\n', {
    mode: 0o755,
  });
  seedIndex(home, [
    { id: "sample", title: "Welcome", cwd: home, command: ["missing-cli"], updated: 2 },
    {
      id: "stored",
      title: "Existing conversation",
      cwd: home,
      command: ["agy", "acp"],
      agent_session: "history",
      updated: 1,
    },
  ]);
  seedSession(home, "stored", [
    { seq: 0, at: 1, event: { type: "user", text: "Keep my previous message", attachments: [] } },
  ]);
  const records = readSession(home, "stored");
  const app = await launch(home, { PATH: "/usr/bin:/bin:/usr/sbin:/sbin" }, { inheritEnv: false });
  const { page } = app;
  try {
    const call = (action: string, confirmed: boolean) =>
      invoke(page, "provider_antigravity_runtime", { action, confirmed });
    await expect(call("remove", false)).rejects.toThrow(/Confirm/);
    await expect(call("remove", true)).rejects.toThrow(/disable/);
    await expect(call("install", false)).rejects.toThrow(/Confirm/);
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Providers", exact: true })
      .click();
    await page.locator('[data-provider="antigravity"]').click();
    await expect(page.getByText("Managed runtime 1.5.22", { exact: true })).toBeVisible();
    const remove = page.getByRole("button", { name: "Remove downloaded runtime" });
    await expect(remove).toBeDisabled();
    await page.getByRole("switch", { name: "Enable Antigravity" }).click();
    await expect(remove).toBeEnabled();
    await remove.click();
    const dialog = page.getByRole("dialog", { name: "Remove the shared runtime?" });
    await dialog.getByRole("button", { name: "Cancel" }).click();
    expect(existsSync(runtime)).toBe(true);
    await remove.click();
    await dialog.getByRole("button", { name: "Remove runtime" }).click();
    const install = page.getByRole("button", { name: "Install managed runtime" });
    await expect(install).toBeDisabled();
    expect(existsSync(runtime)).toBe(false);
    await page.getByRole("switch", { name: "Enable Antigravity" }).click();
    await install.click();
    await page.getByRole("dialog", { name: "Install Antigravity?" }).getByRole("button", { name: "Cancel" }).click();
    expect(existsSync(runtime)).toBe(false);
    expect(readSession(home, "stored")).toEqual(records);
    expect(readFileSync(account, "utf8")).toBe("kept");
  } finally {
    await app.quit();
  }
});
