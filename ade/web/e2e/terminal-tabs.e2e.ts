import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, poppedTab, seedIndex, test, withPopup, type Launch } from "./app";

async function open(launch: Launch) {
  const home = newHome();
  const cwd = join(home, "work");
  mkdirSync(cwd);
  seedIndex(home, [
    { id: "first", title: "First", cwd, updated: 2, command: [] },
    { id: "second", title: "Second", cwd: home, updated: 1, command: [] },
  ]);
  const app = await launch(home, { SHELL: "/bin/sh" }, { inheritEnv: false });
  const { page } = app;
  const chat = page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "first");
  await page.keyboard.press("ControlOrMeta+j");
  const tabs = page.locator('[data-tab^="terminal:"]');
  const shells = page.locator("[data-terminal]:visible");
  await expect(shells.locator(".xterm-helper-textarea")).toBeFocused();
  return { app, page, cwd, tabs, shells, chat };
}

test("TERM-03: terminal shortcuts wrap in the drawer and keep the active thread", async ({ launch }) => {
  const { app, page, tabs, shells, chat } = await open(launch);
  await page.keyboard.press("ControlOrMeta+n");
  await expect(tabs).toHaveCount(2);
  const modifier = process.platform === "darwin" ? "Meta+Shift+" : "Control+Alt+";
  const active = async (index: number) => {
    await expect(tabs.nth(index)).toHaveAttribute("data-active-tab", "true");
    const id = (await tabs.nth(index).getAttribute("data-tab"))!.slice("terminal:".length);
    await expect(shells).toHaveAttribute("data-terminal", id);
    await expect(shells.locator(".xterm-helper-textarea")).toBeFocused();
    await expect(chat).toHaveAttribute("data-thread", "first");
  };
  await active(1);
  await page.keyboard.press(modifier + "BracketRight");
  await active(0);
  await page.keyboard.press(modifier + "BracketLeft");
  await active(1);
  expect(await app.quit()).toBe(0);
});

test("TERM-02: split both ways, copy the terminal ID, split off a tab and confirm Close others", async ({ launch }) => {
  const { app, page, tabs, shells, cwd } = await open(launch);
  const typeMarker = async (name: string) => {
    await expect(page.locator("[data-terminal] .xterm-helper-textarea:focus")).toHaveCount(1);
    await page.keyboard.type("echo " + name + ">" + name + ".txt\n");
    const path = join(cwd, name + ".txt");
    await expect.poll(() => existsSync(path) && readFileSync(path, "utf8").trim()).toBe(name);
  };
  await typeMarker("first");
  await page.keyboard.press("ControlOrMeta+d");
  await expect(shells).toHaveCount(2);
  await typeMarker("right");
  await page.keyboard.press("ControlOrMeta+Shift+d");
  await expect(shells).toHaveCount(3);
  await typeMarker("below");
  const boxes = await tabs.evaluateAll((nodes) => nodes.map((node) => node.getBoundingClientRect().toJSON()));
  expect(boxes[1].x).toBeGreaterThan(boxes[0].x);
  expect(boxes[2].y).toBeGreaterThan(boxes[1].y);
  const last = tabs.last();
  const action = async (name: string) => {
    // A shell on Windows titles its tab with its path, too long for the strip. Scrolling closes a menu, so scroll first.
    await last.scrollIntoViewIfNeeded();
    await last.click({ button: "right" });
    await page.getByRole("menuitem", { name, exact: true }).click();
  };
  const id = (await last.getAttribute("data-tab"))!.slice("terminal:".length);
  await action("Copy terminal ID");
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe(id);
  await page.locator('[data-terminal="' + id + '"]').click();
  await page.keyboard.press("ControlOrMeta+n");
  await expect(tabs).toHaveCount(4);
  await typeMarker("sibling");
  await action("Close others");
  const dialog = page.getByRole("dialog", { name: "Close this terminal?" });
  await dialog.getByRole("button", { name: "Keep open" }).click();
  await expect(tabs).toHaveCount(4);
  await action("Close others");
  await dialog.getByRole("button", { name: "Close terminal" }).click();
  await expect(tabs).toHaveCount(3);
  await expect(page.locator('[data-tab="terminal:' + id + '"]')).toHaveCount(0);
  await shells.last().click();
  await page.keyboard.press("ControlOrMeta+n");
  await expect(tabs).toHaveCount(4);
  await action("Split right");
  await expect(shells).toHaveCount(4);
  expect(await app.quit()).toBe(0);
});

