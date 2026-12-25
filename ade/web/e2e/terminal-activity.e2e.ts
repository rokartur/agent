import { spawnSync } from "node:child_process";
import { mkdirSync, symlinkSync } from "node:fs";
import { join, resolve } from "node:path";
import { expect, newHome, seedIndex, test } from "./app";

const agent = resolve(process.env.ADE_AGENT_CLI ?? "../../cli/target/debug/agent");

test("CLI-13: status follows the working directory, including nested worktrees", async ({ launch }) => {
  const home = newHome();
  const project = join(home, "orchard");
  const sub = join(project, "pears");
  const other = join(home, "unrelated");
  mkdirSync(sub, { recursive: true });
  mkdirSync(other);
  seedIndex(
    home,
    [project, sub, other].map((cwd, i) => ({ id: "row" + i, title: "Thread " + i, cwd, updated: 3 - i, command: [] })),
  );
  const socket = join(home, ".agents", "app", "ade.sock");
  const status = (args: string[], explicit = false) =>
    spawnSync(agent, ["status", ...args], {
      cwd: sub,
      encoding: "utf8",
      env: { HOME: home, USERPROFILE: home, PATH: process.env.PATH, ...(explicit ? { AGENT_SOCKET: socket } : {}) },
    });
  expect(status([]).stderr).toContain("Usage: agent status <text>");
  expect(status(["Offline"]).stderr).toContain("ADE is not running");
  const app = await launch(home);
  const row = (n: number) => app.page.locator(`[data-session="row${n}"]`);
  await expect(row(0)).toBeVisible();
  for (const [text, expected, explicit] of [
    ["Collecting pears\nPrivate second line", "Collecting pears", false],
    ["ą".repeat(220), "ą".repeat(200), true],
  ] as const) {
    const sent = status([text], explicit);
    expect(sent.status, sent.stderr).toBe(0);
    for (const n of [0, 1]) await expect(row(n).locator(".sb-project")).toHaveText(expected);
    await expect(row(2)).not.toContainText(expected);
  }
  await app.quit();
});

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
