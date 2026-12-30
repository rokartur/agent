import type { Locator, Page } from "@playwright/test";
import { existsSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, openExisting, test } from "./serve-fixture";
import { capture, chat, dialog, input, openSource, original, prompts, replies, submit } from "./serve-command-fixture";

async function command(page: Page, text: string) {
  await submit(page, text + " ");
  const panel = dialog(page, text.split(" ")[0]!);
  await expect(panel).toBeVisible();
  return panel;
}

async function done(panel: Locator) {
  await panel.getByRole("button", { name: "Done" }).click();
  await expect(panel).toHaveCount(0);
}

async function rejected(page: Page, text: string, reason: string) {
  await submit(page, text + " ");
  await expect(chat(page).getByRole("alert")).toContainText(reason);
  // While the window still shows a turn, a refused command comes back as it was typed, with its last space.
  await expect.poll(async () => (await input(page).inputValue()).trimEnd()).toBe(text);
}

function settings(home: string) {
  return JSON.parse(readFileSync(join(home, ".agents", "settings.json"), "utf8"));
}

for (const [style, levels] of [
  ["ponytail", ["off", "lite", "full", "ultra"]],
  ["caveman", ["off", "full", "ultra", "wenyan"]],
] as const) {
  test("/" + style + " shows every supported level, saves it and rejects an unknown value", async ({ shared }) => {
    const { page, server } = await openSource(shared);
    const { home, model } = shared;
    const baseline = server.history();
    const name = "/" + style;
    const available = "Levels: " + levels.join(", ");
    const current = async (value: string) => {
      const panel = await command(page, name);
      await expect(panel.locator("pre")).toHaveText(value + ". " + available);
      if (value === levels.at(-1)) await capture(page, style);
      await done(panel);
    };
    await current("off");
    for (const level of [...levels.slice(1), "off"]) {
      const save = await command(page, name + " " + level);
      await expect(save.locator("pre")).toHaveText("Level set to " + level);
      await done(save);
      await expect.poll(() => settings(home)[style]).toBe(level);
      await current(level);
      if (level === levels.at(-1)) {
        await rejected(page, name + " bogus", "Unknown " + style + " level bogus. " + available);
        expect(settings(home)[style]).toBe(level);
      }
    }
    expect(server.history()).toEqual(baseline);
    expect(model.requests).toHaveLength(1);
  });
}

test("CMD-70 CMD-71: /auto-review allows a denied call once by number or for the session, and /permissions takes it back", async ({
  shared,
}) => {
  const { home, cwd, model } = shared;
  const settings = join(home, ".agents", "settings.json");
  writeFileSync(settings, JSON.stringify({ ...JSON.parse(readFileSync(settings, "utf8")), permission_mode: "auto" }));
  const { page, server } = await openSource(shared);
  const none = await command(page, "/auto-review");
  await expect(none).toContainText("The auto-mode reviewer has denied no calls in this session.");
  await done(none);
  const write = (file: string) => ({
    tool: { id: "write-" + file + model.requests.length, name: "Bash", input: { command: `echo line >> ${file}.txt` } },
  });
  const lines = (file: string) =>
    existsSync(join(cwd, file + ".txt"))
      ? readFileSync(join(cwd, file + ".txt"), "utf8")
          .trim()
          .split(/\r?\n/).length
      : 0;
  const turns = (count: number) =>
    expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(count);
  model.reviewReplies.push({ text: "DENY Not asked for" }, { text: "DENY Not asked for either" });
  model.replies.push(write("pears"), write("plums"), { text: "Both were denied." });
  await submit(page, "Look around.");
  await turns(2);
  expect([lines("pears"), lines("plums")]).toEqual([0, 0]);
  await rejected(page, "/auto-review 3", "Usage: /auto-review <1-2> [once|session]");

  // The newest denial is number 1. Allowed once, the same call is reviewed again after its use.
  model.replies.push(write("plums"), { text: "Plums written." });
  await submit(page, "/auto-review 1 ");
  await turns(3);
  expect([lines("pears"), lines("plums")]).toEqual([0, 1]);
  model.reviewReplies.push({ text: "DENY Only once" });
  model.replies.push(write("plums"), { text: "Denied again." });
  await submit(page, "Once more.");
  await turns(4);
  expect(lines("plums")).toBe(1);

  const list = await command(page, "/auto-review");
  await expect(list).toContainText("Denied by the auto-mode reviewer: 2");
  await capture(page, "auto-review");
  model.replies.push(write("pears"), write("pears"), { text: "Pears written twice." });
  await list.getByRole("button", { name: /^Allow for this session · Command: .*pears/ }).click();
  await expect(list).toHaveCount(0);
  await turns(5);
  expect(lines("pears")).toBe(2);
  // The request to retry never repeats the text the model wrote.
  await expect(prompts(page).last()).not.toContainText("pears.txt");

  const modes = await command(page, "/permissions");
  await modes.getByRole("button", { name: /^Remove session approval · .*pears/ }).click();
  await expect(modes).toContainText("Approval removed.");
  await done(modes);
  model.reviewReplies.push({ text: "DENY Taken back" });
  model.replies.push(write("pears"), { text: "Pears denied." });
  await submit(page, "And again.");
  await turns(6);
  expect(lines("pears")).toBe(2);

  const { terminal } = server;
  const key = (char: string, mods = 0) =>
    terminal.send({ input: { type: "key", mods, state: 0, kind: "press", char } });
  terminal.prompt("/auto-review");
  await expect.poll(terminal.screen).toContain("Allow one with /auto-review <n> (once)");
  // Ctrl+X Y: the newest denial, for the session.
  model.replies.push(write("pears"), { text: "Pears again." });
  key("x", 2);
  key("y");
  await turns(7);
  expect(lines("pears")).toBe(3);

  // The terminal's panel: Tab to Deny, add a rule, delete it, then remove the approval on the last card.
  const denied = () => JSON.parse(readFileSync(settings, "utf8")).permissions?.deny ?? [];
  terminal.prompt("/permissions");
  await expect.poll(terminal.screen).toContain("enter use this mode");
  for (let card = 0; card < 3; card++) terminal.key("Tab");
  key("a");
  terminal.prompt("Edit(secrets/**)");
  await expect.poll(denied).toEqual(["Edit(secrets/**)"]);
  key("d");
  await expect.poll(denied).toEqual([]);
  terminal.key("Right");
  await expect.poll(terminal.screen).toContain("d remove");
  key("d");
  await expect.poll(terminal.screen).toContain('No "don\'t ask again" grants in this session.');
  terminal.key("Esc");
});

