import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  enableThreadWindows,
  closeTarget,
  expect,
  invoke,
  maskedText,
  newHome,
  pageTargets,
  poppedTab,
  readIndex,
  readSession,
  readShared,
  seedIndex,
  seedSession,
  test,
  withPopup,
} from "./app";
import { memoryClipboard } from "./desktop-fixtures";
import type { Page } from "@playwright/test";

function windowRepo(home: string) {
  const cwd = join(home, "repo");
  mkdirSync(cwd);
  execFileSync("git", ["init", "-q", "-b", "main"], { cwd });
  return cwd;
}

const session = (cwd: string, id: string, title: string, updated: number) => ({
  id,
  title,
  cwd,
  updated,
  command: [],
});
const tabs = (active: number, children: unknown[]) => ({
  panel_name: "TabPanel",
  info: { tabs: { active_index: active } },
  children,
});
const panel = (name: string, state: unknown = null) => ({ panel_name: name, info: { panel: state }, children: [] });

/** A layout as Agent 0.1.138 and older write it: the chat and a lane side by side, the diff, files and overview on the right. */
const oldLayout = {
  kind: "layout",
  id: null,
  dock: {
    version: 1,
    center: {
      panel_name: "StackPanel",
      info: { stack: { sizes: [600, 600], axis: 0 } },
      children: [tabs(0, [panel("Chat")]), tabs(0, [panel("Lane", { session: "second" })])],
    },
    right_dock: {
      panel: tabs(0, [panel("Diff"), panel("Files"), panel("Overview")]),
      placement: "Right",
      size: 360,
      open: true,
    },
    bottom_dock: { panel: tabs(0, []), placement: "Bottom", size: 240, open: false },
  },
};

const lastLayout = (home: string) =>
  readIndex(home).findLast((record) => record.kind === "layout")?.dock as
    | { version: number; layout?: unknown }
    | undefined;
const savedWithout = (home: string, kind: string) => {
  const saved = lastLayout(home);
  return saved?.version === 2 && !JSON.stringify(saved.layout).includes(`"kind":"${kind}"`);
};
const box = async (page: Page, selector: string) => (await page.locator(selector).boundingBox())!;
const inDock = (page: Page, key: string) =>
  page.evaluate(
    (key) => document.querySelector(`[data-tab="${key}"]`)?.closest("[data-dock]")?.getAttribute("data-dock") ?? null,
    key,
  );

test("a layout Agent 0.1.138 wrote opens, and a lane comes back after a restart with its session", async ({
  launch,
}) => {
  const home = newHome();
  const cwd = windowRepo(home);
  seedIndex(home, [session(cwd, "first", "First", 2), session(cwd, "second", "Second", 1), oldLayout]);
  const index = join(home, ".agents", "app", "index.log");
  const before = readFileSync(index);
  let app = await launch(home);
  const lane = app.page.locator('[data-tab="lane:second"]');
  await expect(lane).toHaveText("Second");
  expect((await box(app.page, '[data-tab="lane:second"]')).x).toBeGreaterThan(
    (await box(app.page, '[data-tab="chat"]')).x,
  );
  expect(await inDock(app.page, "overview")).toBe("right");
  // Beside the sidebar the panes still fit the window: CI's macOS runner opens it 1024 px wide.
  const overflow = await app.page.evaluate(() =>
    Math.max(
      ...[...document.querySelectorAll("section[data-group]")].map((group) => group.getBoundingClientRect().right),
    ),
  );
  expect(overflow).toBeLessThanOrEqual(await app.page.evaluate(() => innerWidth));

  // Under the chat now, by dragging its tab to the bottom edge of the chat's group.
  const chatGroup = await box(app.page, 'section[data-group]:has([data-tab="chat"])');
  const from = await box(app.page, '[data-tab="lane:second"]');
  await app.page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
  await app.page.mouse.down();
  await app.page.mouse.move(chatGroup.x + chatGroup.width / 2, chatGroup.y + chatGroup.height - 12, { steps: 8 });
  await app.page.mouse.up();
  const below = async (page: Page) => {
    const [chat, moved] = [await box(page, '[data-tab="chat"]'), await box(page, '[data-tab="lane:second"]')];
    return moved.y > chat.y + chat.height && Math.abs(moved.x - chat.x) < 4;
  };
  await expect.poll(() => below(app.page)).toBe(true);
  // A press on the tab saved its activation before the drop; the quit below must come after the drop's save.
  await expect.poll(() => JSON.stringify(lastLayout(home))).toContain('"axis":"column"');
  expect(readFileSync(index + ".pre-migration").subarray(0, before.length)).toEqual(before);

  expect(await app.quit()).toBe(0);
  app = await launch(home);
  await expect(app.page.locator('[data-tab="lane:second"]')).toHaveText("Second");
  await expect.poll(() => below(app.page)).toBe(true);
  await app.quit();
});

test("WIN-58/59: Labs gates the thread menu, and both windows can return the last edit", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(windowRepo(home), "first", "First", 1)]);
  const app = await launch(home);
  const page = app.page;
  const title = page.getByRole("button", { name: "Thread actions for First", exact: true });
  const action = page.getByRole("menuitem", { name: "Pop out into window" });
  await title.click();
  const find = page.getByRole("menuitem", { name: "Find in thread" });
  await expect(find).toBeVisible();
  await expect(find.locator('[aria-hidden="true"][style*="mask-image"]')).toHaveCount(1);
  expect(await find.evaluate((item) => item instanceof HTMLElement && item.offsetHeight)).toBe(28);
  expect(await find.evaluate((item) => item.closest<HTMLElement>('[role="menu"]')?.offsetWidth)).toBe(251);
  await expect(action).toHaveCount(0);
  // The menu ignores an Escape pressed while it opens, and takes a press outside it until its exit ends.
  await expect(async () => {
    await page.keyboard.press("Escape");
    await expect(find).toHaveCount(0, { timeout: 1000 });
  }).toPass();
  await page.keyboard.press(process.platform === "darwin" ? "Meta+," : "Control+,");
  await page.locator("nav.settings-nav").getByRole("button", { name: "Labs", exact: true }).click();
  await page.getByRole("button", { name: "I understand" }).click();
  const toggle = page.getByRole("switch", { name: "Thread pop-out windows" });
  await expect(toggle).not.toBeChecked();
  await toggle.click();
  await expect(toggle).toBeChecked();
  await page.keyboard.press("Escape");
  const message = (target: Page) => target.getByTestId("chat").getByRole("textbox", { name: "Message", exact: true });
  await message(page).fill("main draft");
  for (const source of ["popup", "main"]) {
    // A window that takes the focus back closes the menu while it opens.
    await expect(async () => {
      if (!(await action.isVisible())) await title.click({ timeout: 2000 });
      await action.click({ timeout: 2000 });
    }).toPass();
    const id = await poppedTab(app.port, "chat", 2);
    await withPopup(
      app.port,
      id,
      async (popup) => {
        await expect(message(popup)).toHaveValue(source === "popup" ? "main draft" : "popup edit");
        await expect(page.getByText("This thread is in its own window", { exact: true })).toBeVisible();
        await page.getByRole("button", { name: "Show window", exact: true }).click();
        await expect.poll(() => popup.evaluate(() => document.hasFocus())).toBe(true);
        await expect(page.getByTestId("chat")).toHaveCount(0);
        await message(popup).fill(source + " edit");
        if (source === "popup") await popup.getByRole("button", { name: "Return to main window", exact: true }).click();
        else await page.getByRole("button", { name: "Bring back here" }).click();
        await expect(message(page)).toHaveValue(source + " edit");
      },
      false,
    );
  }
  expect(await app.quit()).toBe(0);
});

