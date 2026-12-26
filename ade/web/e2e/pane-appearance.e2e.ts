import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, newHome, poppedTab, seedIndex, test, withPopup, type Launch } from "./app";

async function open(launch: Launch) {
  const home = newHome();
  const cwd = join(home, "repo");
  mkdirSync(cwd);
  execFileSync("git", ["init", "-q", "-b", "main"], {
    cwd,
    env: { ...process.env, HOME: home, GIT_CONFIG_NOSYSTEM: "1" },
  });
  writeFileSync(join(cwd, "answer.js"), "const answer = 42;\n");
  seedIndex(home, [{ id: "appearance", title: "Appearance", cwd, updated: 1, command: [] }]);
  const app = await launch(home, { SHELL: "/bin/sh" }, { inheritEnv: false });
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "appearance");
  return { app, cwd };
}

// Writes from a second window deliver a real storage event to the running editor or PTY.
async function theme(page: Page, mode: "light" | "dark") {
  await page.evaluate((scheme) => {
    const settings = {
      scheme,
      darkTheme: "test",
      lightTheme: "test",
      separateFonts: true,
      fontFamilyCode: "Courier New",
      fontSizeCode: 17,
      fontFamilyTerminal: "Menlo",
      fontSizeTerminal: scheme === "dark" ? 20 : 10,
    };
    const custom = {
      id: "test",
      name: "Test",
      dark: { background: "#142536", foreground: "#def012" },
      light: { background: "#fedcab", foreground: "#152536" },
      syntax: { dark: { keyword: "#afc7f5" }, light: { keyword: "#782069" } },
    };
    localStorage.setItem("agent.appearance.v1", JSON.stringify({ version: 1, settings, themes: [custom] }));
  }, mode);
}

async function settingsFromSecondWindow(app: Awaited<ReturnType<Launch>>, run: (popup: Page) => Promise<void>) {
  await app.page.locator('[data-tab="overview"]').click({ button: "right" });
  await app.page.getByRole("menuitem", { name: "Pop out" }).click();
  await withPopup(app.port, await poppedTab(app.port, "overview", 2), run);
}

test("the cursor line distinguishes an untracked file, its first commit and subsequent edits", async ({ launch }) => {
  const { app, cwd } = await open(launch);
  const { page } = app;
  const files = page.getByTestId("files");
  await page.locator('[data-tab="files"]').click();
  await files.getByRole("treeitem", { name: /answer\.js/ }).click();
  const uncommitted = files.getByText("Line 1: not committed yet", { exact: true });
  await expect(uncommitted).toBeVisible();
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=Sam", "-c", "user.email=sam@example.invalid", ...args], { cwd });
  git("add", "answer.js");
  git("commit", "-qm", "Record the answer");
  await files.getByRole("button", { name: "Refresh workspace files" }).click();
  await expect(files.getByText("Line 1: Sam · Record the answer", { exact: true })).toBeVisible();
  const editor = files.locator(".cm-content");
  await editor.focus();
  await page.keyboard.press("ControlOrMeta+Home");
  await page.keyboard.insertText("// ");
  await expect.poll(() => readFileSync(join(cwd, "answer.js"), "utf8")).toBe("// const answer = 42;\n");
  await expect(uncommitted).toBeVisible();
  expect(await app.quit()).toBe(0);
});

test("the open editor takes another window's code font and syntax colors without losing undo", async ({ launch }) => {
  const { app, cwd } = await open(launch);
  const { page } = app;
  await page.locator('[data-tab="files"]').click();
  await page.getByRole("treeitem", { name: /answer\.js/ }).click();
  const editor = page.locator(".cm-content");
  await editor.click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("// undo me");
  await expect(editor).toContainText("// undo me");
  await settingsFromSecondWindow(app, async (popup) => {
    await theme(popup, "dark");
    await expect(editor).toHaveCSS("font-size", "17px");
    await expect(editor).toHaveCSS("font-family", /Courier New/);
    await expect(page.locator(".cm-editor")).toHaveCSS("background-color", "rgb(20, 37, 54)");
    await expect(editor.getByText("const", { exact: true })).toHaveCSS("color", "rgb(175, 199, 245)");
    await theme(popup, "light");
    await expect(editor.getByText("const", { exact: true })).toHaveCSS("color", "rgb(120, 32, 105)");
  });
  // The returning overview takes its place in the same dock as Files, and its tab is picked with it.
  await expect(page.locator('[data-tab="overview"]')).toBeVisible();
  await page.locator('[data-tab="files"]').click();
  await editor.click();
  await page.keyboard.press("ControlOrMeta+z");
  await expect(editor).toHaveText("const answer = 42;");
  await expect.poll(() => readFileSync(join(cwd, "answer.js"), "utf8")).toBe("const answer = 42;\n");
  expect(await app.quit()).toBe(0);
});

