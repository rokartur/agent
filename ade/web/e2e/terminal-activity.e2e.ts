import { mkdirSync, symlinkSync } from "node:fs";
import { join, resolve } from "node:path";
import { expect, newHome, seedIndex, test } from "./app";

const agent = resolve(process.env.ADE_AGENT_CLI ?? "../../cli/target/debug/agent");

test("CLI-12: authenticated hooks update only their own terminal tab", async ({ launch }) => {
  test.skip(process.platform === "win32", "Uses a POSIX login shell");
  const home = newHome();
  const cwd = join(home, "work");
  mkdirSync(cwd);
  symlinkSync(agent, join(cwd, "report"));
  seedIndex(home, [{ id: "hook", title: "Activity", cwd, updated: 1, command: [] }]);
  const app = await launch(home, { SHELL: "/bin/sh" }, { inheritEnv: false });
  const page = app.page;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "hook");
  await page.keyboard.press("ControlOrMeta+j");
  const ready = page.locator("[data-terminal] .xterm-helper-textarea:focus");
  await expect(ready).toHaveCount(1);
  await page.keyboard.press("ControlOrMeta+n");
  const tabs = page.locator('[data-tab^="terminal:"]');
  await expect(tabs).toHaveCount(2);
  await expect(ready).toHaveCount(1);
  const signal = tabs.last().getByRole("img", { name: "Agent working" });
  for (const [start, stop] of [
    ["UserPromptSubmit", "Stop"],
    ["PreToolUse", "Notification"],
    ["PostToolUse", "SessionEnd"],
    ["BeforeAgent", "AfterAgent"],
    ["BeforeTool", '\'{"type":"agent-turn-complete"}\''],
    ["AfterTool", "Stop"],
  ]) {
    await page.keyboard.type("./report hook fixture " + start + "\n");
    await expect(signal).toBeVisible();
    await expect(tabs.first().getByRole("img", { name: "Agent working" })).toHaveCount(0);
    await page.keyboard.type("./report hook fixture " + stop + "\n");
    await expect(signal).toHaveCount(0);
  }
  await app.quit();
});