test("WIN-58: the thread.popout binding and sidebar return a thread even after disabling Labs", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(windowRepo(home), "first", "First", 1)]);
  writeFileSync(
    join(home, ".agents", "app", "keybindings.json"),
    JSON.stringify([{ key: "mod+shift+u", command: "thread.popout" }]),
  );
  const app = await launch(home);
  const page = app.page;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "first");
  await page.keyboard.press("ControlOrMeta+Shift+KeyU");
  await page.keyboard.press("ControlOrMeta+k");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await expect(palette).toBeVisible();
  await page.keyboard.type("Pop out into window");
  await expect(palette.getByRole("option", { name: /Pop out into window/ })).toContainText(
    "Enable separate thread windows in Settings.",
  );
  await palette.getByRole("button", { name: "Close command palette" }).click();
  await expect(palette).toBeHidden();
  expect(await pageTargets(app.port)).toHaveLength(1);
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "first");
  await enableThreadWindows(page);
  await page.keyboard.press("ControlOrMeta+Shift+KeyU");
  const target = await poppedTab(app.port, "chat", 2);
  await withPopup(
    app.port,
    target,
    async (popup) => {
      await expect(popup.getByTestId("chat")).toHaveAttribute("data-thread", "first");
      await enableThreadWindows(page, false);
      await page.locator('[data-session="first"]').click({ button: "right" });
      await page.getByRole("menuitem", { name: "Return to main window" }).click();
      await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "first");
    },
    false,
  );
  await page.locator('[data-session="first"]').click({ button: "right" });
  await expect(page.getByRole("menuitem", { name: "Rename…" })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Pop out into window" })).toHaveCount(0);
  await app.quit();
});

const palette = async (page: Page, label: string) => {
  await page.keyboard.press("ControlOrMeta+k");
  const dialog = page.getByRole("dialog", { name: "Command palette" });
  await expect(dialog).toBeVisible();
  await page.keyboard.type(label);
  await expect(dialog.getByText(label, { exact: true })).toBeVisible();
  await page.keyboard.press("Enter");
};

test("CFG-21: the palette's Broadcast mode shows in the title bar and masks Settings and a popped-out thread, not a copy", async ({
  launch,
}) => {
  const home = newHome();
  const text = "Write to ada@example.com";
  seedIndex(home, [session(windowRepo(home), "first", "First", 1)]);
  seedSession(home, "first", [{ seq: 1, at: 1, event: { type: "agent_text", text } }]);
  writeFileSync(join(home, ".agents", "settings.json"), JSON.stringify({ headroom_url: "http://203.0.113.7:8787" }));
  const app = await launch(home);
  const { page } = app;
  const reply = page.getByTestId("chat").getByText(text);
  const marker = page.getByRole("button", { name: "Turn off Broadcast mode" });
  await expect(reply).toBeVisible();
  await expect(marker).toHaveCount(0);
  expect(await maskedText(page)).toEqual([]);
  await palette(page, "Toggle Broadcast mode");
  await expect(marker).toBeVisible();
  await expect.poll(() => maskedText(page)).toContain("ada@example.com");

  await reply.selectText();
  // The copy ends here, so the test leaves this computer's clipboard alone.
  const copied = page.evaluate(
    () =>
      new Promise<string>((done) =>
        window.addEventListener(
          "copy",
          (event) => {
            event.preventDefault();
            done(event.clipboardData!.getData("text/plain") || String(getSelection()));
          },
          { once: true },
        ),
      ),
  );
  await page.keyboard.press("ControlOrMeta+c");
  expect((await copied).trim()).toBe(text);

  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings", exact: true });
  await settings.locator('[data-settings-section="/settings/providers"]').click();
  await expect(settings.getByText("http://203.0.113.7:8787")).toBeVisible();
  await expect.poll(() => maskedText(page)).toContain("203.0.113.7");
  await page.keyboard.press("Escape");
  await expect(settings).toHaveCount(0);

  await enableThreadWindows(page);
  await palette(page, "Pop out into window");
  await withPopup(app.port, await poppedTab(app.port, "chat", 2), async (popup) => {
    await expect(popup.getByText(text)).toBeVisible();
    await expect.poll(() => maskedText(popup)).toContain("ada@example.com");
  });

  await palette(page, "Toggle Broadcast mode");
  await expect(marker).toHaveCount(0);
  expect(await maskedText(page)).toEqual([]);
  await app.quit();
});

test("WIN-58: command palette moves a conversation and brings it back", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(windowRepo(home), "first", "First", 1)]);
  const app = await launch(home);
  const page = app.page;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "first");
  await enableThreadWindows(page);
  await palette(page, "Pop out into window");
  const id = await poppedTab(app.port, "chat", 2);
  await withPopup(
    app.port,
    id,
    async (popup) => {
      await expect(popup.getByTestId("chat")).toHaveAttribute("data-thread", "first");
      await palette(page, "Return to main window");
      await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "first");
    },
    false,
  );
  await app.quit();
});

test("WIN-60: closing the main window closes both detached windows", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(windowRepo(home), "first", "First", 1)]);
  const app = await launch(home);
  const [main] = await pageTargets(app.port);
  for (const [tab, count] of [
    ["diff", 2],
    ["files", 3],
  ] as const) {
    await app.page.locator('[data-tab="' + tab + '"]').click({ button: "right" });
    await app.page.getByRole("menuitem", { name: "Pop out", exact: true }).click();
    await poppedTab(app.port, tab, count);
  }
  await closeTarget(app.port, main!.id);
  await expect.poll(() => app.process.exitCode, { timeout: 10000 }).toBe(0);
  await app.browser.close();
});

test("WIN-60: the native browser stays in the main window when its tab is popped out", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(windowRepo(home), "first", "First", 1)]);
  const app = await launch(home);
  const page = app.page;
  await page.getByRole("button", { name: "Open browser", exact: true }).click();
  const tab = page.locator('[data-tab^="browser"]');
  await tab.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Pop out", exact: true }).click();
  const target = await poppedTab(app.port, "browser", 2);
  await withPopup(
    app.port,
    target,
    async (popup) => {
      await expect(page.locator("[data-browser-tab]:visible")).toHaveCount(1);
      await expect(popup.locator("[data-browser-tab]")).toHaveCount(0);
      await expect(popup.getByText("This browser tab is in the main window", { exact: true })).toBeVisible();
      await test
        .info()
        .attach("browser-placeholder", { body: await popup.screenshot({ scale: "css" }), contentType: "image/png" });
      await Promise.all([
        popup.waitForEvent("close"),
        popup.getByRole("button", { name: "Return to main window to view browser" }).click(),
      ]);
    },
    false,
  );
  await expect(tab).toHaveCount(1);
  await expect(page.locator("[data-browser-tab]:visible")).toHaveCount(1);
  await app.quit();
});

test("a layout saved while the chat is popped out has the chat in the center after a restart", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(windowRepo(home), "first", "First", 1)]);
  let app = await launch(home);
  await enableThreadWindows(app.page);
  await app.page.locator('[data-tab="chat"]').click({ button: "right" });
  // CEF can suspend timers as soon as the other window becomes active.
  // Leave them paused through the disk assertion so a debounced write cannot rescue it.
  const clockStart = Date.now();
  await app.page.clock.install({ time: clockStart });
  await app.page.clock.pauseAt(clockStart + 1_000);
  await app.page.getByRole("menuitem", { name: "Pop out" }).click();
  await poppedTab(app.port, "chat", 2);
  await expect(app.page.locator('[data-tab="chat"]')).toHaveCount(0);
  await expect.poll(() => savedWithout(home, "chat")).toBe(true);
  await app.page.clock.resume();

  expect(await app.quit()).toBe(0);
  app = await launch(home);
  await expect(app.page.locator('[data-tab="chat"]')).toHaveCount(1);
  expect(await inDock(app.page, "chat")).toBeNull();

  // Closing a popped-out window gives its tab back, and a later pop-out still gets a window beside the open one.
  const popOut = async (key: string) => {
    await app.page.locator(`[data-tab="${key}"]`).click({ button: "right" });
    await app.page.getByRole("menuitem", { name: "Pop out" }).click();
    await expect(app.page.locator(`[data-tab="${key}"]`)).toHaveCount(0);
  };
  await popOut("diff");
  await popOut("files");
  await poppedTab(app.port, "files", 3);
  await closeTarget(app.port, await poppedTab(app.port, "diff", 3));
  await expect(app.page.locator('[data-tab="diff"]')).toHaveCount(1);
  expect(await inDock(app.page, "diff")).toBe("right");
  await popOut("overview");
  await poppedTab(app.port, "overview", 3);
  await app.quit();
});