test("TERM-05: navigate retained output, select and copy it, then send Tab and BackTab to the PTY", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "Uses POSIX stty, od and dd");
  const { app, page, cwd, shells } = await open(launch);
  const mac = process.platform === "darwin";
  const modifier = mac ? "Meta+" : "Control+Shift+";
  await page.keyboard.type("i=1; while [ $i -le 250 ]; do echo sample-$i; i=$((i+1)); done\n");
  const slider = shells.locator(".xterm-scrollable-element > .xterm-vertical > .xterm-slider");
  const position = () => slider.evaluate((node) => (node as HTMLElement).offsetTop);
  await expect.poll(position).toBeGreaterThan(10);
  await page.keyboard.press("ControlOrMeta+Shift+Home");
  await expect.poll(position).toBe(0);
  await page.keyboard.press("Shift+PageDown");
  await expect.poll(position).toBeGreaterThan(0);
  await page.keyboard.press("Shift+PageUp");
  await expect.poll(position).toBe(0);
  await page.keyboard.press("ControlOrMeta+Shift+End");
  await expect.poll(position).toBeGreaterThan(10);
  await page.keyboard.press(modifier + "a");
  await page.keyboard.press(modifier + "c");
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toContain("sample-250");
  await shells.click();
  await page.keyboard.type(
    "stty raw -echo; touch ready; dd bs=1 count=4 2>/dev/null | od -An -tx1 > keys; stty sane\n",
  );
  await expect.poll(() => existsSync(join(cwd, "ready"))).toBe(true);
  await page.keyboard.press("Tab");
  await page.keyboard.press("Shift+Tab");
  const path = join(cwd, "keys");
  await expect
    .poll(() => existsSync(path) && readFileSync(path, "utf8").trim().split(/\s+/))
    .toEqual(["09", "1b", "5b", "5a"]);
  expect(await app.quit()).toBe(0);
});

test("TERM-05: Option on macOS and Shift elsewhere select text over a program that takes the mouse", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "Uses a POSIX shell");
  const { app, page, shells } = await open(launch);
  const mac = process.platform === "darwin";
  await page.evaluate(() => navigator.clipboard.writeText("nothing"));
  await page.keyboard.type("clear; printf 'select-%s\\033[?1000h\\033[?1006h' me; cat\n");
  await expect(shells.locator(".xterm.enable-mouse-events")).toHaveCount(1);
  const screen = (await shells.locator(".xterm-screen").boundingBox())!;
  await page.keyboard.down(mac ? "Alt" : "Shift");
  // From the right: the sidebar's resize handle covers the start of the first column.
  await page.mouse.move(screen.x + screen.width / 2, screen.y + 8);
  await page.mouse.down();
  await page.mouse.move(screen.x + 1, screen.y + 8, { steps: 5 });
  await page.mouse.up();
  await page.keyboard.up(mac ? "Alt" : "Shift");
  await page.keyboard.press((mac ? "Meta+" : "Control+Shift+") + "c");
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe("select-me");
  expect(await app.quit()).toBe(0);
});

test("TERM-07: shell override accepts a spaced path and preserves the user's fish flags", async ({ launch }) => {
  test.skip(process.platform === "win32", "Uses a POSIX shell script");
  const home = newHome();
  const script = join(home, "test shell");
  writeFileSync(script, '#!/bin/sh\nprintf "%s" "$fish_features" > flags\nexec /bin/sh\n', { mode: 0o700 });
  seedIndex(home, [{ id: "shell", title: "Test shell", cwd: home, updated: 1, command: [] }]);
  const app = await launch(
    home,
    { SHELL: "/bin/sh", T3CODE_TERMINAL_SHELL: "  " + script + "  ", fish_features: "qmark-noglob" },
    { inheritEnv: false },
  );
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "shell");
  await app.page.keyboard.press("ControlOrMeta+j");
  const path = join(home, "flags");
  await expect.poll(() => existsSync(path) && readFileSync(path, "utf8")).toBe("qmark-noglob,no-query-term");
  expect(await app.quit()).toBe(0);
});

