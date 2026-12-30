import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, seedDocked as seedIndex, seedSession, test } from "./app";

const session = (id: string) => ({ id, title: id.toUpperCase(), cwd: process.cwd(), updated: 1, command: [] });

test("a command rebound in keybindings.json runs on the new key and not the old", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("a")]);
  mkdirSync(join(home, ".agents", "app"), { recursive: true });
  writeFileSync(join(home, ".agents", "app", "keybindings.json"), '{"ade::ToggleSidebar": "secondary-shift-u"}');
  const app = await launch(home);
  const sidebar = app.page.getByRole("complementary", { name: "Sessions" });
  await expect(sidebar).toBeVisible();
  await app.page.keyboard.press("ControlOrMeta+b");
  await expect(sidebar, "the old key still toggles the sidebar").toBeVisible();
  await app.page.keyboard.press("ControlOrMeta+Shift+u");
  await expect(sidebar, "the new key does not toggle the sidebar").toBeHidden();
  await app.quit();
});

test("the shortcut sheet records a new key into keybindings.json, and Reset goes back to the default", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session("a")]);
  const app = await launch(home);
  const file = join(home, ".agents", "app", "keybindings.json");
  const sidebar = app.page.getByRole("complementary", { name: "Sessions" });
  await app.page.keyboard.press("ControlOrMeta+Slash");
  const row = app.page.getByRole("listitem", { name: "Toggle sidebar" });
  await row.getByTitle("Change").click();
  await app.page.keyboard.press("ControlOrMeta+KeyK");
  await expect(app.page.getByRole("dialog").getByRole("alert")).toContainText("already assigned to Command palette");
  await app.page.keyboard.press("ControlOrMeta+Shift+KeyU");
  await expect
    .poll(() => (existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : {}))
    .toEqual({
      "ade::ToggleSidebar": process.platform === "darwin" ? "cmd-shift-u" : "ctrl-shift-u",
    });
  await app.page.keyboard.press("Escape");
  await expect(app.page.getByRole("dialog")).toHaveCount(0);
  await expect(sidebar).toBeVisible();
  await app.page.keyboard.press("ControlOrMeta+b");
  await expect(sidebar, "the old key still toggles the sidebar").toBeVisible();
  await app.page.keyboard.press("ControlOrMeta+Shift+KeyU");
  await expect(sidebar).toBeHidden();
  await app.page.keyboard.press("ControlOrMeta+Slash");
  const palette = app.page.getByRole("listitem", { name: "Command palette" });
  await palette.getByTitle("Change").click();
  await app.page.keyboard.press("ControlOrMeta+KeyB");
  await expect(palette.getByTitle("Change")).not.toHaveAttribute("data-recording", "true");
  await row.getByRole("button", { name: "Reset" }).click();
  await expect(app.page.getByRole("dialog").getByRole("alert")).toContainText("already assigned to Command palette");
  await palette.getByRole("button", { name: "Reset" }).click();
  await row.getByRole("button", { name: "Remove" }).click();
  await expect(row.getByTitle("Change")).toHaveText("None");
  await expect.poll(() => JSON.parse(readFileSync(file, "utf8"))).toEqual({ "ade::ToggleSidebar": null });
  await app.page.keyboard.press("Escape");
  await app.page.keyboard.press("ControlOrMeta+Shift+KeyU");
  await expect(sidebar).toBeHidden();
  await app.page.keyboard.press("ControlOrMeta+Slash");
  await row.getByRole("button", { name: "Reset" }).click();
  await expect(row.getByRole("button", { name: "Reset" })).toBeDisabled();
  await expect.poll(() => JSON.parse(readFileSync(file, "utf8"))).toEqual({});
  await app.page.keyboard.press("Escape");
  await app.page.keyboard.press("ControlOrMeta+b");
  await expect(sidebar).toBeVisible();
  await app.quit();
});