test("a detached chat stays on the selected session even when the most recent session differs", async ({ launch }) => {
  const home = newHome();
  const cwd = windowRepo(home);
  seedIndex(home, [session(cwd, "latest", "Latest", 99), session(cwd, "007", "Selected", 1)]);
  const app = await launch(home, {}, { inheritEnv: false });
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "latest");
  await app.page.locator('[data-session="007"]').click();
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "007");
  await enableThreadWindows(app.page);
  await app.page.locator('[data-tab="chat"]').click({ button: "right" });
  await app.page.getByRole("menuitem", { name: "Pop out" }).click();
  const target = await poppedTab(app.port, "chat", 2);
  await withPopup(app.port, target, async (popup) => {
    await expect(popup.getByTestId("chat")).toHaveAttribute("data-thread", "007");
  });
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "007");
  expect(await app.quit()).toBe(0);
});

test("closing a subscribed chat window releases its read state and keeps the main subscription", async ({ launch }) => {
  const home = newHome();
  const cwd = windowRepo(home);
  const command = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [
    { ...session(cwd, "first", "First", 2), command },
    { ...session(cwd, "other", "Other", 1), command },
  ]);
  const app = await launch(home, { ADE_FAKE_CHUNKS: "3" }, { inheritEnv: false });
  const { page } = app;
  const chat = page.getByTestId("chat");
  const latest = (id: string) => readIndex(home).findLast((row) => row.id === id);
  const finished = (id: string, unread: boolean) =>
    expect.poll(() => latest(id)).toMatchObject({ working: false, unread });
  const send = (target: Page, id: string, text: string) => invoke(target, "send_prompt", { id, text, attachments: [] });
  await expect(chat).toHaveAttribute("data-thread", "first");
  await enableThreadWindows(page);
  await page.locator('[data-tab="chat"]').click({ button: "right" });
  await page.getByRole("menuitem", { name: "Pop out" }).click();
  const target = await poppedTab(app.port, "chat", 2);
  await withPopup(app.port, target, async (popup) => {
    const detached = popup.getByTestId("chat");
    await expect(detached.getByRole("textbox", { name: "Message", exact: true })).toBeEnabled();
    await send(popup, "first", "While detached");
    await expect(detached.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
    await finished("first", false);
    // Switch before closing the popup. Remounting "first" in the main window would hide a leaked view on exit.
    await page.locator('[data-session="other"]').click();
    await expect(page.locator("header.window-titlebar h2")).toHaveText("Other");
    await expect(detached).toHaveAttribute("data-thread", "first");
    await expect(chat).toHaveAttribute("data-thread", "other");
    const otherMessage = chat.getByRole("textbox", { name: "Message", exact: true });
    await otherMessage.fill("Other draft");
    await page.locator('[data-session="first"]').click();
    await expect(page.getByRole("button", { name: "Bring back here" })).toBeVisible();
    await expect(chat).toHaveCount(0);
    await page.locator('[data-session="other"]').click();
    await expect(otherMessage).toHaveValue("Other draft");
  });
  await expect(chat).toHaveAttribute("data-thread", "other");
  await expect(chat.getByRole("textbox", { name: "Message", exact: true })).toBeEnabled();
  await send(page, "first", "After the popup closed");
  await finished("first", true);
  await send(page, "other", "Only the main window");
  await expect(chat.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await finished("other", false);
  await page.locator('[data-session="first"]').click();
  await expect(chat.locator('[data-row="user"]')).toHaveText([/While detached/, /After the popup closed/]);
  await finished("first", false);
  expect(await app.quit()).toBe(0);
});

test("a detached terminal keeps the shell, cwd, size, searchable scrollback and single input stream", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "This PTY probe uses a POSIX shell and stty.");
  const home = newHome();
  const cwd = windowRepo(home);
  const nested = join(cwd, "nested");
  mkdirSync(nested);
  // The program asks for the cursor position once on startup, then once while detached. A replay of old output
  // or two active terminal parsers would send an extra answer to the program. No clipboard access is involved.
  writeFileSync(
    join(nested, "probe.cjs"),
    String.raw`
const fs = require("node:fs");
let input = "";
const ask = () => process.stdout.write("\x1b[6n");
process.stdin.setRawMode(true);
process.stdin.setEncoding("utf8");
process.stdin.on("data", (chunk) => {
  input += chunk;
  const replies = String((input.match(/\x1b\[\d+;\d+R/g) ?? []).length);
  fs.writeFileSync("replies", replies);
  if (chunk.includes("i")) setTimeout(() => fs.writeFileSync("idle", fs.readFileSync("replies")), 5_500);
  if (chunk.includes("r")) ask();
  if (chunk.includes("q")) {
    process.stdin.setRawMode(false);
    fs.writeFileSync("total", replies);
    process.exit(0);
  }
});
ask();
`,
  );
  seedIndex(home, [session(cwd, "shell-owner", "Shell owner", 2), session(home, "elsewhere", "Elsewhere", 1)]);
  const app = await launch(home, { SHELL: "/bin/sh" }, { inheritEnv: false });
  const { page } = app;
  const read = (file: string) => {
    const path = join(nested, file);
    return existsSync(path) ? readFileSync(path, "utf8").trim() : "";
  };
  const run = async (target: Page, command: string) => {
    const terminal = target.locator("[data-terminal]");
    await expect(terminal.locator(".xterm")).toBeVisible();
    await terminal.click();
    await target.keyboard.type(command + "\n");
  };
  const find = async (target: Page, needle: string) => {
    await target.locator("[data-terminal]").click();
    await target.keyboard.press(process.platform === "darwin" ? "Meta+f" : "Control+Shift+f");
    const field = target.getByRole("textbox", { name: "Find in terminal" });
    await field.fill(needle);
    await expect(target.getByRole("search")).toContainText("1 of 1");
    await field.press("Escape");
  };

  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "shell-owner");
  await page.getByRole("button", { name: "New terminal" }).click();
  await run(page, "cd nested; echo $$ > start.pid; stty size > start.size; printf 'before-%s\\n' detach; seq 1 80");
  await expect.poll(() => read("start.size")).toMatch(/^\d+ \d+$/);
  const pid = read("start.pid");
  expect(pid).toMatch(/^\d+$/);
  await find(page, "before-detach");
  await run(page, `"${process.execPath}" probe.cjs`);
  await expect.poll(() => read("replies")).toBe("1");
  await page.locator('[data-session="elsewhere"]').click();
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "elsewhere");
  const tab = page.locator('[data-tab^="terminal:"]');
  await tab.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Pop out" }).click();
  const target = await poppedTab(app.port, "terminal", 2);
  await withPopup(app.port, target, async (popup) => {
    const query = new URLSearchParams(popup.url().split("#/pop-out?")[1]);
    expect(query.get("session")).toBe(JSON.stringify("shell-owner"));
    // Let the PTY itself mark an idle interval with the other window in front. Reactivating the popup
    // must not replay the program's earlier cursor-position request or restart its input stream.
    await expect(popup.locator("[data-terminal] .xterm-helper-textarea")).toBeFocused();
    await popup.keyboard.press("i");
    await page.locator('[data-session="elsewhere"]').click();
    await expect.poll(() => read("idle"), { timeout: 10_000 }).toBe("1");
    await find(popup, "before-detach");
    expect(read("replies")).toBe("1");
    await popup.keyboard.press("r");
    await expect.poll(() => read("replies")).toBe("2");
    await popup.keyboard.press("q");
    await expect.poll(() => read("total")).toBe("2");
    await run(popup, "echo $$ > popup.pid; stty size > popup.size; echo once >> writes; printf 'after-%s\\n' detach");
    await expect.poll(() => read("popup.pid")).toBe(pid);
    await expect.poll(() => read("writes")).toBe("once");
    expect(read("popup.size")).toMatch(/^\d+ \d+$/);
    expect(read("popup.size")).not.toBe(read("start.size"));
    await find(popup, "after-detach");
  });
  await expect(tab).toHaveCount(1);
  await find(page, "before-detach");
  await find(page, "after-detach");
  await run(page, "echo $$ > returned.pid; stty size > returned.size");
  await expect.poll(() => read("returned.size")).toBe(read("start.size"));
  expect(read("returned.pid")).toBe(pid);
  expect(read("writes")).toBe("once");
  await run(page, "exit 3");
  await expect(page.locator('[data-testid^="terminal-"]').getByRole("status")).toContainText("Exited with code 3.");
  expect(await app.quit()).toBe(0);
});