test("Markdown source links place edits at one-based UTF-16 columns in the linked file", async ({ launch }) => {
  const { app, cwd } = await open(launch);
  writeFileSync(join(cwd, "source.txt"), "Header\nA🚦BC\ndef\n");
  writeFileSync(join(cwd, "links.md"), "[Suffix](./source.txt:2:4)\n\n[Fragment](./source.txt#L3C3-L3C4)\n");
  const { page } = app;
  const files = page.getByTestId("files");
  await page.locator('[data-tab="files"]').click();
  const links = files.getByRole("treeitem", { name: /links\.md/ });
  await links.click();
  await files.getByRole("button", { name: "Show rendered Markdown" }).click();
  const edit = async (label: string, before: string, after: string) => {
    await files.getByRole("link", { name: label }).click();
    const line = files.locator(".cm-activeLine");
    await expect(line).toHaveText(before);
    await files.locator(".cm-content").focus();
    await page.keyboard.insertText("!");
    await expect(line).toHaveText(after);
    await page.keyboard.press("ControlOrMeta+z");
    await expect(line).toHaveText(before);
  };
  await edit("Suffix", "A🚦BC", "A🚦!BC");
  await files.getByRole("button", { name: "Back to the files" }).click();
  await links.click();
  await edit("Fragment", "def", "de!f");
  expect(await app.quit()).toBe(0);
  expect(readFileSync(join(cwd, "source.txt"), "utf8")).toBe("Header\nA🚦BC\ndef\n");
});

test("a local SVG is decoded at its intrinsic size, with a usable fallback for a broken image", async ({ launch }) => {
  const { app, cwd } = await open(launch);
  const name = "example.svg";
  const path = join(cwd, name);
  const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="17" height="9"><rect width="17" height="9"/></svg>';
  writeFileSync(path, svg);
  const { page } = app;
  const files = page.getByTestId("files");
  await page.evaluate(() => {
    document.addEventListener("securitypolicyviolation", (event) => {
      if (event.effectiveDirective === "img-src") document.body.dataset.blockedImage = event.blockedURI.split(":")[0];
    });
  });
  await page.locator('[data-tab="files"]').click();
  await files.getByRole("treeitem", { name: /example\.svg/ }).click();
  const image = files.getByRole("img", { name });
  await expect(image).toHaveAttribute("src", /^data:image\/svg\+xml;base64,/);
  const dimensions = () =>
    image.evaluate((img) => {
      const file = img as HTMLImageElement;
      return [file.naturalWidth, file.naturalHeight, document.body.dataset.blockedImage ?? ""];
    });
  await expect.poll(dimensions).toEqual([17, 9, ""]);
  writeFileSync(path, "Invalid SVG");
  await expect(files.getByRole("alert")).toContainText("This image cannot be displayed");
  writeFileSync(path, svg);
  await expect.poll(dimensions).toEqual([17, 9, ""]);
  expect(await app.quit()).toBe(0);
});

test("a running PTY takes a new palette and font size without restarting its shell", async ({ launch }) => {
  test.skip(process.platform === "win32", "This size and PID probe needs a POSIX shell and stty.");
  const { app, cwd } = await open(launch);
  const { page } = app;
  await page.getByRole("button", { name: "New terminal" }).click();
  const terminal = page.locator("[data-terminal]");
  const dimensions = async (label: string) => {
    await terminal.click();
    await page.keyboard.type("(echo $$; stty size) > " + label + "\n");
    const file = join(cwd, label);
    const read = () => (existsSync(file) ? readFileSync(file, "utf8").trim() : "");
    await expect.poll(read).toMatch(/^\d+\s+\d+ \d+$/);
    const [pid, rows, cols] = read().split(/\s+/).map(Number);
    return { pid, rows: rows!, cols: cols! };
  };
  const initial = await dimensions("initial");
  const colors = terminal.locator(".xterm-scrollable-element");
  await settingsFromSecondWindow(app, async (popup) => {
    await theme(popup, "dark");
    await expect(colors).toHaveCSS("background-color", "rgb(20, 37, 54)");
    const dark = await dimensions("large");
    expect(dark.pid).toBe(initial.pid);
    expect(dark.rows).toBeLessThan(initial.rows);
    expect(dark.cols).toBeLessThan(initial.cols);
    await theme(popup, "light");
    await expect(colors).toHaveCSS("background-color", "rgb(254, 220, 171)");
    const light = await dimensions("small");
    expect(light.pid).toBe(initial.pid);
    expect(light.rows).toBeGreaterThan(initial.rows);
    expect(light.cols).toBeGreaterThan(initial.cols);
  });
  expect(await app.quit()).toBe(0);
});
