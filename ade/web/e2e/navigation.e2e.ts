import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { session, lastRecord, rowMenu } from "./sidebar-helpers";
import { expect, invoke, newHome, readIndex, seedIndex, seedSession, test, workspaceViewport } from "./app";

test("the sidebar header uses the sidebar theme without a decorative banner", async ({ launch }) => {
  const app = await launch(newHome());
  const header = app.page.locator(".sidebar-header");
  await expect(header.locator(".window-name")).toHaveText("Agent");
  await expect(header.getByRole("button", { name: "Go back" })).toBeVisible();
  await expect(header.getByRole("button", { name: "Go forward" })).toBeVisible();
  await expect(header.locator(".night-sky, :scope > svg")).toHaveCount(0);
  const sidebar = app.page.getByRole("complementary", { name: "Sessions" });
  for (const colorScheme of ["dark", "light"] as const) {
    await app.page.emulateMedia({ colorScheme });
    await expect(app.page.locator("html")).toHaveAttribute("data-theme", colorScheme);
    await expect(header).toHaveCSS("background-image", "none");
    await expect(header).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
    const foreground = await sidebar.evaluate((el) => getComputedStyle(el).color);
    await expect(header.locator(".window-name")).toHaveCSS("color", foreground);
    await expect(header.getByRole("button", { name: "Toggle main sidebar" })).toHaveCSS("color", foreground);
  }
  await app.quit();
});

test("macOS traffic lights align with the sidebar toggle in both layouts", async ({ launch }) => {
  const measure = process.env.ADE_TEST_TRAFFIC_LIGHTS;
  test.skip(process.platform !== "darwin" || !measure, "Needs the Studio macOS Accessibility helper");
  const app = await launch(newHome());
  const toggle = app.page.getByRole("button", { name: "Toggle main sidebar" });
  for (const expanded of [true, false]) {
    if (!expanded) await toggle.click();
    await expect(app.page.locator(".sidebar-header")).toBeVisible({ visible: expanded });
    await expect(toggle).toBeVisible();
    const center = await toggle.evaluate((button) => {
      const { top, height } = button.getBoundingClientRect();
      return top + height / 2;
    });
    await expect
      .poll(() => JSON.parse(execFileSync(measure!, [String(app.process.pid)], { encoding: "utf8" })))
      .toEqual([center, center, center]);
  }
  await app.quit();
});

test("the projectless workspace follows the desktop window and switches to an overlay below 768 px", async ({
  launch,
}) => {
  const app = await launch(newHome());
  const { page } = app;
  const sidebar = page.getByRole("complementary", { name: "Sessions" });
  const start = page.getByRole("button", { name: "Start without a project" });
  await expect(start).toBeVisible();
  await expect(sidebar.getByRole("button", { name: "New thread", exact: true })).toBeEnabled();
  await expect(sidebar.getByRole("button", { name: "Go back" })).toBeDisabled();
  const cdp = await page.context().newCDPSession(page);
  const size = (width: number) =>
    cdp.send("Emulation.setDeviceMetricsOverride", { width, height: 780, deviceScaleFactor: 2, mobile: false });
  await size(1100);
  await expect.poll(async () => (await sidebar.boundingBox())?.width).toBe(257);
  await expect(page.getByRole("heading", { name: "What should we work on?" })).toBeVisible();
  const heading = page.getByRole("heading", { name: "What should we work on?" });
  // The chat follows the sidebar's new width some frames later.
  await expect(async () => {
    const center = (await heading.boundingBox())!;
    expect(center.x + center.width / 2).toBeCloseTo(678.5, 1);
    expect(center.y).toBe(360);
  }).toPass({ timeout: 10_000 });
  expect((await start.boundingBox())?.y).toBe(444);
  const rail = page.getByRole("button", { name: "Resize Sidebar" });
  await rail.hover();
  await page.mouse.down();
  await page.mouse.move(332, 320, { steps: 6 });
  await page.mouse.up();
  await expect.poll(async () => (await sidebar.boundingBox())?.width).toBe(333);
  await rail.dblclick();
  await expect.poll(async () => (await sidebar.boundingBox())?.width).toBe(257);
  await size(720);
  await expect(sidebar).toBeHidden();
  await page.getByRole("button", { name: "Toggle main sidebar" }).click();
  await expect(sidebar).toBeVisible();
  await expect.poll(async () => (await sidebar.boundingBox())?.width).toBe(708);
  await page.mouse.click(714, 360);
  await expect(sidebar).toBeHidden();
  await page.getByRole("button", { name: "Toggle main sidebar" }).click();
  await expect(sidebar).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(sidebar).toBeHidden();
  await expect(page.getByRole("button", { name: "Toggle main sidebar" })).toBeFocused();
  await expect(start).toBeVisible();
  await app.quit();
});

