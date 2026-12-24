import type { Locator, Page } from "@playwright/test";
import { cpSync, renameSync, rmSync, copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { invoke } from "./app";
import { capture, chat, dialog, input, openSource, replies, submit } from "./serve-command-fixture";
import { expect, openExisting, test } from "./serve-fixture";

async function close(panel: Locator) {
  await panel.getByRole("button", { name: "Done" }).click();
  await expect(panel).toHaveCount(0);
}

function plugin(home: string) {
  const dir = join(home, ".agents", "plugins", "records");
  mkdirSync(dir, { recursive: true });
  copyFileSync("e2e/fixtures/serve-panel.cjs", join(dir, "panel.cjs"));
  writeFileSync(
    join(dir, "plugin.json"),
    JSON.stringify({
      version: "1.0.0",
      command: [process.execPath, "panel.cjs"],
      commands: [{ name: "records", description: "Inspect a record" }],
    }),
  );
}

// Keep a fixed expectation, independent of the registry implementation used by the server.
const commands = [
  "help clear new resume rename-title rename rewind rename-title-ai clone branch import export workspace",
  "add-dir cd pwd model settings config theme permissions approvals auto-review thinking effort init memory",
  "code-mode fast ponytail caveman voice context context-window copy copy-session-path session status hotkeys",
  "raw vim statusline hooks sandbox keybindings terminal-setup compact handoff plan code-review eval-builder",
  "todos plugins skills trust untrust reload reload-skills mcp usage cost stats release-notes history changes",
  "git diff skill-usage rtk tasks agents ps workflows goal btw worktree login logout account detach attach back",
  "move env quit",
]
  .join(" ")
  .split(" ");

function checkHelp(text: string, extra: string[] = []) {
  const [header, ...lines] = text.split("\n");
  const expected = [...commands, ...extra, "skill:<name>", "prompt:<name>", "profile:<name>"];
  expect(header).toBe(expected.length + " commands");
  expect(lines.map((line) => line.split("\t")[0]!.trimEnd())).toEqual(expected.map((name) => "/" + name));
  for (const line of lines) expect(line).toMatch(/^\/[^\s]+ *\t\S.+/);
  const count = extra.length ? 1 : 0;
  expect(lines.slice(-3).map((line) => line.split("\t")[1])).toEqual([
    "run a skill (" + count + " loaded)",
    "run a prompt (" + count + " loaded)",
    "turn a skill profile on or off (" + count + " defined)",
  ]);
}

test("/help and /hotkeys are available mid-turn with complete private descriptions and native key labels", async ({
  shared,
}) => {
  const { page, server } = await openSource(shared);
  const { model } = shared;
  const release = model.pause({ text: "The model is still working." });
  try {
    await submit(page, "Continue the example.");
    await expect(replies(page).last()).toContainText("The model is still working.");
    const draft = "Keep terminal text here";
    server.terminal.send({ input: { type: "paste", text: draft } });
    await expect.poll(server.terminal.screen).toContain(draft);
    await submit(page, "/help ");
    const help = dialog(page, "/help");
    const registry = await help.locator("pre").innerText({ timeout: 5000 });
    checkHelp(registry);
    await capture(page, "help");
    await close(help);
    const result = page
      .getByRole("log", { name: "Thread", exact: true })
      .locator("details")
      .filter({ hasText: "Only in this tab" });
    await result.locator("summary").click();
    await expect.poll(() => result.locator("pre").innerText()).toBe(registry);
    await submit(page, "/hotkeys ");
    const keys = dialog(page, "/hotkeys");
    const text = await keys.locator("pre").innerText({ timeout: 5000 });
    expect(text.split("\n")[0]).toBe("ℹ hotkeys");
    expect(
      text
        .split("\n")
        .filter((line) => /^  \S/.test(line))
        .map((line) => line.trim()),
    ).toEqual(["Send & Prompts", "Edit & Clipboard", "View & Modes", "Panels", "Stop"]);
    const mac = process.platform === "darwin";
    expect(text).toContain(mac ? "Cmd+C" : "Ctrl+C");
    expect(text).toContain(mac ? "Option+Enter" : "Alt+Enter");
    expect(text).toContain(mac ? "Cmd+Shift+B" : "Super+Shift+B");
    expect(text).toContain("quit on an empty editor");
    await capture(page, "hotkeys");
    await close(keys);
    await expect(result.locator("summary")).toContainText("/hotkeys");
    await result.locator("summary").click();
    await expect.poll(() => result.locator("pre").innerText()).toBe(text);
    expect(server.observer.lines.filter((row) => row.turn === "end")).toHaveLength(1);
    await expect(input(page)).toHaveValue("");
    expect(server.terminal.screen()).toContain(draft);
  } finally {
    release();
  }
  await expect.poll(() => server.observer.lines.filter((row) => row.turn === "end")).toHaveLength(2);
  expect(model.requests).toHaveLength(2);
  for (const marker of ["64 commands", "Send & Prompts", "Keep terminal text here"]) {
    expect(model.received(marker)).toBe(false);
    expect(JSON.stringify(server.history())).not.toContain(marker);
    expect(JSON.stringify(server.observer.lines)).not.toContain(marker);
  }
});

test("DOC-03: after copying .agents, /help counts private plugins, saved workflows, skills, prompts and profiles exactly once", async ({
  shared,
}) => {
  const { home, model } = shared;
  const root = join(home, ".agents");
  plugin(home);
  for (const path of ["workflows", "skills/example", "prompts"]) mkdirSync(join(root, path), { recursive: true });
  writeFileSync(
    join(root, "workflows", "review-records.js"),
    'export const meta = {name:"review-records",description:"Check the records"};\n',
  );
  writeFileSync(
    join(root, "skills", "example", "SKILL.md"),
    "---\nname: example\ndescription: Check one entry.\n---\nReview the entry.\n",
  );
  writeFileSync(join(root, "prompts", "entry.md"), "Review an entry.\n");
  const path = join(root, "settings.json");
  writeFileSync(
    path,
    JSON.stringify({
      ...JSON.parse(readFileSync(path, "utf8")),
      skill_profiles: { example: ["example"] },
      active_profiles: ["example"],
    }),
  );
  const source = join(home, "previous-home");
  mkdirSync(source);
  writeFileSync(
    join(root, "accounts.json"),
    JSON.stringify({ fixture: [{ name: "Portable fixture", type: "api_key", key: "test-only" }] }),
  );
  writeFileSync(
    join(root, "mcp.json"),
    JSON.stringify({ mcpServers: { portable: { command: "never-started", enabled: false } } }),
  );
  writeFileSync(join(root, "APPEND_SYSTEM.md"), "Use portable instructions.");
  renameSync(root, join(source, ".agents"));
  cpSync(join(source, ".agents"), root, { recursive: true });
  rmSync(source, { recursive: true });
  const { page, server } = await openSource(shared);
  expect(JSON.stringify(model.requests[0]!.system)).toContain("Use portable instructions.");
  expect(model.requests[0]!.model).toBe("first");
  await submit(page, "/mcp ");
  const servers = dialog(page, "/mcp");
  await expect(servers).toContainText("portable");
  await close(servers);
  await submit(page, "/account ");
  const accounts = dialog(page, "/account");
  await expect(accounts).toContainText("Portable fixture");
  await expect(accounts).not.toContainText("test-only");
  await page.keyboard.press("Escape");
  await expect(accounts).toHaveCount(0);
  const before = server.history();
  await submit(page, "/help ");
  const help = dialog(page, "/help");
  const text = await help.locator("pre").innerText({ timeout: 5000 });
  checkHelp(text, ["records", "review-records"]);
  expect(text).toMatch(/\/records\s+Inspect a record/);
  expect(text).toMatch(/\/review-records\s+Check the records/);
  await close(help);
  expect(server.history()).toEqual(before);
  expect(model.requests).toHaveLength(1);
});

// This page gets an in-memory clipboard. Never read or replace the desktop clipboard,
// even on failure. Install this before sending any command which can copy.
async function clipboard(page: Page) {
  const handle = await page.evaluateHandle(() => {
    const state = { writes: [] as string[], calls: 0, denied: false };
    const clipboard = {
      async writeText(value: string) {
        state.calls++;
        if (state.denied) throw new DOMException("Clipboard permission denied", "NotAllowedError");
        state.writes.push(value);
      },
    };
    Object.defineProperty(navigator, "clipboard", { value: clipboard, configurable: true });
    if (Object.getOwnPropertyDescriptor(navigator, "clipboard")?.value !== clipboard)
      throw new Error("Missing isolated test clipboard");
    return state;
  });
  return {
    writes: () => handle.evaluate((state) => state.writes),
    calls: () => handle.evaluate((state) => state.calls),
    deny: (value: boolean) =>
      handle.evaluate((state, block) => {
        state.denied = block;
      }, value),
  };
}

test("/copy writes only the latest answer and /copy-session-path shares only the local file name", async ({
  shared,
}) => {
  plugin(shared.home);
  const { page, server } = await openSource(shared);
  const { home, model } = shared;
  const local = await clipboard(page);
  const latest = "Last answer only.\nAnother line in Polish: żółć.";
  model.replies.push({ text: latest });
  await submit(page, "Send me the last answer.");
  await expect(replies(page).last()).toContainText("Last answer only.");
  await expect.poll(() => server.observer.lines.filter((row) => row.turn === "end")).toHaveLength(2);
  const before = server.history();
  const other = await server.managed();
  for (const [index, text] of ["/copy", "/copy-session-path"].entries()) {
    other.send({ control: { id: index + 1, method: "command", text } });
    await expect.poll(() => other.lines.find((row) => row.control?.id === index + 1)?.control?.result).toBeDefined();
  }
  await submit(page, "/records ");
  const privatePanel = dialog(page, "Private choices");
  await expect(privatePanel).toBeVisible();
  await close(privatePanel);
  expect(await local.calls()).toBe(0);
  await submit(page, "/copy ");
  const copy = dialog(page, "/copy");
  await expect(copy.getByRole("status")).toHaveText("Copied last agent message to clipboard.");
  expect(await local.writes()).toEqual([latest]);
  await close(copy);
  const file = join(home, ".agents", "sessions", server.session + ".jsonl");
  await submit(page, "/copy-session-path ");
  const path = dialog(page, "/copy-session-path");
  await expect(path.getByRole("status")).toHaveText("Copied " + file);
  await capture(page, "copied-path");
  await close(path);
  expect(await local.writes()).toEqual([latest, file]);
  expect(readFileSync(file, "utf8")).toContain("Last answer only.");
  // Exercise the terminal wire of the same running server. This isolated client,
  // like agent attach, acknowledges the local copy. It never uses the OS clipboard.
  const second = await shared.attach();
  const copies = (peer: typeof server.terminal) =>
    peer.lines.flatMap((line) => (line.copy === undefined ? [] : [line.copy]));
  second.terminal.prompt("/copy");
  await expect.poll(() => copies(second.terminal)).toEqual([latest]);
  expect(copies(server.terminal)).toEqual([]);
  expect(server.observer.lines.some((line) => line.copy !== undefined)).toBe(false);
  expect(await local.writes()).toEqual([latest, file]);
  second.terminal.send({ copied: true });
  await expect.poll(second.terminal.screen).toContain("Copied last agent message to clipboard");
  server.terminal.prompt("/copy-session-path");
  await expect.poll(() => copies(server.terminal)).toEqual([file]);
  expect(copies(second.terminal)).toEqual([latest]);
  server.terminal.send({ copied: true });
  expect(await local.writes()).toEqual([latest, file]);
  expect(server.history()).toEqual(before);
  expect(model.requests).toHaveLength(2);
});

test("/copy reports a denied clipboard and a manual retry clears the previous failure", async ({ shared }) => {
  const { page, server } = await openSource(shared);
  const local = await clipboard(page);
  const before = server.history();
  await local.deny(true);
  await submit(page, "/copy ");
  const panel = dialog(page, "/copy");
  await expect(panel.getByRole("alert")).toContainText("Could not write to the clipboard");
  await expect(panel.getByRole("status")).toHaveCount(0);
  expect(await local.calls()).toBe(1);
  expect(await local.writes()).toEqual([]);
  await capture(page, "copy-denied");
  await local.deny(false);
  await panel.getByRole("button", { name: "Retry copy" }).click();
  await expect(panel.getByRole("alert")).toHaveCount(0);
  await expect(panel.getByRole("status")).toHaveText("Copied last agent message to clipboard.");
  expect(await local.writes()).toEqual(["Original answer."]);
  expect(await local.calls()).toBe(2);
  await close(panel);
  expect(server.history()).toEqual(before);
  expect(shared.model.requests).toHaveLength(1);
});

test("/copy cannot copy from an empty session or share a file that was never saved", async ({ shared }) => {
  shared.startCLI({ noSession: true });
  const server = await shared.attach();
  const { page } = await shared.open();
  const local = await clipboard(page);
  await openExisting(page, server.session, "Running");
  await submit(page, "/copy ");
  await expect(chat(page).getByRole("alert")).toHaveText("No agent message to copy yet.");
  await submit(page, "/copy-session-path ");
  await expect(chat(page).getByRole("alert")).toHaveText("This session is not saved, so there is no file to share.");
  expect(await local.calls()).toBe(0);
  expect(shared.model.requests).toHaveLength(0);
});

for (const dismiss of ["Done", "Escape", "Close dialog"] as const) {
  test("a late panel reply or error stays dismissed after " + dismiss, async ({ shared }) => {
    const { page, server, relay, id } = await openSource(shared, { relayWindow: true });
    const peer = await server.managed();
    const folder = join(shared.home, "shared folder");
    mkdirSync(folder);
    const previous = dialog(page, "/workspace");
    const newer = dialog(page, "/session");
    const before = server.history();
    for (const fail of [false, true]) {
      await submit(page, "/workspace add ../shared folder");
      const remove = previous.getByRole("button", { name: "Remove " + folder, exact: true });
      await expect(remove).toBeVisible();
      if (fail) {
        // The second client makes this choice stale. The original command now fails in the CLI.
        peer.send({ control: { id: 42, method: "command", text: "/workspace remove " + folder } });
        await expect
          .poll(() => peer.lines.find((line) => line.control?.id === 42)?.control?.result?.text)
          .toContain("Removed " + folder);
      }
      await relay!.hold();
      await remove.click();
      await relay!.held();
      await expect(previous.getByRole("status")).toHaveText("Waiting for Agent…");
      if (dismiss === "Escape") await page.keyboard.press("Escape");
      else await previous.getByRole("button", { name: dismiss, exact: true }).click();
      await expect(previous).toHaveCount(0);
      await input(page).fill("Leave this draft alone.");
      const openAnother = dismiss !== "Done";
      if (openAnother) {
        await submit(page, "/session ");
        await expect(newer.locator("pre")).toContainText(server.session);
      }
      await relay!.release();
      // Round trip on the same connection after the held response, then let React commit the update.
      await invoke(page, "session_action", { id, action: "command", text: "/session" });
      await page.evaluate(
        () => new Promise<void>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))),
      );
      await expect(previous).toHaveCount(0);
      await expect(page.getByRole("alert")).toHaveCount(0);
      if (openAnother) {
        await expect(newer.locator("pre")).toContainText(server.session);
        await close(newer);
      } else await expect(input(page)).toHaveValue("Leave this draft alone.");
    }
    expect(server.history()).toEqual(before);
    expect(shared.model.requests).toHaveLength(1);
  });
}