test("NAV-01 NAV-02: focus cycles through visible areas and restores the last control", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ ...session("a"), command: [process.env.ADE_APP!, "--fake-agent"] }]);
  seedSession(home, "a", [{ seq: 0, at: 1, event: { type: "user", text: "A conversation", attachments: [] } }]);
  const app = await launch(home);
  const { page } = app;
  const row = page.locator('.session-list [data-session="a"]').first();
  const thread = page.locator('[data-tab-content="chat"] [data-thread-scroll]');
  const field = page.getByTestId("chat").locator("textarea");
  await expect(field).toBeEnabled();
  await row.focus();
  await page.keyboard.press("F6");
  await expect(thread).toBeFocused();
  await page.keyboard.press("Shift+F6");
  await expect(row).toBeFocused();
  await page.keyboard.press("ControlOrMeta+F6");
  await expect(thread).toBeFocused();
  await page.keyboard.press("F6");
  await expect(field).toBeFocused();
  await page.keyboard.press("ControlOrMeta+Shift+F6");
  await expect(thread).toBeFocused();
  await page.keyboard.press("ControlOrMeta+k");
  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  await page.keyboard.press("F6");
  await expect(dialog.locator(":focus")).toHaveCount(1);
  await page.keyboard.press("Escape");
  await expect(field).toBeFocused();
  await page.keyboard.press("ControlOrMeta+Comma");
  const search = page.locator(".settings-nav input");
  await search.focus();
  await page.keyboard.press("F6");
  await expect(page.locator(".settings-main :focus")).toHaveCount(1);
  await page.keyboard.press("ControlOrMeta+Shift+F6");
  await expect(search).toBeFocused();
  // Settings lie over the window, so its other areas are no stops.
  await page.keyboard.press("Shift+F6");
  await expect(page.locator(".settings-main :focus")).toHaveCount(1);
  await page.keyboard.press("F6");
  await expect(search).toBeFocused();
  await page.keyboard.press("ControlOrMeta+k");
  await expect(page.getByRole("dialog")).toHaveCount(2);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(1);
  await expect(search).toBeFocused();
  await app.quit();
});

test("the tab keys step and close the focused group's tabs, and F6 moves between panes", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("a")]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  const tab = (key: string) => app.page.locator(`[data-tab="${key}"]`);
  await tab("files").click();
  await expect(tab("files")).toHaveAttribute("aria-selected", "true");
  await app.page.keyboard.press("ControlOrMeta+Shift+BracketRight");
  await expect(tab("overview")).toHaveAttribute("aria-selected", "true");
  await app.page.keyboard.press("ControlOrMeta+b");
  await expect(app.page.getByRole("complementary", { name: "Sessions" })).toBeHidden();
  await tab("overview").focus();
  await expect(app.page.getByTestId("chat").locator("textarea")).toBeEnabled();
  await app.page.keyboard.press("F6");
  // The focused element's tab, else the element itself, so a miss says where the keys went.
  const focused = () =>
    app.page.evaluate(() => {
      const at = document.activeElement;
      return at?.closest("[data-tab-content]")?.getAttribute("data-tab-content") ?? at?.outerHTML.slice(0, 120);
    });
  await expect.poll(focused).toBe("chat");

  await app.page.getByRole("button", { name: "New terminal" }).click();
  await expect(app.page.locator("[data-terminal] .xterm")).toBeVisible();
  // On its tab, not in the shell: off macOS ctrl-w in the shell deletes a word.
  await app.page.locator('[data-tab^="terminal:"]').click();
  await app.page.keyboard.press("ControlOrMeta+w");
  const dialog = app.page.getByRole("dialog", { name: "Close this terminal?" });
  await expect(dialog.getByRole("button", { name: "Keep open" })).toBeFocused();
  await app.page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(app.page.locator('[data-tab^="terminal:"]')).toBeFocused();
  await app.page.keyboard.press("ControlOrMeta+w");
  await dialog.getByRole("button", { name: "Close terminal" }).press("Enter");
  await expect(app.page.locator('[data-tab^="terminal:"]')).toHaveCount(0);
  await app.quit();
});

test("ctrl-tab goes back to the tab shown before and, pressed again, returns", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("a")]);
  const app = await launch(home);
  const where = () =>
    app.page.evaluate(() => {
      const at = document.activeElement;
      return at?.closest("[data-tab-content]")?.getAttribute("data-tab-content") ?? at?.getAttribute("data-tab");
    });
  await app.page.locator('[data-tab="files"]').click();
  await expect.poll(where).toBe("files");
  await app.page.keyboard.press("Control+Tab");
  await expect.poll(where).toBe("chat");
  await app.page.keyboard.press("Control+Tab");
  await expect.poll(where).toBe("files");
  await app.quit();
});

