import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { seedSettings } from "./sidebar-helpers";
import { expect, invoke, seedIndex, seedSession, newHome, test } from "./app";

// Measured in the macOS 6517 renderer at 2x and 16 px. At 1269 the canvas is wide enough
// to leave room for the card, 32 px clearance and 640 px of conversation.
test("inline details follow the available chat area without stealing focus, the draft or space in a narrow window", async ({
  launch,
}) => {
  const app = await launch(newHome());
  const { page } = app;
  const cdp = await page.context().newCDPSession(page);
  const size = (width: number, height = 780) =>
    cdp.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: false });
  await size(1100);
  await page.getByRole("button", { name: "Start without a project" }).click();
  const draft = page.getByRole("textbox", { name: "Message", exact: true });
  await draft.fill("Unsent idea");
  const composer = page.getByRole("form", { name: "Composer" });
  const details = page.getByRole("region", { name: "Thread details", exact: true });
  const toggle = page.getByRole("button", { name: "Toggle thread details panel" });
  for (const [w, x, width, open] of [
    [1268, 394.5, 736, false],
    [1269, 305, 640, true],
    [1300, 305, 671, true],
    [1440, 380, 736, true],
    [1600, 540, 736, true],
    [1100, 310.5, 736, false],
  ] as const) {
    await size(w);
    await expect
      .poll(
        async () => {
          const r = await composer.boundingBox();
          return r && [r.x, r.width];
        },
        { message: "Composer at " + w },
      )
      .toEqual([x, width]);
    await expect(toggle).toHaveAttribute("aria-pressed", String(open));
    if (open) {
      await expect(details).toBeVisible();
      expect(await details.boundingBox()).toMatchObject({ x: w - 292, y: 64, width: 280, height: 116 });
      await expect(details.getByRole("button", { name: "Add project script" })).toBeVisible();
    } else await expect(details).toBeHidden();
    await expect(draft).toHaveValue("Unsent idea");
    await expect(draft).toBeFocused();
  }
  await toggle.click();
  await expect(details).toBeVisible();
  expect(await details.boundingBox()).toMatchObject({ x: 808, y: 60, width: 280, height: 116 });
  await details.getByRole("button", { name: "Add project script" }).click();
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toBeHidden();
  await expect(draft).toHaveValue("Unsent idea");
  await app.quit();
});

/** Whether the card shows, as this window keeps it (ADR 0010). */
const shownHere = (page: Page) =>
  page.evaluate(
    () => JSON.parse(localStorage.getItem("agent.settings.device.v1") ?? "{}").threadDetails as boolean | undefined,
  );
const details = (page: Page) => page.getByRole("region", { name: "Thread details", exact: true });
const toggleDetails = (page: Page) => page.getByRole("button", { name: "Toggle thread details panel", exact: true });
async function wide(page: Page) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 2200,
    height: 840,
    deviceScaleFactor: 1,
    mobile: false,
  });
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "s");
}
function fixture(home: string, extra: Record<string, unknown>[] = []) {
  const command = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [
    { id: "s", title: "Test session", cwd: home, updated: 10, command },
    ...extra.map((row) => ({ cwd: home, updated: 1, command, ...row })),
  ]);
}
const prefs = (home: string) => JSON.parse(readFileSync(join(home, ".agents", "app", "settings.json"), "utf8"));

test("CHAT-78 CHAT-79: all seventeen items, drag order, restore defaults and retain unknown entries across restart", async ({
  launch,
}) => {
  const home = newHome();
  fixture(home);
  seedSettings(home, {
    sidebar: { threadDetailsOrder: ["environment", "newer", "workspace"], threadDetailsItems: { newer: false } },
  });
  const app = await launch(home);
  const { page } = app;
  await wide(page);
  await details(page).getByRole("button", { name: "Customize thread details" }).click({ timeout: 4000 });
  const options = page.locator("[data-details-option]");
  await expect(options).toHaveCount(17);
  const ids = () => options.evaluateAll((rows) => rows.map((row) => row.getAttribute("data-details-option")));
  const initial = [
    "environment",
    "workspace",
    "openIn",
    "scripts",
    "branch",
    "gitActions",
    "repositories",
    "changes",
    "servers",
    "automations",
    "lineage",
    "sideChats",
    "tasks",
    "usage",
    "context",
    "machineLoad",
    "pace",
  ];
  expect(await ids()).toEqual(initial);
  // The popup may still settle under the pointer, which then picks up the row above.
  let top = NaN;
  await expect
    .poll(
      async () => {
        const last = top;
        top = (await options.nth(3).boundingBox())!.y;
        return top === last;
      },
      { intervals: [200] },
    )
    .toBe(true);
  await options.nth(3).dragTo(options.first(), { timeout: 4000 });
  await expect.poll(ids).toEqual(["scripts", "environment", "workspace", "openIn", ...initial.slice(4)]);
  await page.getByRole("checkbox", { name: "Environment", exact: true }).click();
  await expect.poll(() => prefs(home).sidebar.threadDetailsItems).toMatchObject({ environment: false, newer: false });
  await expect
    .poll(() => prefs(home).sidebar.threadDetailsOrder.slice(0, 3))
    .toEqual(["scripts", "newer", "environment"]);
  await page.keyboard.press("Escape");
  await details(page).getByRole("button", { name: "Close thread details" }).click({ timeout: 3000 });
  await expect.poll(() => shownHere(page)).toBe(false);
  await app.quit();
  const next = await launch(home);
  await wide(next.page);
  await expect(toggleDetails(next.page)).toHaveAttribute("aria-pressed", "false");
  await expect(details(next.page)).toBeHidden();
  await toggleDetails(next.page).click();
  await expect.poll(() => shownHere(next.page)).toBe(true);
  await expect(details(next.page).getByRole("button", { name: "Open folder" })).toHaveCount(0);
  await details(next.page).getByRole("button", { name: "Customize thread details" }).click();
  await expect(next.page.locator("[data-details-option]").first()).toHaveAttribute("data-details-option", "scripts");
  await next.page.getByRole("button", { name: "Reset to defaults", exact: true }).click();
  await expect
    .poll(() => prefs(home).sidebar.threadDetailsOrder.slice(0, 3))
    .toEqual(["environment", "newer", "workspace"]);
  await expect
    .poll(() => prefs(home).sidebar.threadDetailsItems)
    .toMatchObject({
      newer: false,
      environment: true,
      usage: false,
      machineLoad: false,
    });
});