test("TERM-06: terminal selection is added only to the owner's draft and can be removed intact", async ({ launch }) => {
  const { app, page, shells, chat, cwd } = await open(launch);
  const field = chat.getByRole("textbox", { name: "Message" });
  await field.fill("Explain this");
  const menu = async () => {
    await expect(page.getByRole("menuitem", { name: "Add to chat" })).toHaveCount(0);
    await shells.locator(".xterm-screen").click({ button: "right" });
    await expect(page.getByRole("menuitem", { name: "Add to chat" })).toBeVisible();
  };
  const action = (name: string) => page.getByRole("menuitem", { name, exact: true }).click();
  await menu();
  await expect(page.getByRole("menuitem", { name: "Add to chat" })).toBeDisabled();
  await page.evaluate(() => navigator.clipboard.writeText("echo selected-text>marker.txt"));
  await action("Paste");
  await shells.click();
  await page.keyboard.press("Enter");
  await expect.poll(() => existsSync(join(cwd, "marker.txt"))).toBe(true);
  await menu();
  await action("Scroll to bottom");
  await page.locator('[data-session="second"]').click();
  await expect(chat).toHaveAttribute("data-thread", "second");
  await field.fill("Other draft");
  await menu();
  await action("Select all");
  await menu();
  await page.evaluate(() => navigator.clipboard.writeText("before copy"));
  await action("Copy");
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toContain("selected-text");
  await menu();
  await action("Add to chat");
  await expect(chat).toHaveAttribute("data-thread", "first");
  const chip = chat.locator('[data-chip="terminal"]');
  await expect(chip).toContainText("Terminal output");
  await expect(field).toHaveValue(/^Explain this\n\n> Terminal output .*selected-text/su);
  await chip.getByRole("button", { name: /Remove Terminal output/ }).click();
  await expect(chip).toHaveCount(0);
  await expect(field).toHaveValue("Explain this");
  await page.locator('[data-session="second"]').click();
  await expect(chat).toHaveAttribute("data-thread", "second");
  await expect(field).toHaveValue("Other draft");
  await expect(chip).toHaveCount(0);
  expect(await app.quit()).toBe(0);
});

test("TERM-09: ordinary output leaves the title alone until the shell sends a new title", async ({ launch }) => {
  test.skip(process.platform === "win32", "Uses a POSIX login shell");
  const { app, page, tabs } = await open(launch);
  await page.keyboard.type("printf '\\033]2;baseline\\a'\n");
  await expect(tabs).toHaveText("baseline");
  const probe = await tabs.evaluateHandle((tab) => {
    const changes: string[] = [];
    const observer = new MutationObserver(() => changes.push(tab.textContent ?? ""));
    observer.observe(tab, { subtree: true, childList: true, characterData: true });
    return { observer, changes };
  });
  // An OSC 52 marks the end of the output after xterm has parsed the previous characters.
  await page.keyboard.type(
    "i=1; while [ $i -le 200 ]; do echo $i; i=$((i+1)); done; printf '\\033]52;c;ZG9uZQ==\\a'\n",
  );
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe("done");
  expect(await probe.evaluate(({ changes }) => changes)).toEqual([]);
  await page.keyboard.type("printf '\\033]2;updated\\a'\n");
  await expect(tabs).toHaveText("updated");
  expect(await probe.evaluate(({ changes }) => changes)).toEqual(["updated"]);
  await probe.evaluate(({ observer }) => observer.disconnect());
  await probe.dispose();
  expect(await app.quit()).toBe(0);
});

test("TERM-08: OSC 7 updates the folder on hover and Ctrl+~ floats the same PTY", async ({ launch }) => {
  test.skip(process.platform === "win32", "Uses a POSIX login shell");
  const { app, page, tabs, cwd } = await open(launch);
  const title = tabs.locator("span[title]");
  await tabs.hover();
  await expect(title).toHaveAttribute("title", cwd);
  await page.keyboard.type("echo $$ > before; printf '\\033]7;%s\\a' 'file://localhost/dir%20name'\n");
  await tabs.hover();
  await expect(title).toHaveAttribute("title", "/dir name");
  await page.keyboard.type("printf '\\033]7;%s\\a\\033]2;checked\\a' 'file://localhost/%ZZ'\n");
  await expect(tabs).toHaveText("checked");
  await expect(title).toHaveAttribute("title", "/dir name");
  const pid = readFileSync(join(cwd, "before"), "utf8").trim();
  expect(pid).toMatch(/^\d+$/);
  await page.keyboard.press("Control+Shift+Backquote");
  const target = await poppedTab(app.port, "terminal", 2);
  await withPopup(app.port, target, async (popup) => {
    // It takes the focus once it takes keys. A click before that lands beside it.
    await expect(popup.locator("[data-terminal] .xterm-helper-textarea")).toBeFocused();
    await popup.keyboard.type("echo $$ > after\n");
    const file = join(cwd, "after");
    await expect.poll(() => existsSync(file) && readFileSync(file, "utf8").trim()).toBe(pid);
  });
  await expect(tabs).toHaveCount(1);
  await expect(title).toHaveAttribute("title", "/dir name");
  expect(await app.quit()).toBe(0);
});