test("quick open finds a file of the chat's folder and opens it in the files tab's editor", async ({ launch }) => {
  const home = newHome();
  const folder = join(home, "work");
  mkdirSync(join(folder, "src"), { recursive: true });
  writeFileSync(join(folder, "src", "deep.txt"), "found\n");
  seedIndex(home, [{ ...session("a"), cwd: folder }]);
  const app = await launch(home);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  const row = app.page.locator('.session-list [data-session="a"]').first();
  await row.focus();
  await app.page.keyboard.press("ControlOrMeta+p");
  await expect(app.page.getByPlaceholder("Open a file...")).toBeFocused();
  await app.page.keyboard.press("Escape");
  await expect(row).toBeFocused();
  await app.page.keyboard.press("ControlOrMeta+p");
  await app.page.keyboard.type("sr/dpt");
  await expect(app.page.getByRole("option", { name: /deep\.txt/ })).toBeVisible();
  await app.page.keyboard.press("Enter");
  await expect(app.page.getByTestId("files").locator(".cm-content")).toHaveText("found");
  await app.quit();
});

test("the file search opens the file holding the words, and the session search the session that said them", async ({
  launch,
}) => {
  const home = newHome();
  const folder = join(home, "repo");
  mkdirSync(folder);
  execFileSync("git", ["init", "-q"], { cwd: folder });
  writeFileSync(join(folder, "notes.txt"), "alpha\nthe Needle here\n");
  const nested = join(folder, "library");
  mkdirSync(nested);
  const git = (cwd: string, ...args: string[]) =>
    execFileSync(
      "git",
      ["-c", "user.name=Search test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false", ...args],
      { cwd },
    );
  git(nested, "init", "-q");
  writeFileSync(join(nested, ".gitignore"), "ignored.txt\n");
  writeFileSync(join(nested, "ignored.txt"), "Needle hidden");
  writeFileSync(join(nested, "library.txt"), "intro\nsecond\nLibrary Needle here\n");
  git(nested, "add", ".gitignore", "library.txt");
  git(nested, "commit", "-qm", "fixture");
  git(folder, "add", "library");
  seedIndex(home, [
    { ...session("a"), title: "Alpha", cwd: folder },
    { ...session("b"), title: "Beta", cwd: folder, updated: 2 },
  ]);
  seedSession(home, "a", [{ seq: 0, at: 0, event: { type: "user", text: "where is the haystack", attachments: [] } }]);
  const app = await launch(home);
  const chat = app.page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "b");
  await app.page.keyboard.press("ControlOrMeta+Shift+KeyF");
  await app.page.keyboard.type("needle");
  await expect(app.page.getByRole("option", { name: /notes\.txt:2/ }).locator("mark")).toHaveText("Needle");
  await expect(app.page.getByRole("option", { name: /ignored\.txt/ })).toHaveCount(0);
  await app.page.getByRole("option", { name: /library\/library\.txt:3/ }).click();
  await expect(app.page.getByTestId("files").locator(".cm-content")).toContainText("Library Needle here");
  await expect(app.page.getByTestId("files").locator(".cm-activeLine")).toHaveText("Library Needle here");

  // T3 binds mod-shift-j to preview.toggle. The session search keeps its own key, even inside the file editor.
  await app.page.keyboard.press("ControlOrMeta+Alt+KeyF");
  await app.page.keyboard.type("haystack");
  await app.page.getByRole("option", { name: /Alpha/ }).click();
  await expect(chat).toHaveAttribute("data-thread", "a");
  await app.quit();
});