test("back and forward preserve an unsent draft and choosing another thread drops only the forward path", async ({
  launch,
}) => {
  const home = newHome();
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  await page.getByRole("button", { name: "Start without a project" }).click();
  const msg = chat.getByRole("textbox", { name: "Message", exact: true });
  await msg.fill("keep through navigation");
  const one = await chat.getAttribute("data-thread");
  const create = page.getByRole("button", { name: "New thread", exact: true });
  await create.click();
  await expect(chat).not.toHaveAttribute("data-thread", one!);
  const two = await chat.getAttribute("data-thread");
  await page.getByRole("button", { name: "Go back" }).click();
  await expect(chat).toHaveAttribute("data-thread", one!);
  await expect(msg).toHaveValue("keep through navigation");
  await page.getByRole("button", { name: "Go forward" }).click();
  await expect(chat).toHaveAttribute("data-thread", two!);
  await page.keyboard.press("ControlOrMeta+[");
  await expect(chat).toHaveAttribute("data-thread", one!);
  await expect(msg).toHaveValue("keep through navigation");
  await page.keyboard.press("ControlOrMeta+]");
  await expect(chat).toHaveAttribute("data-thread", two!);
  await page.getByRole("button", { name: "Go back" }).click();
  await create.click();
  await expect(page.getByRole("button", { name: "Go forward" })).toBeDisabled();
  await expect
    .poll(
      () =>
        new Set(
          readIndex(home)
            .filter((r) => r.id)
            .map((r) => r.id),
        ).size,
    )
    .toBe(3);
  await app.quit();
});

test("a blank scratch session is not listed as a conversation until it has content", async ({ launch }) => {
  const app = await launch(newHome());
  const { page } = app;
  const sidebar = page.getByRole("complementary", { name: "Sessions" });
  await page.getByRole("button", { name: "Start without a project" }).click();
  await expect(page.getByTestId("chat")).toBeVisible();
  await expect(sidebar.getByText("No threads yet", { exact: true })).toBeVisible();
  const origin = await page.getByTestId("chat").getAttribute("data-thread");
  await page.getByRole("textbox", { name: "Message", exact: true }).fill("Do not lose this draft");
  await sidebar.getByRole("button", { name: "New thread", exact: true }).click();
  await expect(sidebar.getByText("New session", { exact: true })).toHaveCount(1);
  await sidebar.getByRole("button", { name: "Go back" }).click();
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", origin!);
  await expect(page.getByRole("textbox", { name: "Message", exact: true })).toHaveValue("Do not lose this draft");
  await app.quit();
});

test("choosing a history entry in the narrow drawer returns to the composer", async ({ launch }) => {
  const app = await launch(newHome());
  const { page } = app;
  const chat = page.getByTestId("chat");
  const message = chat.getByRole("textbox", { name: "Message", exact: true });
  await page.getByRole("button", { name: "Start without a project" }).click();
  await message.fill("previous draft");
  await page.getByRole("button", { name: "New thread", exact: true }).click();
  await expect(message).toHaveValue("");
  await message.fill("next draft");
  // It waits for the narrow layout: until then the sidebar's own toggle has the same name, and it stays in the hidden sidebar.
  await workspaceViewport(page, 720);
  const drawer = page.getByRole("dialog", { name: "Threads" });
  for (const [name, draft] of [
    ["Go back", "previous draft"],
    ["Go forward", "next draft"],
  ]) {
    await page.getByRole("button", { name: "Toggle main sidebar" }).click();
    await drawer.getByRole("button", { name }).click();
    await expect(drawer).toBeHidden();
    await expect(message).toHaveValue(draft);
    await expect(message).toBeFocused();
  }
  await app.quit();
});