test("TERM-08: agent.json offers default tabs in order and never runs an unreviewed command", async ({ launch }) => {
  const home = newHome();
  const cwd = join(home, "project");
  mkdirSync(cwd);
  seedIndex(home, [
    { id: "from", title: "Original", cwd, command: [process.env.ADE_APP!, "--fake-agent"], updated: 1 },
  ]);
  writeFileSync(
    join(cwd, "agent.json"),
    JSON.stringify({
      commands: ["test", "build", "dev"].map((name) => ({ name, command: "echo " + name + " > " + name + ".txt" })),
      tabs: ["dev", "dev", "build"],
    }),
  );
  const app = await launch(home);
  const { page } = app;
  const question = (name: string) => page.getByRole("dialog", { name: "Run " + name + "?" });
  await expect(question("dev")).toContainText("echo dev > dev.txt");
  const exists = (name: string) => existsSync(join(cwd, name + ".txt"));
  expect(exists("dev")).toBe(false);
  await question("dev").getByRole("button", { name: "Run in terminal" }).click();
  await expect.poll(() => exists("dev")).toBe(true);
  await question("build").getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.locator('[data-tab^="terminal:"]')).toHaveCount(1);
  expect(readFileSync(join(cwd, "dev.txt"), "utf8").trim()).toBe("dev");
  expect(exists("test")).toBe(false);
  expect(exists("build")).toBe(false);
  expect(await app.quit()).toBe(0);
});

test("TERM-01: reopening the drawer follows the worktree and background output cannot steal the active shell", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "Uses a POSIX login shell");
  const { app, page, cwd, shells, chat, tabs } = await open(launch);
  const first = await shells.getAttribute("data-terminal");
  const marker = (file: string) => existsSync(file) && readFileSync(file, "utf8").trim();
  await page.keyboard.type("echo $$ > before\n");
  const before = join(cwd, "before");
  await expect.poll(() => marker(before)).toMatch(/^\d+$/);
  await page.keyboard.press("ControlOrMeta+j");
  await expect(shells).toHaveCount(0);
  const switchTo = async (id: string) => {
    await page.locator('[data-session="' + id + '"]').click();
    await expect(chat).toHaveAttribute("data-thread", id);
  };
  await switchTo("second");
  await page.keyboard.press("ControlOrMeta+j");
  await expect(shells).toHaveAttribute("data-terminal", /^second-/);
  const second = await shells.getAttribute("data-terminal");
  await expect(shells.locator(".xterm-helper-textarea")).toBeFocused();
  await page.keyboard.type(
    "while [ ! -e work/wake ]; do sleep 0.1; done; printf '\\033]2;other-worktree\\a'; echo second>done\n",
  );
  await switchTo("first");
  await expect(shells).toHaveAttribute("data-terminal", first!);
  await shells.click();
  await page.keyboard.type("touch wake; echo $$ > after\n");
  await expect.poll(() => marker(join(cwd, "after"))).toBe(marker(before));
  await expect.poll(() => marker(join(cwd, "..", "done"))).toBe("second");
  await expect(tabs.last()).toHaveText("other-worktree");
  await expect(shells).toHaveAttribute("data-terminal", first!);
  await expect(shells.locator(".xterm-helper-textarea")).toBeFocused();
  await switchTo("second");
  await expect(shells).toHaveAttribute("data-terminal", second!);
  await page.keyboard.press("ControlOrMeta+j");
  await expect(shells).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+j");
  await expect(shells).toHaveAttribute("data-terminal", second!);
  await expect(shells.locator(".xterm-helper-textarea")).toBeFocused();
  await expect(tabs).toHaveCount(2);
  expect(await app.quit()).toBe(0);
});