test("preview.toggle, panel maximization and thread toggling preserve a draft and the dock width", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session("panel")]);
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  const editor = chat.getByRole("textbox", { name: "Message", exact: true });
  await editor.fill("keep this unsent idea");
  await page.keyboard.press("ControlOrMeta+Shift+KeyJ");
  await expect(page.getByTestId("browser")).toBeVisible();
  const panel = page.locator('[data-dock="right"]');
  const width = await panel.evaluate((e) => e.getBoundingClientRect().width);
  await page.keyboard.press("ControlOrMeta+Alt+KeyE");
  await expect(chat).toBeHidden();
  await expect.poll(() => panel.evaluate((e) => e.getBoundingClientRect().width)).toBeGreaterThan(width + 10);
  await page.getByRole("button", { name: "Restore panel size" }).click();
  await expect.poll(() => panel.evaluate((e) => e.getBoundingClientRect().width)).toBe(width);
  await expect(editor).toHaveValue("keep this unsent idea");
  await page.keyboard.press("ControlOrMeta+Shift+KeyJ");
  await expect(panel).toBeHidden();
  await page.keyboard.press("ControlOrMeta+Alt+KeyE");
  await expect(chat).toBeHidden();
  await page.keyboard.press("ControlOrMeta+Alt+KeyE");
  await expect(editor).toBeVisible();
  // The actual Nightly opens the thread's details, keeping its conversation and scroll position intact.
  await page.keyboard.press("ControlOrMeta+Shift+KeyB");
  const details = page.getByRole("region", { name: "Thread details", exact: true });
  await expect(details).toBeVisible();
  await expect(editor).toBeVisible();
  await page.keyboard.press("ControlOrMeta+Shift+KeyB");
  await expect(details).toBeHidden();
  await expect(editor).toHaveValue("keep this unsent idea");
  await app.quit();
});

test("the command palette runs a command, and the jump palette opens a session", async ({ launch }) => {
  const home = newHome();
  const alpha = join(home, "alpha-project");
  const beta = join(home, "beta-project");
  mkdirSync(alpha);
  mkdirSync(beta);
  seedIndex(home, [
    { ...session("a"), title: "Alpha", cwd: alpha, failed: true, command: ["ade-test-agent"] },
    { ...session("b"), title: "Beta", updated: 2, cwd: beta, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const app = await launch(home);
  const chat = app.page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "b");
  const bottom = app.page.getByRole("button", { name: "Bottom panel" });
  const was = await bottom.getAttribute("aria-pressed");
  await app.page.keyboard.press("ControlOrMeta+k");
  await app.page.keyboard.type("Toggle terminal");
  await app.page.keyboard.press("Enter");
  await expect(bottom).toHaveAttribute("aria-pressed", was === "true" ? "false" : "true");
  // The opened shell takes the focus, and off macOS Ctrl+K belongs to a focused shell, so go back to the conversation.
  await expect(app.page.locator("[data-terminal] .xterm-helper-textarea")).toBeFocused();
  await chat.getByRole("textbox", { name: "Message" }).focus();
  // T3 Code gives mod-j to the terminal, so the jumper has no key of its own; the command palette opens it.
  const jump = async () => {
    await app.page.keyboard.press("ControlOrMeta+k");
    await app.page.keyboard.type("Jump to session");
    await app.page.keyboard.press("Enter");
    await expect(app.page.getByPlaceholder("Jump to a session...")).toBeFocused();
  };
  await jump();
  const failed = app.page.getByRole("group", { name: "Filter by status" }).getByRole("button", { name: "Failed" });
  await failed.click();
  await expect(app.page.getByRole("option", { name: /Alpha/ })).toBeVisible();
  await expect(app.page.getByRole("option", { name: /Beta/ })).toHaveCount(0);
  await app.page.keyboard.press("Enter");
  await expect(chat).toHaveAttribute("data-thread", "a");
  await jump();
  const project = app.page.getByRole("group", { name: "Filter by project" });
  await project.getByRole("button", { name: "beta-project" }).click();
  await expect(app.page.getByRole("option", { name: /Alpha/ })).toHaveCount(0);
  await expect(app.page.getByRole("option", { name: /Beta/ })).toBeVisible();
  const agent = app.page.getByRole("group", { name: "Filter by agent" });
  await agent.getByRole("button", { name: "ade-test-agent" }).click();
  await expect(app.page.getByRole("option")).toHaveCount(0);
  await project.getByRole("button", { name: "beta-project" }).click();
  await expect(app.page.getByPlaceholder("Jump to a session...")).toBeFocused();
  await app.page.keyboard.type("Alpha");
  // Each session with its status, as the sidebar shows it.
  await expect(app.page.getByRole("option", { name: /Alpha/ })).toContainText(
    /(Needs you|Failed|Done|Working|Waiting|Starting|Idle|Asleep) · /,
  );
  await app.page.keyboard.press("Enter");
  await expect(chat).toHaveAttribute("data-thread", "a");
  await expect(app.page).toHaveTitle(/^Alpha.* - Agent$/);
  await app.quit();
});

test("T3 Code's keys run the same actions: mod-j and ctrl-` the terminal, mod-d the changes", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("a")]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  const bottom = app.page.getByRole("button", { name: "Bottom panel" });
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  const was = await bottom.getAttribute("aria-pressed");
  const flipped = was === "true" ? "false" : "true";
  await app.page.keyboard.press("ControlOrMeta+j");
  await expect(bottom).toHaveAttribute("aria-pressed", flipped);
  await app.page.keyboard.press("Control+Backquote");
  await expect(bottom).toHaveAttribute("aria-pressed", was ?? "false");
  // A held key toggles once, not on every repeat.
  await app.page.keyboard.down("ControlOrMeta");
  await app.page.keyboard.down("j");
  await app.page.keyboard.down("j");
  await app.page.keyboard.down("j");
  await app.page.keyboard.up("j");
  await app.page.keyboard.up("ControlOrMeta");
  await expect(bottom).toHaveAttribute("aria-pressed", flipped);
  // Inside the terminal, which takes the focus once its shell runs, the same key splits it.
  await expect(app.page.locator("[data-terminal] .xterm-helper-textarea")).toBeFocused();
  await app.page.getByTestId("chat").getByRole("textbox", { name: "Message" }).focus();
  // A session opens with its changes beside it, so the key first puts them away.
  const diff = app.page.locator('[data-tab="diff"]');
  await expect(diff).toHaveAttribute("aria-selected", "true");
  await app.page.keyboard.press("ControlOrMeta+d");
  await expect(diff).toHaveCount(0);
  await app.page.keyboard.press("ControlOrMeta+d");
  await expect(diff).toHaveAttribute("aria-selected", "true");
  await app.quit();
});

