import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, newHome, seedIndex, test } from "./app";
import { dragRow, listed, rowMenu, seedPrefs, session, sidebarOf, unfold } from "./sidebar-helpers";

function setup(urgent = false) {
  const home = newHome();
  const one = join(home, "one"),
    two = join(home, "two");
  mkdirSync(one);
  mkdirSync(two);
  seedPrefs(home, {
    threadGroupsEnabled: true,
    sidebarThreadGroupTint: true,
    threadGroups: [{ id: "work", name: "Work", icon: "W", color: "teal" }],
  });
  seedIndex(home, [
    session(one, "a", 3),
    session(two, "b", 2, { unread: urgent, sidebar: { group: "work" } }),
    session(one, "c", 1, { failed: urgent, sidebar: { group: "work" } }),
  ]);
  return home;
}

async function labs(page: Page) {
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings", exact: true });
  await settings.locator('[data-settings-section="/settings/labs"]').click();
  await settings.getByRole("button", { name: "I understand" }).click();
  return settings;
}
const color = (page: Page) =>
  page.locator('[data-session="b"]').evaluate((node) => getComputedStyle(node).backgroundColor);
const transparent = "rgba(0, 0, 0, 0)";

test("BAR-62 changing the group tint only affects the current device and preserves membership", async ({ launch }) => {
  const home = setup();
  const other = setup();
  const app = await launch(home);
  const { page } = app;
  await expect(page.locator(".sb-group")).toHaveAttribute("data-color", "teal");
  await expect.poll(() => color(page)).not.toBe(transparent);
  const settings = await labs(page);
  const tint = settings.getByRole("switch", { name: "Group color background" });
  await expect(tint).toBeChecked();
  await tint.click();
  await expect(tint).not.toBeChecked();
  await page.keyboard.press("Escape");
  await expect.poll(() => color(page)).toBe(transparent);
  await app.quit();
  const same = await launch(home);
  await expect(same.page.locator(".sb-group-name")).toHaveText("Work");
  await expect.poll(() => color(same.page)).toBe(transparent);
  await same.quit();
  const second = await launch(other);
  await expect(second.page.locator(".sb-group")).toHaveAttribute("data-color", "teal");
  await expect.poll(() => color(second.page)).not.toBe(transparent);
  await second.quit();
  for (const device of [home, other]) for (const id of ["b", "c"]) expect(sidebarOf(device, id).group).toBe("work");
});

test("BAR-59 group editing validates names and offers distinct colors, and new threads join the group", async ({
  launch,
}) => {
  const home = setup(true);
  const app = await launch(home);
  const { page } = app;
  const toggle = page.locator(".sb-group-toggle");
  await toggle.click();
  await expect(toggle.locator(".sb-urgency [data-status]")).toHaveAttribute("data-status", "failed");
  await expect(toggle.locator(".sb-count")).toHaveCount(0);
  await toggle.click();
  const actions = page.locator(".sb-group-actions");
  await actions.click();
  await page.getByRole("menuitem", { name: "Edit group" }).click();
  const edit = page.getByRole("dialog", { name: "Edit group" });
  const name = edit.getByLabel("Group name");
  await name.fill("   ");
  await edit.getByRole("button", { name: "Save" }).click();
  await expect(edit.getByRole("alert")).toHaveText("Name the group.");
  await name.fill("Updated");
  await edit.getByLabel("Group icon").fill("☀");
  const colors = await edit
    .getByRole("radio")
    .evaluateAll((nodes) => nodes.map((node) => getComputedStyle(node).backgroundColor));
  expect(new Set(colors).size).toBe(9);
  expect(colors).not.toContain(transparent);
  await edit.getByRole("radio", { name: "blue" }).click();
  await edit.getByRole("button", { name: "Save" }).click();
  await expect(page.locator(".sb-group-icon")).toHaveText("☀");
  await expect(page.locator(".sb-group-name")).toHaveText("Updated");
  await actions.click();
  await page.getByRole("menuitem", { name: "New thread in group" }).hover();
  await page.getByRole("menuitem", { name: "two", exact: true }).click();
  const chat = page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", /^(?!a$|b$|c$).+/);
  const id = (await chat.getAttribute("data-thread"))!;
  await expect.poll(() => sidebarOf(home, id).group).toBe("work");
  await app.quit();
});

