import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { chat, dialog, openSource, replies, submit } from "./serve-command-fixture";
import { expect, test, type Shared } from "./serve-fixture";

const windows = process.platform === "win32";

/** The tool's name, a command that prints `mark` and its argument in that shell alone, and the mark. */
type Shell = { name: "Bash" | "PowerShell" | "Cmd"; command: (step: string) => string; mark: string };
const bash: Shell = { name: "Bash", command: (step) => "echo mark-${BASH_VERSION:+bash}-" + step, mark: "mark-bash" };
const powershell = (version: number): Shell => ({
  name: "PowerShell",
  command: (step) => `"mark-$($PSVersionTable.PSVersion.Major)-${step}"`,
  mark: `mark-${version}`,
});
// The runner has Git for Windows, so auto takes its Bash.
const SHELLS = {
  auto: bash,
  bash,
  pwsh: powershell(7),
  powershell: powershell(5),
  cmd: { name: "Cmd", command: (step) => "echo mark-%CMDEXTVERSION%-" + step, mark: "mark-2" } satisfies Shell,
};

function configure(shared: Shared, shell: string) {
  const file = join(shared.home, ".agents", "settings.json");
  const read = () => JSON.parse(readFileSync(file, "utf8"));
  // Trusted in the file, not by --trust: the window starts the second server itself.
  writeFileSync(file, JSON.stringify({ ...read(), shell, trusted_projects: [shared.cwd] }));
  return read;
}

const shellSetting = (page: Page) => page.getByRole("combobox", { name: "Windows command shell", exact: true });

async function openGeneral(page: Page) {
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "General", exact: true })
    .click();
  // The page opens for the chat's project, where the values of this device are read-only.
  await settings.getByRole("tab", { name: "This device" }).click();
  return settings;
}

/** A tool call from the model, then a `!` command: both run in `shell`, and the model reads both outputs. */
async function runsIn({ model }: Shared, page: Page, shell: Shell, step: string) {
  const { name } = shell;
  // Each step prints a mark of its own, or the wait for the `!` command would end at an earlier step's output.
  const command = shell.command(step);
  const mark = `${shell.mark}-${step}`;
  const from = model.requests.length;
  model.replies.push(
    { tool: { id: `toolu_${step}`, name, input: { command } } },
    { text: `Ran ${step}.` },
    { text: `Read ${step}.` },
  );
  await submit(page, `Run ${step}.`);
  await chat(page).getByRole("button", { name: "Allow once", exact: true }).click();
  await expect(replies(page).last()).toContainText(`Ran ${step}.`);

  await submit(page, `!${command}`);
  const review = dialog(page, "Run local command?");
  await expect(review).toContainText(command);
  await review.getByRole("button", { name: "Run command", exact: true }).click();
  await expect(chat(page).locator('[data-shell-result="completed"]').last()).toContainText(mark);
  await submit(page, `Read ${step}.`);
  await expect(replies(page).last()).toContainText(`Read ${step}.`);

  const requests = model.requests.slice(from);
  expect(requests).toHaveLength(3);
  for (const request of requests) {
    const offered = (request.tools as { name: string }[]).map((tool) => tool.name);
    expect(offered.filter((tool) => ["Bash", "PowerShell", "Cmd"].includes(tool))).toEqual([name]);
    // Calls made under an earlier shell's name too.
    const blocks = request.messages.flatMap(({ content }) => (typeof content === "string" ? [] : content));
    const called = blocks.filter((block) => block.type === "tool_use") as { name?: string }[];
    expect(called.map((call) => call.name)).toEqual(called.map(() => name));
  }
  expect(JSON.stringify(requests[1]!.messages.at(-1))).toContain(mark);
  const typed = JSON.stringify(requests[2]!.messages.at(-1));
  expect(typed).toContain("Ran `");
  expect(typed).toContain(mark);
}

for (const [from, to] of [
  ["auto", "powershell"],
  ["powershell", "pwsh"],
  ["pwsh", "cmd"],
  ["cmd", "bash"],
  ["bash", "auto"],
] as const) {
  test(`SET-30 and DYN-02: ${to} chosen in Settings replaces ${from} once the session restarts`, async ({ shared }) => {
    test.skip(!windows, "Only Windows has the shell setting.");
    test.setTimeout(150_000);
    const read = configure(shared, from);
    const { app, page, server } = await openSource(shared);
    await runsIn(shared, page, SHELLS[from], "first");

    const settings = await openGeneral(page);
    await shellSetting(page).click();
    await page.getByRole("option", { name: to, exact: true }).click();
    await expect.poll(() => read().shell).toBe(to);
    await settings.getByRole("button", { name: "Done", exact: true }).click();
    await runsIn(shared, page, SHELLS[from], "second");

    await app.quit();
    await shared.stopServer();
    const reopened = await shared.open();
    await runsIn(shared, reopened.page, SHELLS[to], "third");
    // The session keeps one name for all three calls, so any later shell can read it.
    expect(JSON.stringify(server.history()).match(/"type":"tool_use"/g)).toHaveLength(3);
    expect(JSON.stringify(server.history())).not.toMatch(/"name":"(PowerShell|Cmd)"/);
  });
}

test("SET-30: macOS and Linux keep Bash whatever `shell` says and offer no choice of it", async ({ shared }) => {
  test.skip(windows, "Windows takes the setting.");
  configure(shared, "cmd");
  const { app, page } = await openSource(shared);
  await runsIn(shared, page, bash, "first");
  const settings = await openGeneral(page);
  await expect(settings.getByRole("switch", { name: "Load login shell environment" })).toBeVisible();
  await expect(shellSetting(page)).toHaveCount(0);
  await settings.getByRole("button", { name: "Done", exact: true }).click();
  await app.quit();
  await shared.stopServer();
  const reopened = await shared.open();
  await runsIn(shared, reopened.page, bash, "second");
});
