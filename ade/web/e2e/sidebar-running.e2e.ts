import { openSource as openByProject, replies, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";
import { invoke, readIndex, seedIndex } from "./app";
import { byAttention, lastRecord, rowMenu, seedPrefs, session, sidebarOf, unfold } from "./sidebar-helpers";

const openSource = async (...args: Parameters<typeof openByProject>) => {
  const opened = await openByProject(...args);
  await byAttention(opened.page);
  return opened;
};

test("BAR-29 BAR-37 BAR-40 a working turn can be snoozed but not archived, and the ninth option is refused", async ({
  shared,
}) => {
  const { page, id, server } = await openSource(shared);
  const row = page.locator(`[data-session="${id}"]`);
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings", exact: true });
  await settings.locator('[data-settings-section="/settings/threads"]').click();
  const options = settings.getByRole("group", { name: /^Snooze option \d+$/ });
  const add = settings.getByRole("button", { name: "Add option", exact: true });
  await expect(options).toHaveCount(5);
  for (let i = 6; i <= 8; i++) {
    await add.click();
    await expect(options).toHaveCount(i);
  }
  await expect(add).toBeDisabled();
  await add.focus();
  await page.keyboard.press("Enter");
  await expect(options).toHaveCount(8);
  await expect(settings.getByText("Up to 8 options")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(settings).toHaveCount(0);
  const release = shared.model.pause({ text: "The snoozed turn stays live." });
  try {
    await submit(page, "Do the next step.");
    await expect(replies(page).last()).toContainText("The snoozed turn stays live.");
    await unfold(page.getByTestId("sidebar-working-shelf-toggle"));
    await expect(row).toHaveAttribute("data-section", "working");
    await row.click({ button: "right" });
    await expect(page.getByRole("menuitem", { name: "Archive", exact: true })).toBeDisabled();
    await page.keyboard.press("Escape");
    await row.hover();
    await row.getByRole("button", { name: "Snooze thread" }).click();
    await page.getByRole("menuitem").first().click();
    await unfold(page.getByTestId("sidebar-snoozed-shelf-toggle"));
    await expect(row).toHaveAttribute("data-section", "snoozed");
    expect(server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(1);
  } finally {
    release();
  }
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  await expect(replies(page).last()).toContainText("The snoozed turn stays live.");
});

test("BAR-33 an undo of idle and running threads settled together puts back both or neither", async ({ shared }) => {
  seedIndex(shared.home, [session(shared.cwd, "idle", 1)]);
  const { page, id } = await openSource(shared);
  const row = (each: string) => page.locator(`[data-session="${each}"]`);
  const notice = page.locator(".sb-undo");
  const section = (each: string) => lastRecord(shared.home, each)?.section ?? "active";
  const release = shared.model.pause({ text: "The settled turn stays live." });
  const toolbar = page.getByRole("toolbar", { name: "Selected sessions" });
  const settleBoth = async () => {
    // The open thread joins the selection. Settling it opens the next one, so it is opened again first.
    await row(id).click();
    await row("idle").click({ modifiers: ["ControlOrMeta"] });
    await expect(toolbar).toContainText("2 selected");
    await toolbar.getByRole("button", { name: "Settle selected", exact: true }).click();
    await expect(notice).toContainText("Settled 2,");
    await expect.poll(() => [section("idle"), section(id)]).toEqual(["settled", "settled"]);
  };
  try {
    await submit(page, "Do the next step.");
    await expect(replies(page).last()).toContainText("The settled turn stays live.");
    await unfold(page.getByTestId("sidebar-working-shelf-toggle"));
    await settleBoth();
    await page.keyboard.press("ControlOrMeta+z");
    await expect.poll(() => [section("idle"), section(id)]).toEqual(["active", "active"]);
    await settleBoth();
    await invoke(page, "file_sessions", { ids: [id], section: "pinned", archived: false });
    await page.keyboard.press("ControlOrMeta+z");
    await expect(page.getByText("The session changed since. Nothing was undone.")).toBeVisible();
    expect([section("idle"), section(id)]).toEqual(["settled", "pinned"]);
  } finally {
    release();
  }
});

test("BAR-33 the undo key works from the moment its notice shows, also from the message field", async ({ shared }) => {
  const { page, id } = await openSource(shared);
  const section = () => lastRecord(shared.home, id)?.section ?? "active";
  // The key settles the open thread's row, and the attention view has just asked for its list.
  await expect(page.locator(`[data-session="${id}"]`)).toBeVisible();
  // Pressed as the notice enters the page: before the window paints it, and before anything else runs.
  await page.evaluate(() => {
    const field = document.querySelector<HTMLTextAreaElement>('[data-testid="chat"] textarea[name="message"]')!;
    field.focus();
    const mac = /Mac/.test(navigator.platform);
    const watch = new MutationObserver(() => {
      if (!document.querySelector(".sb-undo")) return;
      watch.disconnect();
      document.body.dataset.testPressed = "";
      const key = { key: "z", code: "KeyZ", metaKey: mac, ctrlKey: !mac, bubbles: true, cancelable: true };
      field.dispatchEvent(new KeyboardEvent("keydown", key));
      field.dispatchEvent(new KeyboardEvent("keyup", key));
    });
    watch.observe(document.body, { childList: true, subtree: true });
  });
  await page.keyboard.press("ControlOrMeta+Shift+s");
  await expect(page.locator("body")).toHaveAttribute("data-test-pressed", "");
  await expect(page.locator(".sb-undo")).toHaveCount(0, { timeout: 2_000 });
  await expect.poll(section).toBe("active");
});

test("BAR-36 Never stays checked after both the server and the app restart", async ({ shared }) => {
  const { app, page, id } = await openSource(shared);
  await page.getByRole("button", { name: /^Thread actions for / }).click();
  await page.getByRole("menuitem", { name: "Auto-settle behavior" }).hover();
  await page.getByRole("menuitem", { name: "Never", exact: true }).click();
  await expect.poll(() => sidebarOf(shared.home, id).autoSettle).toBe("never");
  await app.quit();
  await shared.stopServer();
  const next = await shared.open();
  await byAttention(next.page);
  await expect(next.page.getByTestId("chat")).toHaveAttribute("data-thread", id);
  await expect(replies(next.page).last()).toContainText("Original answer.");
  await next.page.getByRole("button", { name: /^Thread actions for / }).click();
  await next.page.getByRole("menuitem", { name: "Auto-settle behavior" }).hover();
  await expect(
    next.page.getByRole("menuitem", { name: "Never", exact: true }).locator(".sb-menu-check > *"),
  ).toHaveCount(1);
  await expect(
    next.page.getByRole("menuitem", { name: "Follow settings", exact: true }).locator(".sb-menu-check > *"),
  ).toHaveCount(0);
});

test("BAR-60 joining an entirely snoozed group keeps a request for approval awake", async ({ shared }) => {
  seedPrefs(shared.home, {
    threadGroupsEnabled: true,
    threadGroups: [{ id: "work", name: "Work", icon: "W", color: "blue" }],
  });
  const snoozedUntil = new Date(Date.now() + 3600000).toISOString();
  seedIndex(shared.home, [
    session(shared.cwd, "asleep", 1, { section: "snoozed", sidebar: { group: "work", snoozedUntil } }),
  ]);
  const { page, id } = await openSource(shared);
  shared.model.replies.push({
    text: "Preparing a note.",
    tool: { id: "note", name: "Bash", input: { command: "echo approved >> note.txt" } },
  });
  await submit(page, "Write a note.");
  const approve = page.getByTestId("chat").getByRole("button", { name: "Allow once" });
  await expect(approve).toBeVisible();
  const row = page.locator(`[data-session="${id}"]`);
  await expect(row.locator('[data-status="needs_you"]')).toBeVisible();
  await rowMenu(page, id, "Organize", "Add to group…");
  await page.getByRole("dialog").getByRole("button", { name: /Work/ }).click();
  await expect.poll(() => sidebarOf(shared.home, id).group).toBe("work");
  await expect(row).toHaveAttribute("data-section", "active");
  await expect(approve).toBeVisible();
  expect(sidebarOf(shared.home, id).snoozedUntil).toBeUndefined();
  expect(sidebarOf(shared.home, "asleep").snoozedUntil).toBe(snoozedUntil);
});

test("BAR-48 a running server rejects a stale Mark unread action until the turn ends", async ({ shared }) => {
  const { page, id, server } = await openSource(shared);
  const allowed = () => invoke(page, "can_mark_unread", { id });
  await expect.poll(allowed).toBe(true);
  const release = shared.model.pause({ text: "Waiting for the last chunk." });
  try {
    await submit(page, "One more turn.");
    await expect(replies(page).last()).toContainText("Waiting for the last chunk.");
    await unfold(page.getByTestId("sidebar-working-shelf-toggle"));
    const row = page.locator(`[data-session="${id}"]`);
    await expect(row).toHaveAttribute("data-section", "working");
    await row.click({ button: "right" });
    await expect(page.getByRole("menuitem", { name: "Archive", exact: true })).toBeDisabled();
    await expect(page.getByRole("menuitem", { name: "Mark unread", exact: true })).toHaveCount(0);
    await page.keyboard.press("Escape");
    expect(await allowed()).toBe(false);
    await invoke(page, "set_unread", { ids: [id], unread: true });
    expect(lastRecord(shared.home, id)?.unread ?? false).toBe(false);
  } finally {
    release();
  }
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  await expect.poll(allowed).toBe(true);
  await rowMenu(page, id, "Mark unread");
  await expect.poll(() => lastRecord(shared.home, id)?.unread).toBe(true);
});

test("WIN-68 a new conversation on the branch of a private server stays private", async ({ shared }) => {
  const { page, id } = await openSource(shared, { noSession: true });
  await page.getByRole("button", { name: /^Thread actions for / }).click();
  await page.getByRole("menuitem", { name: "New thread on main", exact: true }).click();
  const chat = page.getByTestId("chat");
  await expect(chat).not.toHaveAttribute("data-thread", id);
  await expect(chat).toHaveAttribute("data-thread", /.+/);
  const next = (await chat.getAttribute("data-thread"))!;
  const sessions = (await invoke(page, "sessions")) as { id: string; private?: boolean; command: string[] }[];
  const created = sessions.find((session) => session.id === next);
  expect(created?.private).toBe(true);
  expect(created?.command).toContain("--no-session");
  expect(readIndex(shared.home).some((r) => r.id === next)).toBe(false);
  await expect(chat).not.toContainText("Original answer.");
});

test("BAR-29 Working respects groups and pins, and a finished turn returns ahead of manual positions", async ({
  shared,
}) => {
  seedPrefs(shared.home, {
    threadGroupsEnabled: true,
    threadGroups: [{ id: "work", name: "Work" }],
  });
  const wake = { branch: "topic", number: 42, label: "repo#42", since: Date.now(), waiting: "checks" };
  seedIndex(shared.home, [
    session(shared.cwd, "review", 1, { wake }),
    session(shared.cwd, "grouped", 2, { wake, sidebar: { group: "work" } }),
    session(shared.cwd, "pin", 3, { section: "pinned", wake }),
    session(shared.cwd, "older", 4, { order: -8000000000000 }),
    session(shared.cwd, "newer", 5, { order: -7000000000000 }),
  ]);
  const { page, id, server } = await openSource(shared);
  const row = (key: string) => page.locator(`[data-session="${key}"]`);
  await unfold(page.getByTestId("sidebar-working-shelf-toggle"));
  await expect(row("review")).toHaveAttribute("data-section", "working");
  await expect(row("grouped")).toHaveAttribute("data-section", "active");
  await expect(row("pin")).toHaveAttribute("data-section", "pinned");
  const release = shared.model.pause({ text: "Finishing work." });
  try {
    await submit(page, "Continue.");
    await expect(replies(page).last()).toContainText("Finishing work.");
    await expect(row(id)).toHaveAttribute("data-section", "working");
  } finally {
    release();
  }
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  await expect(row(id)).toHaveAttribute("data-section", "active");
  const active = page.locator('[data-session][data-section="active"]:not([data-session="grouped"])');
  await expect
    .poll(() => active.evaluateAll((rows) => rows.map((row) => row.getAttribute("data-session"))))
    .toEqual([id, "older", "newer"]);
});

test("CHAT-62 BAR-29 BAR-61 approval returns to Active, a running subagent stays in Working without creating a group", async ({
  shared,
}) => {
  seedPrefs(shared.home, { threadGroupsEnabled: true });
  seedIndex(shared.home, [session(shared.cwd, "other", 1, { order: -8000000000000 })]);
  const { page, id, server } = await openSource(shared);
  const task = "Summarize the harvest.";
  let release!: () => void;
  const wait = new Promise<void>((resolve) => {
    release = resolve;
  });
  shared.model.scriptChild(task, { text: "Harvest pending.", wait });
  shared.model.replies.push(
    { tool: { id: "harvest", name: "Agent", input: { description: "Harvest report", prompt: task } } },
    { text: "Harvest completed." },
  );
  const first = page.locator('[data-session][data-section="active"]').first();
  const row = page.locator(`[data-session="${id}"]`);
  try {
    await submit(page, "Request the report.");
    const approve = page.getByTestId("chat").getByRole("button", { name: "Allow once", exact: true });
    await expect(approve).toBeVisible();
    await expect(page.getByTestId("chat").locator("[data-status-line]")).toHaveText("Waiting for approval");
    await expect(first).toHaveAttribute("data-session", id);
    await approve.click();
    await expect.poll(() => shared.model.requests.length).toBe(3);
    await unfold(page.getByTestId("sidebar-working-shelf-toggle"));
    await expect(row).toHaveAttribute("data-section", "working");
    expect(sidebarOf(shared.home, id).group).toBeUndefined();
  } finally {
    release();
  }
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  await expect(replies(page).last()).toContainText("Harvest completed.");
  expect(sidebarOf(shared.home, id).group).toBeUndefined();
  shared.model.replies.push({ error: "Harvest unavailable." });
  await submit(page, "Check again.");
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(3);
  await expect(first).toHaveAttribute("data-session", id);
  await expect(row.locator('[data-status="failed"]')).toBeVisible();
});