test("CHAT-81 CHAT-82: recorded limits beside the context ring and live detail rows, without empty placeholders", async ({
  launch,
}) => {
  const home = newHome();
  fixture(home, [
    { id: "f", title: "Source fork", forked_from: "s" },
    { id: "c", title: "Related chat", forked_from: "s", side: true },
  ]);
  seedSettings(home, {
    thread_details: false,
    sidebar: { threadDetailsItems: { usage: true, machineLoad: true, context: true, tasks: true } },
  });
  const now = Date.now();
  const reset = Math.floor(now / 1000) + 3600;
  seedSession(
    home,
    "s",
    [
      { type: "user", text: "A question", attachments: [] },
      { type: "plan", entries: [{ content: "Run a build", status: "in_progress" }] },
      { type: "usage", used: 20000, size: 200000, cost: 0.1 },
      {
        type: "limits",
        limits: { windows: [{ window: "5h", used: 42, resets_at: reset }], credits: "", reached: false },
      },
    ].map((event, seq) => ({ seq, at: now + seq, event })),
  );
  const { page } = await launch(home);
  await wide(page);
  await invoke(page, "automation_task_save", {
    draft: {
      id: null,
      title: "Morning task",
      prompt: "Test",
      trigger: { type: "fixed_time", time_of_day: "09:00", weekdays: [1] },
      thread: "s",
      thread_mode: "continue",
      send_mode: "queue",
      project: home,
      command: [process.env.ADE_APP!, "--fake-agent"],
      workflow: null,
      concurrency: null,
      secret: null,
    },
  });
  const ring = page.getByRole("button", { name: "10% of context used", exact: true });
  await expect(ring).toBeVisible();
  await ring.click();
  await expect(page.locator("[data-slot=prompt-input-context]")).toContainText("10% used");
  await page.keyboard.press("Escape");
  // The composer has no limits of its own: they are an item of this card, off until the user turns it on.
  await expect(page.getByRole("form", { name: "Composer" })).not.toContainText("42%");
  await toggleDetails(page).click();
  const region = (name: string) => details(page).getByRole("region", { name, exact: true });
  // No weekly window here, so the group starts open, as in T3 Code.
  await expect(region("Usage limits").getByRole("button", { name: /^Session: 58% left\. .*Resets in / })).toBeVisible();
  await expect(region("Tasks")).toContainText("Run a build");
  await expect(region("Automations")).toContainText("Morning task");
  await expect(region("Context window").getByRole("meter")).toContainText("20k / 200k");
  await expect(region("Machine load").getByRole("meter")).toHaveCount(3);
  await expect(region("Lineage")).toContainText("Source fork");
  await expect(region("Side chats")).toContainText("Related chat");
  await expect(region("Servers")).toHaveCount(0);
});

test("CHAT-81 CHAT-82: no usage, plan, limits, lineage or automation means no empty rows", async ({ launch }) => {
  const home = newHome();
  fixture(home);
  seedSettings(home, { sidebar: { threadDetailsItems: { usage: true, context: true, tasks: true } } });
  const { page } = await launch(home);
  await wide(page);
  await expect(details(page)).toBeVisible();
  for (const name of ["Usage limits", "Context window", "Tasks", "Automations", "Lineage", "Side chats", "Servers"]) {
    await expect(details(page).getByRole("region", { name, exact: true })).toHaveCount(0);
  }
});