function processAlive(pid: number) {
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ESRCH") return false;
    throw error;
  }
}

test("closing the terminal never submits an unfinished shell command", async ({ launch }) => {
  test.skip(process.platform === "win32", "The incomplete-input probe uses a POSIX shell.");
  const home = newHome();
  const cwd = windowRepo(home);
  seedIndex(home, [session(cwd, "cancel", "Cancel", 1)]);
  const app = await launch(home, { SHELL: "/bin/sh" }, { inheritEnv: false });
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "cancel");
  await app.page.getByRole("button", { name: "New terminal" }).click();
  const terminal = app.page.locator("[data-terminal]");
  await terminal.click();
  await app.page.keyboard.type("echo $$ > child.pid\n");
  // Typed ahead of the prompt, the line would be echoed twice and broken where the search cannot join it.
  await expect.poll(() => existsSync(join(cwd, "child.pid"))).toBe(true);
  await app.page.keyboard.type("echo unfinished > unintended.txt");
  await app.page.keyboard.press(process.platform === "darwin" ? "Meta+f" : "Control+Shift+f");
  const field = app.page.getByRole("textbox", { name: "Find in terminal" });
  await field.fill("unintended.txt");
  await expect(app.page.getByRole("search")).toContainText("1 of 1");
  await field.press("Escape");
  const pid = Number(readFileSync(join(cwd, "child.pid"), "utf8"));
  expect(pid).toBeGreaterThan(1);
  const tab = app.page.locator('[data-tab^="terminal:"]');
  await tab.click({ button: "right" });
  await app.page.getByRole("menuitem", { name: "Close", exact: true }).click();
  await app.page
    .getByRole("dialog", { name: "Close this terminal?" })
    .getByRole("button", { name: "Close terminal" })
    .click();
  await expect(tab).toHaveCount(0);
  await expect.poll(() => processAlive(pid)).toBe(false);
  expect(existsSync(join(cwd, "unintended.txt"))).toBe(false);
  expect(await app.quit()).toBe(0);
});

test("WIN-61: returning a detached terminal keeps its process until the main window quits", async ({ launch }) => {
  test.skip(process.platform === "win32", "The PID probe uses a POSIX shell.");
  const home = newHome();
  const cwd = windowRepo(home);
  seedIndex(home, [session(cwd, "detached", "Detached terminal", 1)]);
  const app = await launch(home, { SHELL: "/bin/sh" }, { inheritEnv: false });
  const page = app.page;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "detached");
  await page.getByRole("button", { name: "New terminal" }).click();
  await page.locator("[data-terminal]").click();
  await page.keyboard.type("echo $$ > shell.pid; sh -c 'echo $$ > job.pid; exec sleep 120'\n");
  const pid = (name: string) => {
    const path = join(cwd, name);
    return existsSync(path) ? Number(readFileSync(path, "utf8")) : 0;
  };
  await expect.poll(() => pid("job.pid")).toBeGreaterThan(1);
  const processes = [pid("shell.pid"), pid("job.pid")];
  const tab = page.locator('[data-tab^="terminal:"]');
  const detach = async () => {
    await tab.click({ button: "right" });
    await page.getByRole("menuitem", { name: "Pop out" }).click();
    await expect(tab).toHaveCount(0);
    return poppedTab(app.port, "terminal", 2);
  };
  await closeTarget(app.port, await detach());
  await expect(tab).toHaveCount(1);
  expect(processes.map(processAlive)).toEqual([true, true]);
  await detach();
  expect(processes.map(processAlive)).toEqual([true, true]);
  expect(await app.quit()).toBe(0);
  await expect.poll(() => processes.map(processAlive)).toEqual([false, false]);
});

test("closing the final terminal tab stops its shell before Agent exits", async ({ launch }) => {
  test.skip(process.platform === "win32", "The PID probe uses a POSIX shell.");
  const home = newHome();
  const cwd = windowRepo(home);
  seedIndex(home, [session(cwd, "closed", "Close me", 1)]);
  const app = await launch(home, { SHELL: "/bin/sh" }, { inheritEnv: false });
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "closed");
  await app.page.getByRole("button", { name: "New terminal" }).click();
  await app.page.locator("[data-terminal]").click();
  // An idle shell can exit merely by reading EOF. Its foreground program must also close.
  await app.page.keyboard.type("echo $$ > shell.pid; sh -c 'echo $$ > job.pid; exec sleep 15'\n");
  const pid = (name: string) => {
    const path = join(cwd, name);
    return existsSync(path) ? Number(readFileSync(path, "utf8")) : 0;
  };
  await expect.poll(() => pid("job.pid")).toBeGreaterThan(1);
  const processes = [pid("shell.pid"), pid("job.pid")];
  expect(processes.map(processAlive)).toEqual([true, true]);
  const tab = app.page.locator('[data-tab^="terminal:"]');
  await tab.click({ button: "right" });
  await app.page.getByRole("menuitem", { name: "Close", exact: true }).click();
  await app.page
    .getByRole("dialog", { name: "Close this terminal?" })
    .getByRole("button", { name: "Close terminal" })
    .click();
  await expect(tab).toHaveCount(0);
  await expect.poll(() => processes.map(processAlive)).toEqual([false, false]);
  expect(await app.quit()).toBe(0);
});