test("/status, /hooks and /sandbox answer during a turn, and the sandbox holds a command in the project", async ({
  shared,
}) => {
  const { home, cwd, model } = shared;
  const path = join(home, ".agents", "settings.json");
  const settings = () => JSON.parse(readFileSync(path, "utf8"));
  // A hook writes where it was told the project is: the session itself works in a subfolder.
  const seen = join(home, "hook.txt");
  const hook = { type: "command", command: `printf '%s' "$AGENT_PROJECT_DIR" > "${seen.replaceAll("\\", "/")}"` };
  writeFileSync(
    path,
    JSON.stringify({
      ...settings(),
      hooks: { UserPromptSubmit: [{ hooks: [hook] }], PreToolUse: [{ matcher: "Edit", hooks: [hook] }] },
      before_tool: [{ match: "WebFetch", command: "./check-address.sh" }],
    }),
  );
  mkdirSync(join(cwd, ".git"), { recursive: true });
  mkdirSync(join(cwd, "packages"));
  model.replies.push({ text: "Original answer." });
  shared.startCLI({ directory: join(cwd, "packages") });
  const server = await shared.attach();
  const app = await shared.open();
  const { page } = app;
  await openExisting(page, server.session, "Running");
  await submit(page, original);
  await expect(replies(page)).toHaveText([/Original answer\./]);
  if (process.platform !== "win32") expect(readFileSync(seen, "utf8")).toBe(realpathSync(cwd));
  const release = model.pause({ text: "Still answering." });
  let backed = false;
  try {
    await submit(page, "Take your time.");
    await expect(replies(page).last()).toContainText("Still answering.");
    const status = await command(page, "/status");
    for (const row of ["Version", server.session, "Model", "Permissions", "MCP servers", "Context"])
      await expect(status.locator("pre")).toContainText(row);
    await capture(page, "status");
    await done(status);
    const hooks = await command(page, "/hooks");
    await expect(hooks.locator("pre")).toContainText("- UserPromptSubmit [*] (settings): printf");
    await expect(hooks.locator("pre")).toContainText("- PreToolUse [Edit] (settings)");
    await expect(hooks.locator("pre")).toContainText("- before_tool [WebFetch]: ./check-address.sh");
    await done(hooks);
    const sandbox = await command(page, "/sandbox");
    await expect(sandbox.locator("pre")).toContainText("mode: off");
    backed = /backend: (macOS|Linux)/.test(await sandbox.locator("pre").innerText());
    await sandbox.getByRole("button", { name: "Set to workspace-write" }).click();
    await expect(sandbox.locator("pre")).toContainText("mode: workspace-write");
    await expect(sandbox.locator("pre")).toContainText("network: blocked");
    await done(sandbox);
    expect(settings().sandbox).toMatchObject({ mode: "workspace-write", network: false });
  } finally {
    release();
  }
  await expect(chat(page).getByRole("button", { name: "Stop", exact: true })).toHaveCount(0);

  const outside = join(home, "outside.txt");
  const run = async (id: string, script: string) => {
    model.replies.push({ tool: { id, name: "Bash", input: { command: script } } }, { text: "Ran " + id + "." });
    await submit(page, "Run " + id + ".");
    const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
    await expect(allow.or(replies(page).filter({ hasText: "Ran " + id + "." }))).toBeVisible();
    if (await allow.isVisible()) await allow.click();
    await expect(replies(page).last()).toContainText("Ran " + id + ".");
    return JSON.stringify(model.requests.at(-1)!.messages.at(-1));
  };
  // Without a sandbox on this system, always so on Windows, the command is refused and not run in the open.
  const result = await run("inside", `echo in > inside.txt; echo out > '${outside}'`);
  expect(existsSync(join(cwd, "packages", "inside.txt"))).toBe(backed);
  // The sandbox leaves /tmp writable, and a home of these tests may be there.
  expect(existsSync(outside)).toBe(backed && /^(\/private)?\/tmp\//.test(home));
  if (!backed) expect(result).toContain("OS sandboxing is unavailable");
  if (process.platform === "darwin") expect(backed).toBe(true);
  await rejected(page, "/sandbox everything", "Unknown sandbox mode");
  await done(await command(page, "/sandbox read-only"));
  await run("readonly", "echo again > second.txt");
  expect(existsSync(join(cwd, "packages", "second.txt"))).toBe(false);
  await done(await command(page, "/sandbox off"));
  await run("free", `echo out > '${outside.replaceAll("\\", "/")}'`);
  expect(existsSync(outside)).toBe(true);
});