test("CMD-93 a missing folder and one outside Git have no line counts, a repository has them", async ({ launch }) => {
  const home = newHome();
  const folder = (name: string) => join(home, name);
  for (const name of ["plain", "s"]) mkdirSync(folder(name));
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t.invalid", ...args], { cwd: folder("s") });
  git("init", "-q", "-b", "main");
  writeFileSync(join(folder("s"), "pears.ts"), "one\ntwo\n");
  git("add", ".");
  git("commit", "-q", "-m", "pears");
  writeFileSync(join(folder("s"), "pears.ts"), "one\nthree\nfour\n");
  const command = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(
    home,
    ["s", "plain", "gone"].map((id, at) => ({ id, title: "In " + id, cwd: folder(id), updated: 10 - at, command })),
  );
  const { page } = await launch(home);
  await wide(page);
  const changes = details(page).getByRole("button", { name: /^Changes, / });
  for (const id of ["s", "plain", "gone"]) {
    await page.locator(`[data-session="${id}"]`).click();
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", id);
    await expect(details(page)).toBeVisible();
    const counts = await invoke(page, "review_line_counts", { id });
    if (id === "s") {
      expect(counts).toMatchObject({ files: [{ path: "pears.ts", additions: 2, deletions: 1 }] });
      await expect(changes).toContainText("+2-1");
    } else {
      expect(counts).toBeNull();
      await expect(changes).toHaveCount(0);
    }
  }
});

test("CHAT-80: open a loopback server and stop only the confirmed process while the agent is busy", async ({
  launch,
}) => {
  test.skip(!["darwin", "linux"].includes(process.platform), "Local server control requires macOS or Linux");
  const home = newHome();
  fixture(home);
  const server = spawn("python3", ["-m", "http.server", "0", "--bind", "127.0.0.1"], {
    cwd: home,
    env: { ...process.env, PYTHONUNBUFFERED: "1" },
    stdio: ["ignore", "pipe", "ignore"],
  });
  let line = "";
  server.stdout.on("data", (chunk) => {
    line += chunk;
  });
  try {
    await expect.poll(() => line).toMatch(/port [0-9]+/);
    const port = Number(line.match(/port ([0-9]+)/)![1]);
    const { page } = await launch(home, { T3CODE_PORT_DISCOVERY: "1" });
    await wide(page);
    const field = page.getByRole("textbox", { name: "Message" });
    await field.fill("hold");
    await field.press("Enter");
    const agent = page.getByTestId("chat").getByRole("button", { name: "Stop", exact: true });
    await expect(agent).toBeVisible();
    const card = details(page);
    const open = card.getByRole("button", { name: "Open http://localhost:" + port, exact: true });
    await expect(open).toBeVisible({ timeout: 8000 });
    const stop = card.getByRole("button", { name: "Stop server on port " + port });
    await expect(stop).toBeVisible();
    await stop.click();
    await card.getByRole("button", { name: "Cancel", exact: true }).click();
    expect(server.exitCode).toBeNull();
    await open.click();
    await expect(page.locator("[data-browser-tab]:visible")).toHaveAttribute(
      "data-browser-location",
      `http://localhost:${port}/`,
    );
    if (!(await card.isVisible())) await toggleDetails(page).first().click({ timeout: 3000 });
    await stop.click({ timeout: 5000 });
    await card.getByRole("button", { name: "Stop server", exact: true }).click({ timeout: 3000 });
    await expect.poll(() => server.exitCode !== null || server.signalCode !== null).toBe(true);
    await expect(stop).toHaveCount(0, { timeout: 8000 });
    await expect(agent).toBeVisible();
    await agent.click();
    await expect(agent).toBeHidden();
  } finally {
    if (server.exitCode === null && server.signalCode === null) server.kill();
  }
});

test("CHAT-79: the device settings and the thread card share the order when moving an item by keyboard", async ({
  launch,
}) => {
  const home = newHome();
  fixture(home);
  const { page } = await launch(home);
  await wide(page);
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings.getByRole("tab", { name: "This device" }).click({ timeout: 3500 });
  await settings.getByRole("button", { name: "General", exact: true }).click({ timeout: 3000 });
  await settings.getByRole("button", { name: "Customize thread details" }).click({ timeout: 3500 });
  await expect(page.getByRole("button", { name: "Move Environment up" })).toBeDisabled();
  await page.getByRole("button", { name: "Move Environment down" }).press("Enter");
  // There is no settings.json before the first change is saved.
  const file = join(home, ".agents", "app", "settings.json");
  await expect
    .poll(() => existsSync(file) && prefs(home).sidebar?.threadDetailsOrder?.slice(0, 2))
    .toEqual(["workspace", "environment"]);
  await page.keyboard.press("Escape");
  await expect(page.locator("[data-details-option]")).toHaveCount(0, { timeout: 3000 });
  await page.keyboard.press("Escape");
  await details(page).getByRole("button", { name: "Customize thread details" }).click({ timeout: 3000 });
  await expect(page.locator("[data-details-option]").first()).toHaveAttribute("data-details-option", "workspace");
});