test("BAR-14 both shortcuts open the project picker while Shift-click keeps the project", async ({ launch }) => {
  const home = newHome();
  const one = join(home, "one"),
    two = join(home, "two");
  for (const dir of [one, two]) execFileSync("git", ["init", "-q", dir]);
  seedIndex(home, [session(one, "a", 2), session(two, "b", 1)]);
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "a");
  const picker = page.getByRole("dialog", { name: "New session in…" });
  await page.keyboard.press("ControlOrMeta+n");
  await expect(picker).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(picker).toHaveCount(0);
  await expect(chat).toHaveAttribute("data-thread", "a");
  await page.keyboard.press("ControlOrMeta+Shift+o");
  await picker.getByRole("option").filter({ hasText: two }).click();
  await expect(chat).toHaveAttribute("data-thread", /^(?!a$|b$).+/);
  const id = (await chat.getAttribute("data-thread"))!;
  expect(lastRecord(home, id)?.cwd).toBe(two);
  const create = page.getByRole("button", { name: "New thread", exact: true });
  await create.click();
  await expect(picker).toBeVisible();
  await page.keyboard.press("Escape");
  await create.click({ modifiers: ["Shift"] });
  await expect(chat).not.toHaveAttribute("data-thread", id);
  await expect(picker).toHaveCount(0);
  expect(lastRecord(home, (await chat.getAttribute("data-thread"))!)?.cwd).toBe(two);
  await app.quit();
});

test("BAR-15 the local shortcut keeps the current linked checkout and its parent project", async ({ launch }) => {
  const home = newHome();
  const repo = join(home, "main"),
    checkout = join(home, "review");
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=Test", "-c", "user.email=test@example.invalid", ...args], { cwd: home });
  git("init", "-q", "-b", "main", repo);
  git("-C", repo, "commit", "-qm", "initial", "--allow-empty");
  git("-C", repo, "worktree", "add", "-q", "-b", "review", checkout);
  seedIndex(home, [session(checkout, "a", 2, { project: repo })]);
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "a");
  await page.keyboard.press("ControlOrMeta+Shift+n");
  await expect(chat).toHaveAttribute("data-thread", /^(?!a$).+/);
  const id = (await chat.getAttribute("data-thread"))!;
  expect(lastRecord(home, id)).toMatchObject({ cwd: checkout, project: repo });
  expect(git("-C", checkout, "branch", "--show-current").toString().trim()).toBe("review");
  await app.quit();
});

test("BAR-14 BAR-15 BAR-16 scratch shortcuts allocate separate folders and discarding a draft leaves its files", async ({
  launch,
}) => {
  const home = newHome();
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  await expect(page.getByRole("button", { name: "Start without a project" })).toBeVisible();
  const ids = new Set<string>();
  for (const key of ["ControlOrMeta+n", "ControlOrMeta+Shift+n", "ControlOrMeta+Alt+n"]) {
    await page.keyboard.press(key);
    await expect
      .poll(async () => {
        const id = await chat.getAttribute("data-thread");
        return !!id && !ids.has(id);
      })
      .toBe(true);
    const id = (await chat.getAttribute("data-thread"))!;
    ids.add(id);
    const cwd = join(home, ".agents", "app", "scratch", id);
    expect(lastRecord(home, id)?.cwd).toBe(cwd);
    expect(existsSync(cwd)).toBe(true);
    if (ids.size === 1) {
      writeFileSync(join(cwd, "keep.txt"), "keep");
      await chat.getByRole("textbox", { name: "Message", exact: true }).fill("Discard this draft");
    }
  }
  const first = Array.from(ids)[0];
  const draft = page.locator(`[data-session="${first}"]`);
  await draft.hover();
  await draft.getByRole("button", { name: "Discard draft" }).click();
  await expect.poll(() => lastRecord(home, first), { timeout: 15000 }).toBeUndefined();
  expect(readFileSync(join(home, ".agents", "app", "scratch", first, "keep.txt"), "utf8")).toBe("keep");
  await app.quit();
});

test("BAR-16 a repository around the data folder prevents scratch creation", async ({ launch }) => {
  const home = newHome();
  execFileSync("git", ["init", "-q", home]);
  const app = await launch(home);
  const { page } = app;
  await expect(page.getByRole("button", { name: "Start without a project" })).toBeVisible();
  await page.keyboard.press("ControlOrMeta+Alt+n");
  await expect(page.getByRole("alert")).toContainText("data folder is inside a Git repository");
  expect(readIndex(home).filter((r) => r.id)).toHaveLength(0);
  await expect(page.getByTestId("chat")).not.toHaveAttribute("data-thread", /.+/);
  await app.quit();
});