test("BAR-58 turning groups off keeps assignments across projects", async ({ launch }) => {
  const home = setup();
  const app = await launch(home);
  const { page } = app;
  await rowMenu(page, "a", "Organize", "Add to group…");
  await page.getByRole("dialog").getByRole("button", { name: /Work/ }).click();
  await expect.poll(() => sidebarOf(home, "a").group).toBe("work");
  const settings = await labs(page);
  const toggle = settings.getByRole("switch", { name: "Thread groups" });
  await toggle.click();
  await page.keyboard.press("Escape");
  await expect(page.locator(".sb-group")).toHaveCount(0);
  for (const id of ["a", "b", "c"]) expect(sidebarOf(home, id).group).toBe("work");
  await page.keyboard.press("ControlOrMeta+Comma");
  await settings.locator('[data-settings-section="/settings/labs"]').click();
  await toggle.click();
  await page.keyboard.press("Escape");
  await expect(page.locator(".sb-group .sb-count")).toHaveText("3");
  await rowMenu(page, "a", "Organize", "Remove from group");
  await expect(page.locator(".sb-group .sb-count")).toHaveText("2");
  await app.quit();
});

test("BAR-60 dragging into and out of a group and moving its heading preserve the block", async ({ launch }) => {
  const home = setup();
  const app = await launch(home);
  const { page } = app;
  const row = (id: string) => page.locator(`[data-session="${id}"]`);
  const group = page.locator(".sb-group");
  await expect.poll(() => listed(page)).toEqual(["a", "b", "c"]);
  await dragRow(page, row("b"), row("a"));
  await expect.poll(() => sidebarOf(home, "b").groupRemoved).toBe(true);
  await expect.poll(() => listed(page)).toEqual(["b", "a", "c"]);
  await dragRow(page, row("b"), group);
  await expect.poll(() => sidebarOf(home, "b").group).toBe("work");
  await expect(group.locator(".sb-count")).toHaveText("2");
  await app.quit();
  const next = await launch(setup());
  await dragRow(next.page, next.page.locator(".sb-group"), next.page.locator('[data-session="a"]'));
  await expect.poll(() => listed(next.page)).toEqual(["b", "c", "a"]);
  await next.quit();
});

test("BAR-60 group actions move both threads through all shelves", async ({ launch }) => {
  const app = await launch(setup());
  const { page } = app;
  for (const [action, section] of [
    ["Pin", "pinned"],
    ["Unpin", "active"],
    ["Settle", "settled"],
    ["Reopen", "active"],
    ["Snooze", "snoozed"],
    ["Wake", "active"],
  ] as const) {
    await page.locator(".sb-group-actions").click();
    const item = page.getByRole("menuitem", { name: action + " group", exact: true });
    if (action === "Snooze") {
      await item.hover();
      await page.getByRole("menu", { name: "Snooze group", exact: true }).getByRole("menuitem").first().click();
    } else await item.click();
    if (section === "settled" || section === "snoozed")
      await unfold(page.getByTestId(`sidebar-${section}-shelf-toggle`));
    for (const id of ["b", "c"])
      await expect(page.locator(`[data-session="${id}"]`)).toHaveAttribute("data-section", section);
  }
  await app.quit();
});

test("BAR-60 joining a snoozed group takes its latest wake time", async ({ launch }) => {
  const home = setup();
  const until = (hours: number) => new Date(Date.now() + hours * 3600000).toISOString();
  const later = until(4);
  const snoozed = (id: string, snoozedUntil: string) =>
    session(home, id, 1, { section: "snoozed", sidebar: { group: "work", snoozedUntil } });
  seedIndex(home, [session(home, "a", 3), snoozed("b", until(2)), snoozed("c", later)]);
  const app = await launch(home);
  const { page } = app;
  await rowMenu(page, "a", "Organize", "Add to group…");
  await page.getByRole("dialog").getByRole("button", { name: /Work/ }).click();
  await expect.poll(() => sidebarOf(home, "a").snoozedUntil).toBe(later);
  await unfold(page.getByTestId("sidebar-snoozed-shelf-toggle"));
  await expect(page.locator('[data-session="a"]')).toHaveAttribute("data-section", "snoozed");
  await app.quit();
});