test("in a terminal mod-n opens another terminal and leaves the sessions alone", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("a")]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await app.page.getByRole("button", { name: "New terminal" }).click();
  const terminals = app.page.locator('[data-tab^="terminal:"]');
  await expect(terminals).toHaveCount(1);
  await app.page.locator("[data-terminal] .xterm").first().click();
  await expect.poll(() => app.page.evaluate(() => !!document.activeElement?.closest(".xterm"))).toBe(true);
  await app.page.keyboard.press("ControlOrMeta+n");
  await expect(terminals).toHaveCount(2);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await app.quit();
});

test("a key an input method composes runs no command, and the same key after it does", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("a")]);
  const app = await launch(home);
  const composer = app.page.getByTestId("chat").locator("textarea");
  await expect(composer).toBeEnabled();
  await composer.focus();
  // CDP cannot press a key mid-composition, so the page gets the keydown a Japanese or Chinese IME sends.
  const mac = process.platform === "darwin";
  const send = (composing: boolean) =>
    composer.dispatchEvent("keydown", {
      key: "k",
      code: "KeyK",
      metaKey: mac,
      ctrlKey: !mac,
      isComposing: composing,
      keyCode: composing ? 229 : 75,
    });
  await send(true);
  await expect(app.page.getByPlaceholder("Search commands, projects, and threads...")).toHaveCount(0);
  await send(false);
  await expect(app.page.getByPlaceholder("Search commands, projects, and threads...")).toBeVisible();
  await app.quit();
});

test("the file editor keeps mod-/ and mod-d, which the window gives other commands elsewhere", async ({ launch }) => {
  const home = newHome();
  const folder = join(home, "work");
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, "main.ts"), "const a = 1;\nconst a2 = a;\n");
  seedIndex(home, [{ ...session("a"), cwd: folder }]);
  const app = await launch(home);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await app.page.keyboard.press("ControlOrMeta+p");
  await app.page.keyboard.type("main.ts");
  await expect(app.page.getByRole("option", { name: /main\.ts/ })).toBeVisible();
  await app.page.keyboard.press("Enter");
  const editor = app.page.getByTestId("files").locator(".cm-content");
  await expect(editor).toContainText("const a = 1;");
  await expect(app.page.locator('[data-tab="diff"][aria-selected="true"]')).toHaveCount(0);
  await editor.click();
  await app.page.keyboard.press("ControlOrMeta+Home");
  await app.page.keyboard.press("ControlOrMeta+Slash");
  await expect(app.page.getByRole("dialog")).toHaveCount(0);
  await expect(editor.locator(".cm-line").first()).toHaveText("// const a = 1;");
  // CodeMirror adds the next `const` to the selection; Review the changes stays shut.
  await editor.locator(".cm-line").nth(1).getByText("const").dblclick();
  await app.page.keyboard.press("ControlOrMeta+d");
  // The layout may hold a changes tab already; it stays in the background.
  await expect(app.page.locator('[data-tab="diff"][aria-selected="true"]')).toHaveCount(0);
  await expect(app.page.getByTestId("files").locator(".cm-selectionBackground")).toHaveCount(2);
  await app.quit();
});