test("BAR-16 a terminal in Scratch inherits the data root as a Git ceiling", async ({ launch }) => {
  test.skip(process.platform === "win32", "Uses a POSIX shell in the embedded terminal.");
  const home = newHome();
  const app = await launch(home, { SHELL: "/bin/sh" }, { inheritEnv: false });
  const { page } = app;
  await page.getByRole("button", { name: "Start without a project" }).click();
  const chat = page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", /.+/);
  const id = (await chat.getAttribute("data-thread"))!;
  const root = join(home, ".agents", "app");
  const cwd = join(root, "scratch", id);
  execFileSync("git", ["init", "-q", home]);
  await page.getByRole("button", { name: "New terminal" }).click();
  await page.locator("[data-terminal] .xterm").click();
  await page.keyboard.type(
    'printf "%s" "$GIT_CEILING_DIRECTORIES" > ceiling; git rev-parse --show-toplevel >/dev/null 2>&1 || touch outside-repo\n',
  );
  await expect.poll(() => existsSync(join(cwd, "outside-repo"))).toBe(true);
  expect(readFileSync(join(cwd, "ceiling"), "utf8").split(":")).toContain(root);
  await app.quit();
});

test("BAR-18 promoting a scratch folder retains both histories and starts new sessions in the project", async ({
  launch,
}) => {
  const home = newHome();
  const project = join(home, ".agents", "app", "scratch");
  const cwd = join(project, "a");
  mkdirSync(cwd, { recursive: true });
  seedIndex(home, [session(cwd, "a", 2, { project }), session(cwd, "b", 1, { project })]);
  for (const id of ["a", "b"])
    seedSession(home, id, [
      { seq: 1, at: 1, event: { type: "user", text: "History of " + id, attachments: [] } },
      { seq: 2, at: 2, event: { type: "turn_start" } },
      { seq: 3, at: 3, event: { type: "turn_end", stop_reason: "end_turn", tokens: null } },
    ]);
  const app = await launch(home);
  const { page } = app;
  const chat = page.getByTestId("chat");
  await expect(chat).toContainText("History of a");
  await rowMenu(page, "a", "Organize", "Turn into project");
  await expect.poll(() => existsSync(join(cwd, ".git"))).toBe(true);
  for (const id of ["a", "b"]) {
    await expect.poll(() => lastRecord(home, id)?.project || lastRecord(home, id)?.cwd).toBe(cwd);
    await page.locator(`[data-session="${id}"]`).click();
    await expect(chat).toContainText("History of " + id);
  }
  await page.getByRole("button", { name: "New thread", exact: true }).click({ modifiers: ["Shift"] });
  await expect(chat).toHaveAttribute("data-thread", /^(?!a$|b$).+/);
  const id = (await chat.getAttribute("data-thread"))!;
  expect(lastRecord(home, id)?.cwd).toBe(cwd);
  await app.quit();
});

function linkedCheckout(detached = false) {
  const home = newHome(),
    repo = join(home, "repo"),
    cwd = join(home, "review");
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=Test", "-c", "user.email=test@example.invalid", ...args], {
      cwd: home,
      encoding: "utf8",
    }).trim();
  git("init", "-q", "-b", "main", repo);
  git("-C", repo, "commit", "-qm", "initial", "--allow-empty");
  git("-C", repo, "worktree", "add", "-q", ...(detached ? ["--detach"] : ["-b", "topic"]), cwd);
  return { home, repo, cwd, git };
}