test("New terminal runs the user's shell in the session's folder and types into it", async ({ launch }) => {
  const home = newHome();
  const folder = join(home, "work");
  mkdirSync(folder);
  seedIndex(home, [{ id: "t", title: "T", cwd: folder, updated: 1, command: [] }]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  // Before the session list loads, a new terminal has no session and opens in HOME.
  await expect(app.page.locator("header.window-titlebar h2")).toHaveText("T");
  await app.page.getByRole("button", { name: "New terminal" }).click();
  const terminal = app.page.locator("[data-terminal]");
  await expect(terminal.locator(".xterm")).toBeVisible();
  await terminal.click();
  // sh on macOS and Linux, cmd.exe on Windows: both read this line alike.
  await app.page.keyboard.type("echo hi> out.txt\n");
  await expect
    .poll(() => (existsSync(join(folder, "out.txt")) ? readFileSync(join(folder, "out.txt"), "utf8").trim() : ""))
    .toBe("hi");
  await app.quit();
});

test("An ended shell says how and restarts; closing a running terminal's tab asks first", async ({ launch }) => {
  const home = newHome();
  const folder = join(home, "work");
  mkdirSync(folder);
  seedIndex(home, [{ id: "t", title: "T", cwd: folder, updated: 1, command: [] }]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  await expect(app.page.locator("header.window-titlebar h2")).toHaveText("T");
  await app.page.getByRole("button", { name: "New terminal" }).click();
  const terminal = app.page.locator("[data-terminal]");
  const ended = app.page.locator('[data-testid^="terminal-"]').getByRole("status");
  await terminal.click();
  await app.page.keyboard.type("exit 3\n");
  await expect(ended).toHaveText(/Exited with code 3\./);

  await app.page.getByRole("button", { name: "Restart" }).click();
  await expect(ended).toHaveCount(0);
  await terminal.click();
  await app.page.keyboard.type("echo again > again.txt\n");
  await expect.poll(() => existsSync(join(folder, "again.txt"))).toBe(true);

  const tab = app.page.locator('[data-tab^="terminal:"]');
  const close = async (answer: boolean) => {
    await tab.click({ button: "right" });
    await app.page.getByRole("menuitem", { name: "Close", exact: true }).click();
    await expect(app.page.getByRole("menuitem")).toHaveCount(0);
    const dialog = app.page.getByRole("dialog", { name: "Close this terminal?" });
    await expect(dialog.getByRole("button", { name: "Keep open" })).toBeFocused();
    await dialog.getByRole("button", { name: answer ? "Close terminal" : "Keep open" }).click();
    await expect(dialog).toHaveCount(0);
  };
  await close(false);
  await expect(tab).toHaveCount(1);
  await terminal.click();
  await app.page.keyboard.type("echo stayed > kept.txt\n");
  await expect.poll(() => existsSync(join(folder, "kept.txt"))).toBe(true);
  await close(true);
  await expect(tab).toHaveCount(0);
  await app.quit();
});

test("mod+f in a terminal finds in its output and Escape gives the keys back", async ({ launch }) => {
  test.skip(process.platform === "win32", "cmd.exe has no printf");
  const home = newHome();
  seedIndex(home, [{ id: "t", title: "T", cwd: home, updated: 1, command: [] }]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  await expect(app.page.locator("header.window-titlebar h2")).toHaveText("T");
  await app.page.getByRole("button", { name: "New terminal" }).click();
  await app.page.locator("[data-terminal]").click();
  // The typed command holds no "needle", so only the output matches.
  await app.page.keyboard.type("printf 'n%sle\\nn%sle\\n' eed eed\n");
  await app.page.keyboard.press(process.platform === "darwin" ? "Meta+f" : "Control+Shift+f");
  const field = app.page.getByRole("textbox", { name: "Find in terminal" });
  await field.fill("needle");
  await expect(app.page.getByRole("search")).toContainText(/\d of 2/);
  await field.press("Escape");
  await expect(field).toHaveCount(0);
  await app.page.keyboard.type("echo back > back.txt\n");
  await expect.poll(() => existsSync(join(home, "back.txt"))).toBe(true);
  await app.quit();
});

test("A terminal program names its tab and copies with OSC 52, and a paste reaches it", async ({ launch }) => {
  test.skip(process.platform === "win32", "cmd.exe has no printf and sets its own title");
  const home = newHome();
  seedIndex(home, [{ id: "t", title: "T", cwd: home, updated: 1, command: [] }]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  await expect(app.page.locator("header.window-titlebar h2")).toHaveText("T");
  await app.page.getByRole("button", { name: "New terminal" }).click();
  await app.page.locator("[data-terminal]").click();
  await app.page.keyboard.type("printf '\\033]2;build log\\a\\033]52;c;%s\\a' $(printf 'copied ż' | base64)\n");
  await expect(app.page.locator('[data-tab^="terminal:"]')).toHaveText("build log");
  // shortcut: under Xvfb in CI the clipboard read back missed the copy (run 49520644942); macOS checks it.
  if (process.platform === "linux") {
    await app.quit();
    return;
  }
  await expect.poll(() => app.page.evaluate(() => navigator.clipboard.readText())).toBe("copied ż");

  await app.page.evaluate(() => navigator.clipboard.writeText("echo pasted > pasted.txt"));
  await app.page.keyboard.press("ControlOrMeta+v");
  await app.page.keyboard.press("Enter");
  await expect.poll(() => existsSync(join(home, "pasted.txt"))).toBe(true);
  await app.quit();
});

test("The diff tab shows every changed and untracked file of the session's repository, read only", async ({
  launch,
}) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...args], { cwd: repo });
  git("init", "-q", "-b", "main");
  writeFileSync(join(repo, "a.txt"), "one\ntwo\n");
  git("add", ".");
  git("commit", "-q", "-m", "init");
  git("tag", "initial");
  writeFileSync(join(repo, "committed.txt"), "a committed change\n");
  git("add", "committed.txt");
  git("commit", "-q", "-m", "second");
  writeFileSync(join(repo, "a.txt"), "one\nTWO\n");
  writeFileSync(join(repo, "new.txt"), "fresh\n");
  seedIndex(home, [{ id: "t", title: "T", cwd: repo, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] }]);
  const app = await launch(home);
  const diff = app.page.getByTestId("diff");
  await expect(
    diff
      .locator("span")
      .filter({ hasText: /^main$/ })
      .first(),
  ).toBeVisible();
  // The right dock is narrower than the file tree's 768px, so the files show as their headers.
  await expect(diff.locator("[data-slot=diff-review-file]")).toHaveText([/a\.txt/, /new\.txt/]);
  // The branch comparison has its own source. Selecting a base must not
  // change the uncommitted view when the user switches back.
  const source = diff.getByRole("combobox", { name: "Git scope" });
  await expect(source).toHaveValue("uncommitted");
  await source.selectOption("branch");
  await diff.getByRole("combobox", { name: "Diff base" }).selectOption("initial");
  await expect(diff.locator("[data-slot=diff-review-file]")).toHaveText([/a\.txt/, /committed\.txt/, /new\.txt/]);
  await diff.getByRole("combobox", { name: "Diff base" }).selectOption("");
  await source.selectOption("uncommitted");
  await expect(diff.locator("[data-slot=diff-review-file]")).toHaveText([/a\.txt/, /new\.txt/]);
  const changed = diff.getByText("TWO", { exact: true });
  await expect(changed).toBeVisible();
  await expect(diff.getByRole("button", { name: /^(Accept|Reject)/ })).toHaveCount(0);

  // A comment on the changed line goes to the agent as one anchored prompt.
  await changed.click();
  await app.page.keyboard.press("c");
  await app.page.keyboard.type("say why");
  await diff.getByRole("button", { name: "Send comment" }).click();
  await diff.getByRole("button", { name: "Send 1 comment" }).click();
  await expect(diff.getByRole("button", { name: "Send 1 comment" })).toHaveCount(0);
  const prompt = readSession(home, "t")
    .map((record) => record.event as { type: string; text?: string })
    .find((event) => event.type === "user");
  expect(prompt?.text).toContain("- a.txt:2: say why");
  await app.quit();
});

test("The files tab opens a file in the editor, saves an edit, and takes an outside write unless it holds unsaved text", async ({
  launch,
}) => {
  const home = newHome();
  const folder = join(home, "work");
  mkdirSync(join(folder, "src"), { recursive: true });
  writeFileSync(join(folder, "src", "a.txt"), "first\n");
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=Ann", "-c", "user.email=ann@example.com", ...args], { cwd: folder });
  git("init", "-q");
  git("add", "src/a.txt");
  git("commit", "-qm", "Initial text");
  // No agent of its own: Windows keeps the folder a program runs in, and this test deletes it.
  seedIndex(home, [{ id: "t", title: "T", cwd: folder, updated: 1, command: [] }]);
  const app = await launch(home);
  await app.page.locator('[data-tab="files"]').click();
  const files = app.page.getByTestId("files");
  await files.getByRole("treeitem", { name: /src/ }).click();
  await files.getByRole("treeitem", { name: /a\.txt/ }).click();
  const editor = files.locator(".cm-content");
  await expect(editor).toHaveText("first");
  await expect(files.getByText("Line 1: Ann · Initial text")).toBeVisible();

  await editor.click();
  await app.page.keyboard.press("ControlOrMeta+End");
  await app.page.keyboard.type("mine");
  await expect.poll(() => readShared(join(folder, "src", "a.txt")).toString()).toBe("first\nmine");
  await expect(files.getByText("Saved", { exact: true })).toBeVisible();

  // An outside write shows while the window stays focused.
  writeFileSync(join(folder, "src", "a.txt"), "agent\n");
  await expect(editor).toHaveText("agent");

  // Unsaved text stays, and the conflict asks which one wins.
  await app.page.keyboard.press("ControlOrMeta+End");
  await app.page.keyboard.type("draft");
  writeFileSync(join(folder, "src", "a.txt"), "agent again\n");
  await expect(files.getByRole("alert")).toBeVisible();
  await expect(editor).toHaveText("agentdraft");
  await files.getByRole("button", { name: "Keep mine" }).click();
  await expect.poll(() => readShared(join(folder, "src", "a.txt")).toString()).toBe("agent\ndraft");

  const path = join(folder, "src", "a.txt");
  const beforeDeletion = await editor.elementHandle();
  await editor.click();
  await app.page.keyboard.press("ControlOrMeta+End");
  await app.page.keyboard.type(" kept");
  unlinkSync(path);
  const conflict = files.getByRole("alert");
  await expect(conflict).toContainText("deleted on disk");
  // Exercise an autosave/blur while the conflict is open.
  await conflict.getByRole("button", { name: "Restore my version" }).focus();
  await expect(editor).toContainText("draft kept");
  expect(await beforeDeletion.evaluate((element) => element.isConnected)).toBe(true);
  expect(existsSync(path)).toBe(false);
  await conflict.getByRole("button", { name: "Restore my version" }).click();
  await expect.poll(() => (existsSync(path) ? readShared(path).toString() : null)).toBe("agent\ndraft kept");
  unlinkSync(path);
  await expect(conflict).toContainText("deleted on disk");
  await conflict.getByRole("button", { name: "Discard and close" }).click();
  await expect(files.locator(".cm-content")).toHaveCount(0);
  expect(existsSync(path)).toBe(false);
  writeFileSync(join(folder, "new.txt"), "added by the agent");
  await expect(files.getByRole("treeitem", { name: /new\.txt/ })).toHaveText(/new\.txt\s*U/);
  writeFileSync(
    join(folder, "diagram.svg"),
    '<svg xmlns="http://www.w3.org/2000/svg" width="13" height="9"><rect width="13" height="9"/></svg>',
  );
  await files.getByRole("treeitem", { name: /diagram\.svg/ }).click();
  const image = files.getByRole("img", { name: "diagram.svg" });
  await expect.poll(() => image.evaluate((img) => (img as HTMLImageElement).naturalWidth)).toBe(13);
  await files.getByRole("button", { name: "Back to the files" }).click();
  rmSync(folder, { recursive: true });
  await expect(files).toContainText("Cannot read");
  await expect(files.getByRole("treeitem")).toHaveCount(0);
  mkdirSync(folder);
  writeFileSync(join(folder, "restored.txt"), "restored");
  await files.getByRole("button", { name: "Refresh workspace files" }).click();
  await expect(files.getByRole("treeitem", { name: /restored\.txt/ })).toBeVisible();
  writeFileSync(join(folder, "watched.txt"), "new root");
  await expect(files.getByRole("treeitem", { name: /watched\.txt/ })).toBeVisible();
  await app.quit();
});