test("BAR-58: group, move and remove a selection spanning a local project and a disconnected host", async ({
  launch,
}) => {
  const home = newHome(),
    one = join(home, "one"),
    two = join(home, "two");
  mkdirSync(one);
  mkdirSync(two);
  seedPrefs(home, {
    threadGroupsEnabled: true,
    threadGroups: [{ id: "work", name: "Work", color: "teal", icon: "W" }],
  });
  seedIndex(home, [
    session(one, "a", 3),
    session(two, "b", 2, { command: [join(home, "absent-agent"), "serve", "--on", "other"] }),
    session(one, "c", 1),
  ]);
  const { page, quit } = await launch(home);
  const select = async () => {
    for (const id of ["a", "b"])
      await page.locator('[data-session="' + id + '"]').click({ modifiers: ["ControlOrMeta"] });
  };
  try {
    await select();
    await rowMenu(page, "a", "Organize", "Add to group…");
    const dialog = page.getByRole("dialog");
    await dialog.getByLabel("Group name").fill("Cross");
    await dialog.getByRole("button", { name: "Create group" }).click();
    await expect(page.locator(".sb-group .sb-count")).toHaveText("2");
    expect(sidebarOf(home, "a").group).toBeTruthy();
    expect(sidebarOf(home, "a").group).toBe(sidebarOf(home, "b").group);
    await select();
    await rowMenu(page, "a", "Organize", "Move to group…");
    await dialog.getByRole("button", { name: /Work/ }).click();
    for (const id of ["a", "b"]) await expect.poll(() => sidebarOf(home, id).group).toBe("work");
    await select();
    await rowMenu(page, "a", "Organize", "Remove from group");
    for (const id of ["a", "b"]) await expect.poll(() => sidebarOf(home, id).groupRemoved).toBe(true);
    expect(sidebarOf(home, "c").groupRemoved).toBeUndefined();
  } finally {
    await quit();
  }
});

test("BAR-50: a session row opens settings for its own project", async ({ launch }) => {
  const home = setup();
  const { page, quit } = await launch(home);
  try {
    await rowMenu(page, "b", "Project settings");
    const dialog = page.getByRole("dialog", { name: "Project settings" });
    await expect(dialog).toContainText(join(home, "two"));
    await expect(dialog.getByTestId("project-icon-picker")).toBeVisible();
  } finally {
    await quit();
  }
});

test("BAR-11: a repository override groups host sessions without changing their folders", async ({ launch }) => {
  const home = newHome();
  const local = join(home, "local", "src");
  const remote = join(home, "remote");
  const other = join(home, "docs");
  const key = "example.org/team/project";
  mkdirSync(local, { recursive: true });
  mkdirSync(remote);
  mkdirSync(other);
  mkdirSync(join(home, "local", ".git"));
  writeFileSync(join(home, "local", ".git", "config"), '[remote "origin"]\n url = git@example.org:Team/Project.git\n');
  seedIndex(home, [
    session(local, "a", 3),
    session(remote, "b", 2, {
      project: remote,
      command: ["agent", "serve", "--on", "other"],
      agent_session: "foreign",
      remote_cwd: "/host/repo/src",
      remote_repository: { key, relative: "src" },
    }),
    session(other, "c", 1, {
      project: other,
      command: ["agent", "serve", "--on", "other"],
      agent_session: "docs",
      remote_cwd: "/host/repo/docs",
      remote_repository: { key, relative: "docs" },
    }),
  ]);
  seedPrefs(home, {
    sidebarProjectGroupingMode: "separate",
    sidebarProjectGroupingOverrides: { [key]: "repository_path" },
  });
  const app = await launch(home);
  const { page } = app;
  try {
    await expect(page.locator('[data-session="a"]')).toBeVisible();
    await page.locator(".sidebar-tools").hover();
    await page.getByRole("button", { name: "Group by project", exact: true }).click();
    const folder = (path: string) => page.locator(`.sb-folder[data-project=${JSON.stringify(path)}]`);
    await expect(folder(local)).toBeVisible();
    await expect(folder(other)).toBeVisible();
    await expect(folder(remote)).toHaveCount(0);
    await expect(page.locator('[data-session="b"]')).toBeVisible();
    await folder(local).locator(".sb-folder-toggle").click();
    await expect(page.locator('[data-session="b"]')).toHaveCount(0);
    await expect(page.locator('[data-session="c"]')).toBeVisible();
    await folder(local).locator(".sb-folder-toggle").click();
    await expect(page.locator('[data-session="b"]')).toBeVisible();
  } finally {
    await app.quit();
  }
});