for (const detached of [false, true])
  test(
    "BAR-17 WIN-68 a fresh thread keeps the " +
      (detached ? "detached checkout" : "branch") +
      " but no conversation data",
    async ({ launch }) => {
      const { home, repo, cwd, git } = linkedCheckout(detached);
      seedIndex(home, [session(cwd, "a", 3, { project: repo, max_mode: "plan", agent_session: "prior-id" })]);
      seedSession(home, "a", [
        { seq: 1, at: 1, event: { type: "user", text: "Earlier prompt", attachments: [] } },
        { seq: 2, at: 2, event: { type: "turn_start" } },
        { seq: 3, at: 3, event: { type: "agent_text", text: "Earlier reply" } },
        { seq: 4, at: 4, event: { type: "turn_end", stop_reason: "end_turn" } },
      ]);
      const app = await launch(home);
      const { page } = app;
      const chat = page.getByTestId("chat");
      await expect(chat).toContainText("Earlier reply");
      const input = chat.getByRole("textbox", { name: "Message", exact: true });
      await input.fill("Keep in the original");
      await chat
        .locator('input[type="file"]')
        .setInputFiles({ name: "note.md", mimeType: "text/markdown", buffer: Buffer.from("keep") });
      await expect(chat.locator('[data-slot="attachment"]')).toHaveAttribute("data-state", "done");
      await page.getByRole("button", { name: /^Thread actions for / }).click();
      await page
        .getByRole("menuitem", { name: detached ? "New thread in this worktree" : "New thread on topic", exact: true })
        .click();
      await expect(chat).toHaveAttribute("data-thread", /^(?!a$).+/);
      const id = (await chat.getAttribute("data-thread"))!;
      const next = lastRecord(home, id);
      expect(next).toMatchObject({ cwd, project: repo, max_mode: "plan" });
      expect(next?.agent_session ?? "").toBe("");
      expect(next?.draft ?? "").toBe("");
      expect(next?.draft_attachments ?? []).toEqual([]);
      await expect(input).toHaveValue("");
      await expect(chat.locator('[data-slot="attachment"]')).toHaveCount(0);
      await expect(chat).not.toContainText("Earlier reply");
      expect(git("-C", cwd, "branch", "--show-current")).toBe(detached ? "" : "topic");
      expect(lastRecord(home, "a")?.draft).toBe("Keep in the original");
      expect(lastRecord(home, "a")?.draft_attachments).toHaveLength(1);
      await app.quit();
    },
  );

test("WIN-68 rechecks the branch, missing folder and setup when starting a session", async ({ launch }) => {
  const { home, repo, cwd, git } = linkedCheckout();
  seedIndex(home, [
    session(cwd, "a", 3, { project: repo }),
    session(cwd, "b", 2, { project: repo, setup_status: "preparing" }),
  ]);
  const app = await launch(home);
  const { page } = app;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await expect(invoke(page, "start_session_on_branch", { source: "b", branch: "topic" })).rejects.toThrow(/setup/i);
  await page.getByRole("button", { name: /^Thread actions for / }).click();
  const action = page.getByRole("menuitem", { name: "New thread on topic", exact: true });
  await expect(action).toBeVisible();
  git("-C", cwd, "switch", "-qc", "changed");
  await action.click();
  await expect(page.getByRole("alert").filter({ hasText: "branch or workspace changed" })).toBeVisible();
  // The app's git commands run in the folder, for up to 100 ms after the click. Windows renames no folder a program runs in.
  await expect(() => renameSync(cwd, cwd + "-gone")).toPass({ timeout: 5000 });
  await expect(invoke(page, "start_session_on_branch", { source: "a", branch: "changed" })).rejects.toThrow(
    /missing|changed/,
  );
  expect(
    new Set(
      readIndex(home)
        .map((r) => r.id)
        .filter(Boolean),
    ),
  ).toEqual(new Set(["a", "b"]));
  await app.quit();
});