test("the shortcut sheet stops recording on Escape and stays open, and Backspace records nothing", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session("a")]);
  const app = await launch(home);
  const file = join(home, ".agents", "app", "keybindings.json");
  await app.page.keyboard.press("ControlOrMeta+Slash");
  const row = app.page.getByRole("listitem", { name: "Toggle sidebar" });
  const change = row.getByTitle("Change");
  await change.click();
  await expect(change).toHaveAttribute("data-recording", "true");
  // A lone modifier waits for its key.
  await app.page.keyboard.press("Shift");
  await expect(change).toHaveText("Press a key...");
  await app.page.keyboard.press("Escape");
  await expect(change).not.toHaveAttribute("data-recording", "true");
  await expect(app.page.getByRole("dialog")).toBeVisible();
  await change.click();
  await app.page.keyboard.press("Backspace");
  await expect(change).not.toHaveAttribute("data-recording", "true");
  await expect(change).toHaveText(process.platform === "darwin" ? "⌘B" : "Ctrl+B");
  expect(existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : {}).toEqual({});
  // The new command, unbound by default, takes a key.
  const cli = app.page.getByRole("listitem", { name: "Open Agent CLI session" });
  await expect(cli.getByTitle("Change")).toHaveText("None");
  await app.quit();
});

test("NAV-09 NAV-11: adjacent keys, digits and palette choices follow visible order", async ({ launch }) => {
  const home = newHome();
  seedIndex(
    home,
    Array.from({ length: 9 }, (_, i) => ({
      ...session("slot" + i),
      section: "pinned",
      order: i + 1,
      updated: 100 - i,
      command: [process.env.ADE_APP!, "--fake-agent"],
    })),
  );
  const app = await launch(home);
  const { page } = app;
  const rows = page.locator(".session-list [data-session]");
  await expect(rows).toHaveCount(9);
  const chat = page.getByTestId("chat");
  const check = async (key: string, index: number) => {
    const id = await rows.nth(index).getAttribute("data-session");
    await page.keyboard.press(key);
    await expect(chat).toHaveAttribute("data-thread", id!);
  };
  await check("ControlOrMeta+1", 0);
  // Activating a session may move it to the top of the activity sort.
  const adjacent = async (key: string, by: number) => {
    const at = await rows.evaluateAll((nodes) =>
      nodes.findIndex((node) => node.getAttribute("aria-current") === "true"),
    );
    expect(at).toBeGreaterThanOrEqual(0);
    await check(key, (at + by + 9) % 9);
  };
  await adjacent("ControlOrMeta+Shift+BracketRight", 1);
  await adjacent("ControlOrMeta+Shift+BracketLeft", -1);
  await adjacent("Control+Shift+Tab", -1);
  await adjacent("Control+Tab", 1);
  for (let i = 8; i >= 0; i--) await check("ControlOrMeta+" + (i + 1), i);
  await page.keyboard.press("ControlOrMeta+k");
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("combobox").fill("Toggle sidebar");
  await expect(dialog.getByRole("option").first()).toContainText("Toggle sidebar");
  await page.keyboard.press("ControlOrMeta+1");
  await expect(dialog).toBeHidden();
  await expect(rows.first()).toBeHidden();
  await app.quit();
});