test("CFG-21 Broadcast mode masks the transcript but sends and copies exactly what was typed", async ({ shared }) => {
  const { page, server } = await openSource(shared);
  const example = "ada@example.com 203.0.113.7 sk-ant-api03-fakeSecret";
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings", exact: true });
  await settings.locator('[data-settings-section="/settings/labs"]').click();
  await settings.getByRole("button", { name: "I understand" }).click();
  await settings.getByRole("switch", { name: "Broadcast mode" }).click();
  await page.keyboard.press("Escape");
  await expect(settings).toHaveCount(0);
  const local = await clipboard(page);
  shared.model.replies.push({ text: example });
  await submit(page, example);
  await expect(replies(page).last()).toContainText(example);
  await expect.poll(() => server.observer.lines.filter((row) => row.turn === "end")).toHaveLength(2);
  expect(shared.model.received(example)).toBe(true);
  const masked = () =>
    page.evaluate(() => {
      const ranges = (CSS as unknown as { highlights: Map<string, Iterable<AbstractRange>> }).highlights.get(
        "broadcast",
      );
      return [...(ranges ?? [])].map((range) =>
        (range.startContainer.nodeValue ?? "").slice(range.startOffset, range.endOffset),
      );
    });
  await expect.poll(masked).toEqual(expect.arrayContaining(example.split(" ")));
  await submit(page, "/copy ");
  await expect.poll(local.writes).toEqual([example]);
  await close(dialog(page, "/copy"));
  await page.reload();
  await expect(replies(page).last()).toContainText(example);
  await expect.poll(masked).toEqual(expect.arrayContaining(example.split(" ")));
});