test("cmd-q while an agent works holds under an overlay, and a release keeps the app", async ({ launch }) => {
  const home = newHome();
  const app = await launch(home);
  const info = (await invoke(app.page, "launch")) as { fake_agent: string[] };
  const id = await invoke(app.page, "start_session", { command: info.fake_agent, cwd: process.cwd() });
  // The fake agent holds a prompt of "hold" until it is cancelled.
  const turn = invoke(app.page, "send_prompt", { id, text: "hold", attachments: [] }).catch(
    (error: Error) => error.message,
  );
  await expect.poll(() => invoke(app.page, "working")).toBe(true);

  const mod = process.platform === "darwin" ? "Meta" : "Control";
  await app.page.keyboard.down(mod);
  await app.page.keyboard.down("q");
  await expect(app.page.getByRole("alertdialog", { name: "Quitting" })).toBeVisible();
  await app.page.keyboard.up("q");
  await app.page.keyboard.up(mod);
  await expect(app.page.getByRole("alertdialog", { name: "Quitting" })).toHaveCount(0);
  expect(await invoke(app.page, "working"), `the turn ended: ${await Promise.race([turn, "still running"])}`).toBe(
    true,
  );
  expect(await app.quit()).toBe(0);
});

test("WIN-56: discard a missing lane and dead terminal without losing a sibling across migration and restart", async ({
  launch,
}) => {
  const home = newHome();
  const cwd = windowRepo(home);
  const dock = structuredClone(oldLayout.dock);
  dock.center.children[1] = tabs(0, [
    panel("Lane", { session: "missing" }),
    panel("Terminal", { terminal: "missing-shell-1" }),
    panel("Lane", { session: "second" }),
  ]);
  seedIndex(home, [session(cwd, "first", "First", 2), session(cwd, "second", "Second", 1), { kind: "layout", dock }]);
  for (const pass of [1, 2]) {
    const app = await launch(home);
    const page = app.page;
    await expect(page.locator('[data-tab="lane:second"]')).toHaveText("Second");
    await expect(page.locator('[data-tab="lane:missing"],[data-tab^="terminal:"]')).toHaveCount(0);
    await expect(page.locator('[data-tab="chat"]')).toHaveCount(1);
    expect(await inDock(page, "lane:second")).toBeNull();
    expect(await inDock(page, "files")).toBe("right");
    if (pass === 1) {
      await page.locator('[data-tab="files"]').click();
      // app.quit() exits the native process directly, bypassing the keyboard save handler.
      await expect
        .poll(() => lastLayout(home))
        .toMatchObject({
          version: 2,
          layout: { right: { node: { active: 1 } } },
        });
    }
    await expect(page.locator('[data-tab="files"]')).toHaveAttribute("aria-selected", "true");
    expect(await app.quit()).toBe(0);
    const saved = lastLayout(home);
    expect(saved?.version).toBe(2);
    expect(JSON.stringify(saved?.layout)).not.toContain("missing");
    expect(JSON.stringify(saved?.layout)).toContain('"second"');
  }
});

test("WIN-59: closing the window immediately after an edit retains the draft", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(windowRepo(home), "first", "First", 1)]);
  const app = await launch(home);
  const message = (page: Page) => page.getByTestId("chat").getByRole("textbox", { name: "Message", exact: true });
  await enableThreadWindows(app.page);
  await message(app.page).fill("before");
  await app.page.locator('[data-tab="chat"]').click({ button: "right" });
  await app.page.getByRole("menuitem", { name: "Pop out" }).click();
  const id = await poppedTab(app.port, "chat", 2);
  await withPopup(app.port, id, async (popup) => {
    await expect(message(popup)).toHaveValue("before");
    // Hold the autosave until destruction without pausing IPC timers in the main window.
    await popup.evaluate(() => {
      const schedule = window.setTimeout.bind(window);
      window.setTimeout = ((fn: TimerHandler, delay?: number, ...args: unknown[]) =>
        schedule(fn, delay === 120 ? 60000 : delay, ...args)) as typeof window.setTimeout;
    });
    await message(popup).fill("after");
  });
  await expect(message(app.page)).toHaveValue("after");
  await app.quit();
});

test("WIN-46, WIN-52: mod+w stays in a terminal and disabling confirmation lets its menu close it directly", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "Uses /bin/sh");
  const home = newHome();
  seedIndex(home, [{ id: "t", title: "T", cwd: home, updated: 1, command: [] }]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  const { page } = app;
  await expect(page.locator("header.window-titlebar h2")).toHaveText("T");
  await page.evaluate(() => {
    const key = "agent.settings.device.v1";
    localStorage.setItem(key, JSON.stringify({ version: 1, confirmTerminalClose: false }));
    window.dispatchEvent(new StorageEvent("storage", { key }));
  });
  await page.getByRole("button", { name: "New terminal" }).click();
  await page.locator("[data-terminal]").click();
  await page.keyboard.type("echo ready > ready.txt\n");
  await expect.poll(() => existsSync(join(home, "ready.txt"))).toBe(true);
  await page.keyboard.press("ControlOrMeta+w");
  await page.keyboard.type("echo stayed > stayed.txt\n");
  await expect.poll(() => existsSync(join(home, "stayed.txt"))).toBe(true);
  const tab = page.locator('[data-tab^="terminal:"]');
  await tab.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Close", exact: true }).click();
  await expect(tab).toHaveCount(0);
  await expect(page.getByRole("dialog", { name: "Close this terminal?" })).toHaveCount(0);
  await app.quit();
});

test("WIN-59 returning a chat keeps its terminal process and working directory", async ({ launch }) => {
  test.skip(process.platform === "win32", "The terminal prints its POSIX process ID.");
  const home = newHome();
  const cwd = windowRepo(home);
  seedIndex(home, [session(cwd, "first", "First", 1)]);
  const app = await launch(home, { SHELL: "/bin/sh" });
  const { page } = app;
  await enableThreadWindows(page);
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "first");
  await page.getByRole("button", { name: "New terminal" }).click();
  const record = async (name: string) => {
    const file = join(cwd, name);
    await page.locator("[data-terminal]").click();
    await page.keyboard.type(`echo $$ > ${name}\n`);
    const value = () => (existsSync(file) ? readFileSync(file, "utf8").trim() : "");
    await expect.poll(value).toMatch(/^\d+$/);
    return value();
  };
  const pid = await record("before.pid");
  await page.locator('[data-tab="chat"]').click({ button: "right" });
  await page.getByRole("menuitem", { name: "Pop out" }).click();
  const id = await poppedTab(app.port, "chat", 2);
  await withPopup(
    app.port,
    id,
    async (popup) => {
      await expect(popup.getByTestId("chat")).toHaveAttribute("data-thread", "first");
      expect(await record("during.pid")).toBe(pid);
      await popup.getByRole("button", { name: "Return to main window", exact: true }).click();
    },
    false,
  );
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "first");
  expect(await record("after.pid")).toBe(pid);
  await app.quit();
});