test("BAR-63 session previews share branch checks and never substitute the draft for the last answer", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "The fake gh uses a POSIX shell.");
  const { home, repo, cwd, git } = linkedCheckout();
  const calls = join(home, "pr-calls");
  const branches = () => (existsSync(calls) ? readFileSync(calls, "utf8").trim().split("\n") : []);
  writeFileSync(
    join(home, "gh"),
    `#!/bin/sh
[ "$1 $2" = "pr view" ] || exit 1
branch=$(git branch --show-current)
echo "$branch" >> "$HOME/pr-calls"
case "$branch" in
  broken) exit 1 ;;
  slow) echo $$ > "$HOME/slow-pid"; exec sleep 45 ;;
  topic) n=7 ;;
  *) n=19 ;;
esac
echo '{"number":'$n',"url":"https://example.invalid/pr","statusCheckRollup":[{"conclusion":"SUCCESS"},{"state":"FAILURE"},{"state":"PENDING"}]}'
`,
    { mode: 0o755 },
  );
  seedIndex(home, [
    session(cwd, "a", 2, { project: repo, draft: "unsent notes" }),
    session(cwd, "b", 1, { project: repo }),
  ]);
  seedSession(home, "a", [
    { seq: 1, at: 1, event: { type: "agent_text", text: "Older reply" } },
    { seq: 2, at: 2, event: { type: "user", text: "What changed?", attachments: [] } },
    { seq: 3, at: 3, event: { type: "turn_start" } },
    { seq: 4, at: 4, event: { type: "agent_text", text: "Latest " } },
    { seq: 5, at: 5, event: { type: "agent_text", text: "answer" } },
    { seq: 6, at: 6, event: { type: "turn_end", stop_reason: "end_turn" } },
  ]);
  const app = await launch(home, { PATH: home + ":/usr/bin:/bin" });
  const { page } = app;
  const row = page.locator('[data-session="a"] .sb-title');
  const card = page.locator('[data-card="a"]');
  await expect(row).toBeVisible();
  expect(branches()).toEqual([]);
  for (const trigger of [row, page.locator(".thread-title-button h2")]) {
    await trigger.hover();
    await expect(card).toContainText("Latest answer");
    await expect(card).not.toContainText("unsent notes");
    await expect(card).not.toContainText("Older reply");
    await expect(card).toContainText("repo / topic");
    await expect(card).toContainText("#7: 1 passed, 1 failed, 1 running");
    expect(branches()).toEqual(["topic"]);
    await page.mouse.move(1, 1);
    await expect(card).toHaveCount(0);
  }
  await row.hover();
  await expect(card).toBeVisible();
  git("-C", cwd, "switch", "-qc", "review-again");
  await expect(card).toContainText("#19:", { timeout: 8000 });
  await expect(card).toContainText("repo / review-again");
  git("-C", cwd, "switch", "-qc", "broken");
  await expect.poll(branches, { timeout: 8000 }).toEqual(["topic", "review-again", "broken"]);
  await expect(card).not.toContainText("#19:");
  await expect(card).toContainText("Latest answer");
  git("-C", cwd, "switch", "-qc", "slow");
  const pid = join(home, "slow-pid");
  await expect.poll(() => existsSync(pid), { timeout: 8000 }).toBe(true);
  const started = Date.now();
  await expect(card).toContainText("repo / slow");
  await expect(card).toContainText("Latest answer");
  await page.locator('[data-session="b"]').click();
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "b", { timeout: 3000 });
  const running = () => {
    try {
      process.kill(Number(readFileSync(pid, "utf8")), 0);
      return true;
    } catch {
      return false;
    }
  };
  expect(running()).toBe(true);
  await expect.poll(running, { timeout: 19000 }).toBe(false);
  expect(Date.now() - started).toBeGreaterThan(13000);
  expect(branches()).toEqual(["topic", "review-again", "broken", "slow"]);
  await app.quit();
});

test("a card waiting to open stays away from the menu of a right-click", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "a", 1)]);
  const app = await launch(home);
  const { page } = app;
  const card = page.locator('[data-card="a"]');
  const covered = () => page.evaluate(() => document.documentElement.dataset.covered);
  await page.evaluate(() => {
    // A slow computer draws the menu later than half a second after the pointer came, when the card is due.
    addEventListener(
      "contextmenu",
      () => {
        for (const start = Date.now(); Date.now() < start + 700;);
      },
      true,
    );
    new MutationObserver(() => {
      if (document.querySelector('[role="menu"]') && document.querySelector("[data-card]"))
        document.documentElement.dataset.covered = "true";
    }).observe(document.body, { childList: true, subtree: true });
  });
  for (const trigger of [page.locator('[data-session="a"] .sb-title'), page.locator(".thread-title-button h2")]) {
    await trigger.click({ button: "right" });
    const item = page.getByRole("menuitem", { name: /^Rename/ });
    await item.hover();
    expect(await covered()).toBeUndefined();
    await expect(card).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(item).toHaveCount(0);
    await page.mouse.move(1, 1);
    await trigger.hover();
    await expect(card).toBeVisible();
    await page.mouse.move(1, 1);
    await expect(card).toHaveCount(0);
  }
  await app.quit();
});
