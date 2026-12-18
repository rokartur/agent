import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, seedIndex, seedSession, test } from "./app";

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

test("the tab keys step and close the focused group's tabs, and F6 moves between panes", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session("a")]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  const tab = (key: string) => app.page.locator(`[data-tab="${key}"]`);
  await tab("files").click();
  await expect(tab("files")).toHaveAttribute("aria-selected", "true");
  await app.page.keyboard.press("ControlOrMeta+Shift+BracketRight");
  await expect(tab("overview")).toHaveAttribute("aria-selected", "true");
  // Until its agent is up the composer takes no focus, and F6 lands on the chat's tab instead.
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
  app.page.once("dialog", (dialog) => void dialog.accept());
  await app.page.keyboard.press("ControlOrMeta+w");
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
  await app.page.keyboard.press("ControlOrMeta+p");
  await app.page.keyboard.type("deep");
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
  await app.page.getByRole("option", { name: /notes\.txt:2/ }).click();
  await expect(app.page.getByTestId("files").locator(".cm-content")).toContainText("the Needle here");

  await app.page.keyboard.press("ControlOrMeta+Shift+KeyJ");
  await app.page.keyboard.type("haystack");
  await app.page.getByRole("option", { name: /Alpha/ }).click();
  await expect(chat).toHaveAttribute("data-thread", "a");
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
  await app.page.keyboard.press("ControlOrMeta+j");
  const failed = app.page.getByRole("group", { name: "Filter by status" }).getByRole("button", { name: "Failed" });
  await failed.click();
  await expect(app.page.getByRole("option", { name: /Alpha/ })).toBeVisible();
  await expect(app.page.getByRole("option", { name: /Beta/ })).toHaveCount(0);
  await app.page.keyboard.press("Enter");
  await expect(chat).toHaveAttribute("data-thread", "a");
  await app.page.keyboard.press("ControlOrMeta+j");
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
  await app.quit();
});