test("WIN-56: a 0.1.138 layout's center and all three docks survive a change of active tab and a restart", async ({
  launch,
}) => {
  const home = newHome();
  const cwd = windowRepo(home);
  const dock = {
    ...oldLayout.dock,
    left_dock: { panel: tabs(0, [panel("Files")]), placement: "Left", size: 180, open: true },
    right_dock: { panel: tabs(0, [panel("Diff")]), placement: "Right", size: 300, open: true },
    bottom_dock: {
      panel: tabs(0, [panel("Overview"), panel("Lane", { session: "third" })]),
      placement: "Bottom",
      size: 240,
      open: true,
    },
  };
  seedIndex(home, [
    session(cwd, "first", "First", 3),
    session(cwd, "second", "Second", 2),
    session(cwd, "third", "Third", 1),
    { kind: "layout", dock },
  ]);
  for (const pass of [1, 2]) {
    const { page, quit } = await launch(home);
    const lane = page.locator('[data-tab="lane:third"]');
    await expect(lane).toBeVisible();
    expect(await inDock(page, "lane:second")).toBeNull();
    expect(await inDock(page, "files")).toBe("left");
    expect(await inDock(page, "diff")).toBe("right");
    expect(await inDock(page, "overview")).toBe("bottom");
    expect(await inDock(page, "lane:third")).toBe("bottom");
    if (pass === 1) await lane.click();
    await expect(lane).toHaveAttribute("aria-selected", "true");
    await expect
      .poll(() => lastLayout(home))
      .toMatchObject({
        version: 2,
        layout: { bottom: { node: { active: 1 } }, left: { open: true }, right: { open: true } },
      });
    await quit();
  }
});

function laneStore(grouped = false) {
  const home = newHome();
  const cwd = windowRepo(home);
  const rows = ["first", "second", "third"].map((id, i) => ({
    ...session(cwd, id, id.toUpperCase(), 3 - i),
    command: [process.env.ADE_APP!, "--fake-agent"],
  }));
  const dock = structuredClone(oldLayout.dock);
  dock.right_dock.open = false;
  if (grouped)
    dock.center.children[1] = tabs(0, [panel("Lane", { session: "second" }), panel("Lane", { session: "third" })]);
  else dock.center.children.pop();
  seedIndex(home, [...rows, { kind: "layout", dock }]);
  for (const { id } of rows)
    seedSession(home, id, [{ seq: 0, at: 1, event: { type: "user", text: "Stored " + id, attachments: [] } }]);
  return home;
}

const laneMessage = (page: Page, id: string) =>
  page.getByTestId(id === "first" ? "chat" : "lane-" + id).getByRole("textbox", { name: "Message", exact: true });

test("WIN-62/63/64: sidebar opens one lane, refocuses either composer and keeps the draft after restart and close", async ({
  launch,
}) => {
  const home = laneStore();
  const app = await launch(home);
  const { page } = app;
  const first = laneMessage(page, "first");
  const second = laneMessage(page, "second");
  await first.fill("main draft");
  await page.locator('[data-session="second"]').click({ button: "right" });
  await page.getByRole("menuitem", { name: "Open in new lane" }).click();
  await expect(page.getByTestId("lane-second")).toContainText("Stored second");
  await expect(page.getByTestId("chat")).toContainText("Stored first");
  await expect(page.locator('[data-tab="lane:second"]')).toHaveText("SECOND");
  await expect(page.getByRole("button", { name: "Thread actions for FIRST" })).toBeVisible();
  const chat = (await page.getByTestId("chat").boundingBox())!;
  expect((await page.getByTestId("lane-second").boundingBox())!.x).toBeGreaterThanOrEqual(chat.x + chat.width - 1);
  await second.fill("own draft");
  for (const id of ["first", "second"]) {
    await page.locator('[data-session="' + id + '"]').press("ControlOrMeta+Enter");
    await expect(laneMessage(page, id)).toBeFocused();
    await expect(page.locator('[data-tab^="lane:"]')).toHaveCount(1);
  }
  await expect(first).toHaveValue("main draft");
  await expect.poll(() => readIndex(home).findLast((item) => item.id === "second")?.draft).toBe("own draft");
  // The fixture quits via IPC, bypassing the keyboard shortcut's layout flush.
  await expect
    .poll(() => lastLayout(home))
    .toMatchObject({
      version: 2,
      layout: {
        center: {
          children: expect.arrayContaining([expect.objectContaining({ tabs: [{ kind: "lane", session: "second" }] })]),
        },
      },
    });
  await app.quit();
  const next = await launch(home);
  await expect(laneMessage(next.page, "second")).toHaveValue("own draft");
  const lane = laneMessage(next.page, "second");
  await lane.fill("last edit");
  await lane.press("ControlOrMeta+w");
  await expect(next.page.getByTestId("lane-second")).toHaveCount(0);
  await next.page.locator('[data-session="second"]').click();
  await expect(next.page.getByTestId("chat")).toHaveAttribute("data-thread", "second");
  await expect(next.page.getByTestId("chat").getByRole("textbox", { name: "Message", exact: true })).toHaveValue(
    "last edit",
  );
  await next.quit();
});

test("WIN-66: a lane can copy its ID, close peers and close itself without stopping a running turn", async ({
  launch,
}) => {
  const home = laneStore(true);
  const app = await launch(home);
  const { page } = app;
  const copied = await memoryClipboard(page);
  const tab = page.locator('[data-tab="lane:second"]');
  await page.getByRole("button", { name: "New tab", exact: true }).click();
  for (const name of ["New session", "New terminal", "Files", "Browser"])
    await expect(page.getByRole("menuitem", { name, exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await tab.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Copy session ID" }).click();
  await expect.poll(copied).toEqual(["second"]);
  await expect(page.getByRole("menuitem", { name: "Copy session ID" })).toHaveCount(0);
  await tab.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Close others" }).click();
  await expect(page.locator('[data-tab="lane:third"]')).toHaveCount(0);
  const message = laneMessage(page, "second");
  await message.fill("hold");
  await message.press("Enter");
  await expect(page.getByTestId("lane-second").getByRole("button", { name: "Stop", exact: true })).toBeVisible();
  await message.press("ControlOrMeta+w");
  await expect(tab).toHaveCount(0);
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "first");
  await page.keyboard.press("ControlOrMeta+Shift+t");
  await page.getByTestId("lane-second").getByRole("button", { name: "Stop", exact: true }).click();
  await expect(page.getByTestId("lane-second").getByRole("button", { name: "Send message" })).toBeVisible();
  await app.quit();
});

test("WIN-65: send next and send new use the lane, leaving the main conversation in place", async ({ launch }) => {
  const home = laneStore();
  const { page, quit } = await launch(home);
  await page.locator('[data-session="second"]').press("ControlOrMeta+Enter");
  for (const [id, key] of [
    ["second", "ControlOrMeta+Enter"],
    ["third", "ControlOrMeta+Alt+Enter"],
  ] as const) {
    const field = laneMessage(page, id);
    await field.fill("Work on " + id);
    await field.press(key);
    await expect(field).toHaveCount(0);
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "first");
    await expect(page.locator('[data-tab^="lane:"]')).toHaveCount(1);
    await expect
      .poll(() => readSession(home, id).some((entry) => JSON.stringify(entry).includes("Work on " + id)))
      .toBe(true);
  }
  const fresh = page.locator('[data-testid^="lane-"]');
  await expect(fresh).toBeVisible();
  expect(["first", "second", "third"]).not.toContain(await fresh.getAttribute("data-thread"));
  await quit();
});

test("WIN-62: Review follows the focused lane and chat without replacing either thread", async ({ launch }) => {
  const home = newHome();
  const cwd = windowRepo(home);
  const rows = ["first", "second"].map((id, i) => {
    const dir = join(cwd, id);
    mkdirSync(dir);
    const git = (...args: string[]) =>
      execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...args], { cwd: dir });
    git("init", "-q", "-b", "main");
    const file = join(dir, id + ".txt");
    writeFileSync(file, "initial\n");
    git("add", ".");
    git("commit", "-qm", "base");
    writeFileSync(file, "modified\n");
    return { ...session(dir, id, id, 2 - i), command: [process.env.ADE_APP!, "--fake-agent"] };
  });
  seedIndex(home, [...rows, oldLayout]);
  const { page, quit } = await launch(home);
  for (const id of ["second", "first"]) {
    await laneMessage(page, id).focus();
    const headers = page.getByTestId("diff").locator("[data-slot=diff-review-file-header]");
    await expect(headers).toHaveText([new RegExp(id + "\\.txt")]);
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "first");
    await expect(page.getByTestId("lane-second")).toBeVisible();
  }
  await quit();
});