test("TERM-01: right panel terminal tabs follow the selected worktree without replacing either shell", async ({
  launch,
}) => {
  const { app, page, tabs, chat, shells, cwd } = await open(launch);
  const target = page.locator("[data-dock=right] section[data-group]").first();
  if (!(await target.isVisible())) await page.getByRole("button", { name: "Right panel", exact: true }).click();
  await expect(target).toBeVisible();
  const move = async (owner: string) => {
    const tab = tabs.and(page.locator('[data-tab^="terminal:' + owner + '-"]'));
    await expect(tab).toBeVisible();
    const from = (await tab.boundingBox())!;
    const to = (await target.boundingBox())!;
    await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
    await page.mouse.down();
    await page.mouse.move(to.x + to.width / 2, to.y + to.height / 2, { steps: 10 });
    await page.mouse.up();
    await expect(target.locator('[data-tab^="terminal:' + owner + '-"]')).toHaveAttribute("data-active-tab", "true");
  };
  const pick = async (owner: string) => {
    await page.locator('[data-session="' + owner + '"]').click();
    await expect(chat).toHaveAttribute("data-thread", owner);
  };
  await move("first");
  await pick("second");
  await page.getByRole("button", { name: "New terminal", exact: true }).click();
  await move("second");
  for (const [owner, dir] of [
    ["first", cwd],
    ["second", join(cwd, "..")],
  ] as const) {
    await pick(owner);
    await expect(target.locator('[data-tab^="terminal:' + owner + '-"]')).toHaveAttribute("data-active-tab", "true");
    await expect(shells).toHaveAttribute("data-terminal", new RegExp("^" + owner + "-"));
    await shells.click();
    await page.keyboard.type("echo " + owner + ">owner.txt\n");
    const path = join(dir, "owner.txt");
    await expect.poll(() => existsSync(path) && readFileSync(path, "utf8").trim()).toBe(owner);
  }
  await expect(tabs).toHaveCount(2);
  expect(await app.quit()).toBe(0);
});

test("TERM-08: Ctrl+~ starts a floating terminal when the current folder has no shell", async ({ launch }) => {
  const home = newHome();
  const cwd = join(home, "work");
  mkdirSync(cwd);
  seedIndex(home, [{ id: "from", title: "From", cwd, updated: 1, command: [] }]);
  const app = await launch(home, { SHELL: "/bin/sh" }, { inheritEnv: false });
  const { page } = app;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "from");
  await expect(page.locator("[data-terminal]")).toHaveCount(0);
  await page.keyboard.press("Control+Shift+Backquote");
  const target = await poppedTab(app.port, "terminal", 2);
  await withPopup(app.port, target, async (popup) => {
    const shell = popup.locator("[data-terminal]");
    await expect(shell).toHaveAttribute("data-terminal", /^from-/);
    await shell.click();
    await popup.keyboard.type("echo floated>floating.txt\n");
    const file = join(cwd, "floating.txt");
    await expect.poll(() => existsSync(file) && readFileSync(file, "utf8").trim()).toBe("floated");
  });
  await expect(page.locator('[data-tab^="terminal:from-"]')).toHaveCount(1);
  expect(await app.quit()).toBe(0);
});