test("NAV-10: recent session bindings wait for Ctrl release and Escape cancels", async ({ launch }) => {
  const home = newHome();
  seedIndex(
    home,
    ["a", "b", "c"].map((id, i) => ({
      ...session(id),
      updated: 100 - i,
      command: [process.env.ADE_APP!, "--fake-agent"],
    })),
  );
  const dir = join(home, ".agents", "app");
  mkdirSync(dir, { recursive: true });
  writeFileSync(
    join(dir, "keybindings.json"),
    JSON.stringify([
      { key: "ctrl+tab", command: "thread.recent.next" },
      { key: "ctrl+shift+tab", command: "thread.recent.previous" },
    ]),
  );
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  for (const id of ["a", "c", "b"]) {
    await page.locator(`.session-list [data-session="${id}"]`).click();
    await expect(chat).toHaveAttribute("data-thread", id);
    // Its agent starts and brings its row to the top, so the others move.
    await expect(page.locator(".session-list [data-session]").first()).toHaveAttribute("data-session", id);
  }
  const recent = page.getByRole("listbox", { name: "Recent sessions" });
  await page.keyboard.down("Control");
  await page.keyboard.press("Tab");
  await expect(recent.getByRole("option", { selected: true })).toHaveText("C");
  await expect(chat).toHaveAttribute("data-thread", "b");
  await page.keyboard.press("Escape");
  await page.keyboard.up("Control");
  await expect(recent).toBeHidden();
  await expect(chat).toHaveAttribute("data-thread", "b");
  await page.keyboard.press("Control+Tab");
  await expect(chat).toHaveAttribute("data-thread", "c");
  await page.keyboard.press("Control+Shift+Tab");
  await expect(chat).toHaveAttribute("data-thread", "a");
  const removed = page.locator('.session-list [data-session="b"]');
  await removed.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Archive", exact: true }).click();
  await expect(page.getByRole("status", { name: "Archived 1 thread." })).toBeVisible();
  await expect(removed).toHaveCount(0);
  await page.keyboard.down("Control");
  await page.keyboard.press("Tab");
  await expect(recent.getByRole("option")).toHaveCount(2);
  await expect(recent.getByRole("option", { name: "B", exact: true })).toHaveCount(0);
  await page.keyboard.up("Control");
  await expect(chat).toHaveAttribute("data-thread", "c");
  await app.quit();
});

test("NAV-15: rebound Jump palette omits single-value filter categories", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ ...session("a"), command: [process.env.ADE_APP!, "--fake-agent"] }]);
  const dir = join(home, ".agents", "app");
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "keybindings.json"), JSON.stringify({ "ade::JumpPalette": "secondary-shift-u" }));
  const app = await launch(home);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await app.page.keyboard.press("ControlOrMeta+Shift+u");
  await expect(app.page.getByPlaceholder("Jump to a session...")).toBeFocused();
  await expect(app.page.getByRole("dialog").getByRole("option", { name: /A/ }).first()).toBeVisible();
  await expect(app.page.getByRole("group", { name: /Filter by/ })).toHaveCount(0);
  await app.page.keyboard.press("Escape");
  await app.quit();
});

test("NAV-18: session search ignores retired and corrupt entries and opens history without spawning the agent", async ({
  launch,
}) => {
  const home = newHome();
  const marker = join(home, "spawned");
  const command = [process.execPath, "-e", "require('node:fs').writeFileSync(process.argv[1],'started')", marker];
  seedIndex(home, [
    { ...session("closed"), command },
    { ...session("broken"), command },
    { ...session("active"), updated: 10, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const user = (seq: number, text: string) => ({ seq, at: 1, event: { type: "user", text, attachments: [] } });
  seedSession(home, "closed", [
    user(0, "keep violet"),
    user(1, "remove violet"),
    { seq: 2, at: 1, event: { type: "rewind", from: 1 } },
    user(3, "visible violet"),
  ]);
  writeFileSync(join(home, ".agents", "app", "sessions", "broken.log"), "broken frame: violet");
  writeFileSync(
    join(home, ".agents", "app", "keybindings.json"),
    JSON.stringify({ "ade::SearchSessions": "secondary-shift-j", "ade::OpenBrowser": "secondary-alt-j" }),
  );
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "active");
  await page.keyboard.press("ControlOrMeta+Shift+j");
  const field = page.getByPlaceholder("Search the sessions...");
  // The window behind the palette can have options of its own.
  const options = page.getByRole("dialog", { name: "Search the sessions", exact: true });
  await field.fill("violet");
  await expect(options.getByRole("option")).toHaveCount(1);
  await expect(options.getByRole("option")).toContainText("keep violet");
  await field.fill("remove violet");
  await expect(options.getByRole("option")).toHaveCount(0);
  await field.fill("visible violet");
  await options.getByRole("option", { name: /CLOSED/ }).click();
  await expect(chat).toHaveAttribute("data-thread", "closed");
  await expect(chat).toContainText("visible violet");
  await expect(chat).not.toContainText("remove violet");
  await app.quit();
  expect(existsSync(marker)).toBe(false);
});