test("WIN-65: a pristine lane draft goes into the new worktree while chat stays put", async ({ launch }) => {
  const home = newHome();
  const cwd = windowRepo(home);
  execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", "commit", "--allow-empty", "-qm", "initial"], {
    cwd,
  });
  const dock = structuredClone(oldLayout.dock);
  dock.right_dock.open = false;
  seedIndex(home, [
    ...["first", "second"].map((id, i) => ({
      ...session(cwd, id, id, 2 - i),
      command: [process.env.ADE_APP!, "--fake-agent"],
    })),
    { kind: "layout", dock },
  ]);
  const { page, quit } = await launch(home);
  const lane = page.getByTestId("lane-second");
  await laneMessage(page, "second").fill("lane work");
  await lane.getByRole("button", { name: /^Choose workspace, / }).click();
  const dialog = page.getByRole("dialog", { name: "New session workspace" });
  await dialog.getByRole("radio", { name: "New worktree", exact: true }).click();
  await dialog.getByRole("button", { name: "Create session", exact: true }).click();
  await expect(lane).toHaveCount(0);
  const next = page.locator('[data-testid^="lane-"]');
  await expect(next).toBeVisible();
  const id = (await next.getAttribute("data-thread"))!;
  const record = () => readIndex(home).findLast((row) => row.id === id && row.kind === undefined);
  await expect.poll(() => record()?.setup_status).toBe("ready");
  const dir = String(record()?.cwd);
  expect(dir).not.toBe(cwd);
  expect(existsSync(join(dir, ".git"))).toBe(true);
  await expect(laneMessage(page, id)).toHaveValue("lane work");
  await laneMessage(page, id).press("Enter");
  await expect
    .poll(() => readSession(home, id).some((entry) => JSON.stringify(entry).includes("lane work")))
    .toBe(true);
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "first");
  await quit();
});

test("WIN-65: settings from another window reach the open lane thread and composer", async ({ launch }) => {
  const { page, quit } = await launch(laneStore(true));
  const lane = page.getByTestId("lane-second");
  const user = lane.getByText("Stored second", { exact: true });
  const field = laneMessage(page, "second");
  await field.fill("unsent");
  const size = () => user.evaluate((el) => parseFloat(getComputedStyle(el).fontSize));
  const initial = await size();
  const pick = lane.getByRole("button", { name: /^Choose workspace, / });
  await expect(pick).toBeVisible();
  await page.evaluate(() => {
    const key = "agent.appearance.v1";
    localStorage.setItem(
      key,
      JSON.stringify({
        version: 1,
        settings: { fontSizeInterface: 19, persistComposerContextStrip: false },
        themes: [],
      }),
    );
    window.dispatchEvent(new StorageEvent("storage", { key }));
  });
  await expect.poll(size).toBeGreaterThan(initial);
  await expect(pick).toBeHidden();
  await expect(field).toHaveValue("unsent");
  await quit();
});

test("WIN-66: the lane plus menu opens a terminal owned by that lane", async ({ launch }) => {
  const { page, quit } = await launch(laneStore(true));
  await page.getByRole("button", { name: "New tab", exact: true }).click();
  await page.getByRole("menuitem", { name: "New terminal", exact: true }).click();
  await expect(page.locator('[data-tab^="terminal:second-"]')).toBeVisible();
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "first");
  await quit();
});

test("WIN-58: a thread popup has independent details and review panes, and its own terminal comes home", async ({
  launch,
}) => {
  const home = newHome();
  const cwd = windowRepo(home);
  seedIndex(home, [session(cwd, "first", "First", 1)]);
  const app = await launch(home, process.platform === "win32" ? {} : { SHELL: "/bin/sh" });
  const { page } = app;
  const row = page.locator('[data-session="first"]');
  await enableThreadWindows(page);
  await row.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Pop out into window" }).click();
  const target = await poppedTab(app.port, "chat", 2);
  const record = async (window: Page, name: string) => {
    await window.locator("[data-terminal]").click();
    await window.keyboard.type("echo $$ > " + name + "\n");
    const file = join(cwd, name);
    const value = () => (existsSync(file) ? readFileSync(file, "utf8").trim() : "");
    await expect.poll(value).toMatch(/^\d+$/);
    return value();
  };
  let pid: string | undefined;
  await withPopup(
    app.port,
    target,
    async (popup) => {
      await expect(popup.getByTestId("chat")).toHaveAttribute("data-thread", "first");
      await popup.getByRole("button", { name: "Toggle thread details panel" }).click();
      await expect(popup.getByRole("region", { name: "Thread details" })).toBeVisible();
      await popup.keyboard.press("Escape");
      await expect(popup.getByRole("region", { name: "Thread details" })).toHaveCount(0);
      await popup.getByRole("button", { name: "Toggle right panel" }).click();
      const panel = popup.getByRole("complementary", { name: "Workspace panel" });
      await expect(panel.getByTestId("diff")).toBeVisible();
      await panel.getByRole("button", { name: "Files", exact: true }).click();
      await expect(panel.getByTestId("files")).toBeVisible();
      await panel.getByRole("button", { name: "Overview", exact: true }).click();
      await expect(panel.getByTestId("overview")).toContainText("First");
      await popup.getByRole("button", { name: "Toggle right panel" }).click();
      await popup.getByRole("button", { name: "Toggle terminal" }).click();
      await expect(popup.locator("[data-terminal] textarea")).toBeFocused();
      if (process.platform !== "win32") pid = await record(popup, "popup-shell.pid");
      await popup.keyboard.press("ControlOrMeta+j");
      await expect(popup.locator("[data-terminal]")).toBeHidden();
      await popup.keyboard.press("ControlOrMeta+j");
      await expect(popup.locator("[data-terminal] textarea")).toBeFocused();
      if (pid) expect(await record(popup, "restored-shell.pid")).toBe(pid);
      await expect(page.locator("[data-terminal]")).toHaveCount(0);
      await popup.getByRole("button", { name: "Return to main window", exact: true }).click();
    },
    false,
  );
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "first");
  await expect(page.locator("[data-terminal]")).toBeVisible();
  if (pid) expect(await record(page, "returned-shell.pid")).toBe(pid);
  await app.quit();
});

test("BAR-63 the chat tab and a second lane preview their own replies", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "first", "First", 2), session(home, "second", "Second", 1), oldLayout]);
  for (const id of ["first", "second"]) {
    seedSession(home, id, [{ seq: 1, at: 1, event: { type: "agent_text", text: "Reply in " + id } }]);
  }
  const app = await launch(home);
  const { page } = app;
  for (const [tab, id] of [
    ["chat", "first"],
    ["lane:second", "second"],
  ]) {
    const title = page.locator(`[data-tab="${tab}"] span.truncate`);
    await expect(title).toBeVisible();
    await title.hover();
    await expect(page.locator(`[data-card="${id}"]`)).toContainText("Reply in " + id);
    await page.mouse.move(1, 1);
    await expect(page.locator("[data-card]")).toHaveCount(0);
  }
  await app.quit();
});