test("TERM-04: restoring hidden scrollback once preserves live output without repeating OSC 52", async ({ launch }) => {
  test.skip(process.platform === "win32", "Uses a POSIX login shell");
  const { app, page, shells, cwd, tabs } = await open(launch);
  await page.evaluate(() => {
    const schedule = window.setTimeout.bind(window);
    let remaining = 2;
    window.setTimeout = ((fn: TimerHandler, delay?: number, ...args: unknown[]) =>
      schedule(fn, delay === 600000 && remaining-- > 0 ? 150 : delay, ...args)) as typeof window.setTimeout;
  });
  // The system clipboard may still contain the OSC 52 value from a previous test.
  const marker = crypto.randomUUID();
  const encoded = Buffer.from(marker).toString("base64");
  await page.keyboard.type(
    "echo $$>before; i=1; while [ $i -le 5300 ]; do echo sample-$i; i=$((i+1)); done; printf 'unique-%s\\n\\033]52;c;" +
      encoded +
      "\\a' retained\n",
  );
  const clipboard = () => page.evaluate(() => navigator.clipboard.readText());
  await expect.poll(clipboard).toBe(marker);
  await page.evaluate(() => navigator.clipboard.writeText("untouched"));
  const hide = async () => {
    await page.keyboard.press("ControlOrMeta+j");
    await expect(shells).toHaveCount(0);
    await expect(page.locator("[data-terminal][hidden]")).toHaveCount(1);
    const sealed = await page.evaluate(async () => {
      const db = await new Promise<IDBDatabase>((resolve, reject) => {
        const request = indexedDB.open("ade-terminal-history");
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
      });
      try {
        const records = await new Promise<ArrayBuffer[]>((resolve, reject) => {
          const request = db.transaction("snapshots").objectStore("snapshots").getAll();
          request.onsuccess = () => resolve(request.result);
          request.onerror = () => reject(request.error);
        });
        return records.map((bytes) => ({
          size: bytes.byteLength,
          plaintext: new TextDecoder().decode(bytes).includes("unique-retained"),
        }));
      } finally {
        db.close();
      }
    });
    expect(sealed).toHaveLength(1);
    expect(sealed[0]!.size).toBeGreaterThan(5000);
    expect(sealed[0]!.size).toBeLessThanOrEqual(8 * 1024 * 1024);
    expect(sealed[0]!.plaintext).toBe(false);
  };
  const show = async () => {
    await page.keyboard.press("ControlOrMeta+j");
    await expect(shells.locator(".xterm-helper-textarea")).toBeFocused();
  };
  await hide();
  await show();
  expect(await clipboard()).toBe("untouched");
  await page.keyboard.type(
    "while [ ! -e trigger ]; do sleep 0.1; done; printf 'live-%s\\n\\033]2;resumed\\a' output; echo $$>after\n",
  );
  await hide();
  writeFileSync(join(cwd, "trigger"), "");
  await expect(page.locator("[data-terminal][hidden]")).toHaveCount(0);
  await show();
  await expect(tabs).toHaveText("resumed");
  expect(await clipboard()).toBe("untouched");
  const modifier = process.platform === "darwin" ? "Meta+" : "Control+Shift+";
  await page.keyboard.press(modifier + "a");
  await page.keyboard.press(modifier + "c");
  await expect.poll(clipboard).toContain("live-output");
  const text = await clipboard();
  expect(text.match(/unique-retained/g)).toHaveLength(1);
  expect(text.match(/live-output/g)).toHaveLength(1);
  expect(text.match(/sample-5300/g)).toHaveLength(1);
  expect(text).toMatch(/sample-500\r?\n/);
  expect(text).not.toMatch(/sample-1\r?\n/);
  expect(readFileSync(join(cwd, "after"), "utf8")).toBe(readFileSync(join(cwd, "before"), "utf8"));
  // The detached view must receive the restored cells once, without re-emitting historical output.
  await page.keyboard.press("Control+Shift+Backquote");
  const target = await poppedTab(app.port, "terminal", 2);
  await withPopup(app.port, target, async (popup) => {
    await expect(popup.locator("[data-terminal] .xterm-helper-textarea")).toBeFocused();
    await popup.keyboard.press(modifier + "f");
    const find = popup.getByRole("textbox", { name: "Find in terminal" });
    await find.fill("unique-retained");
    await expect(popup.getByRole("search")).toContainText("1 of 1");
    await find.press("Escape");
  });
  await expect(shells).toHaveCount(1);
  expect(await app.quit()).toBe(0);
});

test("TERM-04: denying persistent storage keeps the terminal history in memory", async ({ launch }) => {
  test.skip(process.platform === "win32", "Uses a POSIX login shell");
  const { app, page, shells, tabs } = await open(launch);
  const probe = await page.evaluateHandle(() => {
    let attempts = 0;
    const schedule = window.setTimeout.bind(window);
    window.setTimeout = ((fn: TimerHandler, delay?: number, ...args: unknown[]) =>
      schedule(fn, delay === 600000 && !attempts ? 100 : delay, ...args)) as typeof window.setTimeout;
    const original = indexedDB.open.bind(indexedDB);
    indexedDB.open = (name, version) => {
      if (name === "ade-terminal-history") {
        attempts++;
        throw new DOMException("Private mode", "SecurityError");
      }
      return original(name, version);
    };
    return () => attempts;
  });
  await page.keyboard.type("printf 'keep-%s\\n' sample; seq 1 200; printf '\\033]2;printed\\a'\n");
  await expect(tabs).toHaveText("printed");
  await page.keyboard.press("ControlOrMeta+j");
  await expect(shells).toHaveCount(0);
  await expect.poll(() => probe.evaluate((read) => read())).toBe(1);
  await probe.dispose();
  await page.keyboard.press("ControlOrMeta+j");
  await expect(shells.locator(".xterm-helper-textarea")).toBeFocused();
  await page.keyboard.press(process.platform === "darwin" ? "Meta+f" : "Control+Shift+f");
  await page.getByRole("textbox", { name: "Find in terminal" }).fill("keep-sample");
  await expect(page.getByRole("search")).toContainText("1 of 1");
  expect(await app.quit()).toBe(0);
});
