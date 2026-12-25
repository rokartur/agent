import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, realpathSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import type { Page } from "@playwright/test";
import { capture, chat, dialog, input, openSource, prompts, replies, submit } from "./serve-command-fixture";
import { expect, test, type Shared } from "./serve-fixture";
import { byAttention, seedPrefs, sidebarOf, unfold } from "./sidebar-helpers";

const childPrompt = "Count this season's Bartlett pears.";
const childAnswer = "The Bartlett report is in progress.";

function pendingChild(shared: Shared) {
  let release!: () => void;
  const wait = new Promise<void>((ready) => {
    release = ready;
  });
  shared.model.scriptChild(childPrompt, { text: childAnswer, wait });
  return release;
}

async function startSession(shared: Shared, worktree?: string, delegated = false, model?: string) {
  const source = await openSource(shared);
  const { page, server } = source;
  const { home, model: api } = shared;
  const directory = join(home, ".agents", "serve");
  const sockets = () => readdirSync(directory).filter((name) => name.endsWith(".sock"));
  api.replies.push(
    {
      tool: {
        id: "start-bartlett",
        name: delegated ? "delegate_task" : "StartSession",
        input: delegated
          ? { task: childPrompt, title: "Bartlett harvest", worktree, model }
          : { prompt: childPrompt, title: "Bartlett harvest", worktree },
      },
    },
    { text: "Created the harvest session." },
    { text: "Harvest acknowledged." },
  );
  await submit(page, "Use another session for the fruit count.");
  const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
  await expect(allow).toBeVisible();
  expect(sockets()).toEqual([server.pid + ".sock"]);
  expect(api.requests).toHaveLength(2);
  await allow.click();
  await expect(replies(page).last()).toContainText("Created the harvest session.");
  const child = await shared.attach(server.pid);
  expect(child.session).not.toBe(server.session);
  await expect.poll(() => api.requests.length).toBe(4);
  const childRequest = api.requests.find((request) =>
    JSON.stringify(request.messages[0]?.content).includes(childPrompt),
  );
  expect(childRequest).toBeDefined();
  expect(childRequest!.tools).not.toContainEqual(expect.objectContaining({ name: "StartSession" }));
  expect(childRequest!.tools).not.toContainEqual(expect.objectContaining({ name: "delegate_task" }));
  const panel = dialog(page, "/tasks");
  const attach = panel.getByRole("button", { name: "Attach to " + child.session, exact: true });
  const stop = panel.getByRole("button", { name: "Stop session " + child.session, exact: true });
  const tasks = async () => {
    await submit(page, "/tasks ");
    await expect(attach).toBeVisible();
    await expect(panel.locator("pre")).toContainText(child.session + " · working · Bartlett harvest");
  };
  return { ...source, child, childRequest: childRequest!, panel, attach, stop, tasks, sockets };
}

test("AUTO-01: a model cannot set delegate_task permissions", async ({ shared }) => {
  const { page, server } = await openSource(shared);
  shared.model.replies.push(
    {
      tool: {
        id: "invalid-mode",
        name: "delegate_task",
        input: { title: "Test", task: "Report", mode: "full-access" },
      },
    },
    { text: "Permission change rejected." },
  );
  await submit(page, "Check the task parameters.");
  await expect(replies(page).last()).toContainText("Permission change rejected.");
  expect(shared.model.received("only the parameters its schema lists")).toBe(true);
  expect(readdirSync(join(shared.home, ".agents", "serve")).filter((name) => name.endsWith(".sock"))).toEqual([
    server.pid + ".sock",
  ]);
});

test("AUTO-01: delegate_task preserves the parent's ask mode", async ({ shared }) => {
  const release = pendingChild(shared);
  try {
    const { child } = await startSession(shared, undefined, true);
    const client = await child.managed();
    const mode = () =>
      client.lines.flatMap((line) => line.update?.configOptions ?? []).find((option) => option.id === "mode");
    await expect.poll(() => mode()?.currentValue).toBe("ask");
    expect(mode()?.options?.map((option) => option.value)).toEqual(["ask", "plan"]);
  } finally {
    release();
  }
});

const cwdOf = (home: string, pid: number) =>
  realpathSync(JSON.parse(readFileSync(join(home, ".agents", "peers", pid + ".json"), "utf8")).cwd);
const seed = (shared: Shared) =>
  execFileSync(
    "git",
    ["-c", "user.name=Test", "-c", "user.email=test@example.org", "commit", "--allow-empty", "-m", "Seed"],
    { cwd: shared.cwd, env: shared.env },
  );

test("AUTO-01: delegate_task runs the child on another provider's model in its own worktree, with its own composer", async ({
  shared,
}) => {
  seedPrefs(shared.home, { threadGroupsEnabled: true });
  seed(shared);
  // A second provider at another address, which passes its requests on to the scripted one and remembers their models.
  const asked: string[] = [];
  const other = createServer(async (request, response) => {
    const chunks: Buffer[] = [];
    for await (const chunk of request) chunks.push(chunk);
    const body = Buffer.concat(chunks);
    asked.push(JSON.parse(body.toString()).model);
    const answer = await fetch(shared.model.url + request.url, { method: "POST", body });
    response.writeHead(answer.status, { "content-type": answer.headers.get("content-type") ?? "text/plain" });
    for await (const chunk of answer.body!) response.write(chunk);
    response.end();
  });
  await new Promise<void>((done) => other.listen(0, "127.0.0.1", done));
  const file = join(shared.home, ".agents", "settings.json");
  const settings = JSON.parse(readFileSync(file, "utf8"));
  settings.custom_providers.push({
    name: "orchard",
    base_url: `http://127.0.0.1:${(other.address() as AddressInfo).port}`,
    api: "anthropic",
    models: [{ id: "third", context_window: 200000, max_tokens: 8192 }],
  });
  writeFileSync(file, JSON.stringify(settings));
  const release = pendingChild(shared);
  try {
    const { page, id, server, child, childRequest, tasks, attach } = await startSession(
      shared,
      "bartlett",
      true,
      "orchard/third",
    );
    expect(childRequest.model).toBe("third");
    expect(asked.every((model) => model === "third") && asked.length > 0).toBe(true);
    expect(shared.model.requests.filter(({ model }) => model === "first")).toHaveLength(3);
    expect(cwdOf(shared.home, child.pid)).toBe(realpathSync(join(shared.cwd, ".agents", "worktrees", "bartlett")));
    expect(cwdOf(shared.home, server.pid)).toBe(realpathSync(shared.cwd));
    await tasks();
    await attach.click();
    await expect(replies(page)).toHaveText([/The Bartlett report is in progress/]);
    const childId = await chat(page).getAttribute("data-thread");
    expect(childId).not.toBe(id);
    expect(sidebarOf(shared.home, childId!).group).toBe(sidebarOf(shared.home, id).group);
    // It keeps its parent's mode without passing for a thread that was moved here, whose limit a person can lift.
    await expect(page.getByText("moved here with limited access")).toHaveCount(0);
    // Its own composer reaches the child alone, and what the child wants to run is asked here.
    release();
    await expect(chat(page).getByRole("button", { name: "Stop", exact: true })).toHaveCount(0);
    const parentTurns = server.history().length;
    const count = (id: string) => ({ tool: { id, name: "Bash", input: { command: "touch counted" } } });
    shared.model.scriptChild(childPrompt, count("first"), count("second"), { text: "Counted." });
    await submit(page, "Count them now.");
    const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
    await expect(allow).toBeVisible();
    expect(existsSync(join(cwdOf(shared.home, child.pid), "counted"))).toBe(false);
    expect(server.history().some((message) => JSON.stringify(message).includes("Count them now."))).toBe(false);
    expect(server.history().length).toBeGreaterThanOrEqual(parentTurns);
    await chat(page).getByRole("button", { name: "Reject", exact: true }).click();
    await expect(allow).toHaveCount(0);
    await submit(page, "Count them after all.");
    await allow.click();
    await expect(replies(page).last()).toContainText("Counted.");
    expect(existsSync(join(cwdOf(shared.home, child.pid), "counted"))).toBe(true);
  } finally {
    release();
    other.close();
    other.closeAllConnections();
  }
});

test("StartSession isolates a child in its requested Git worktree", async ({ shared }) => {
  const git = (cwd: string, ...args: string[]) =>
    execFileSync("git", args, { cwd, env: shared.env, encoding: "utf8" }).trim();
  seed(shared);
  const release = pendingChild(shared);
  try {
    const { child, server } = await startSession(shared, "orchard");
    const checkout = cwdOf(shared.home, child.pid);
    expect(checkout).toBe(realpathSync(join(shared.cwd, ".agents", "worktrees", "orchard")));
    expect(cwdOf(shared.home, server.pid)).toBe(realpathSync(shared.cwd));
    expect(git(checkout, "branch", "--show-current")).toBe("worktree-orchard");
    expect(git(shared.cwd, "branch", "--show-current")).toBe("main");
    expect(git(checkout, "rev-parse", "HEAD")).toBe(git(shared.cwd, "rev-parse", "HEAD"));
  } finally {
    release();
  }
});

test("/back without a starter preserves the original session and gives the same reason as the terminal", async ({
  shared,
}) => {
  const { page, id, server } = await openSource(shared);
  const before = server.history();
  const reason = "No session started this one.";
  await submit(page, "/back ");
  await expect(chat(page).getByRole("alert")).toContainText(reason);
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  expect((await input(page).inputValue()).trimEnd()).toBe("/back");
  server.terminal.prompt("/back ");
  await expect.poll(server.terminal.screen).toContain(reason);
  expect(server.history()).toEqual(before);
  expect(shared.model.requests).toHaveLength(1);
});

test("/tasks opens the StartSession child and /back returns to the same parent until that process ends", async ({
  shared,
}) => {
  const release = pendingChild(shared);
  try {
    const { page, server, id, child, tasks, panel, attach, sockets } = await startSession(shared);
    const visit = async () => {
      await tasks();
      await capture(page, "tasks-child");
      await expect(attach).toBeVisible();
      await expect(panel.getByRole("group", { name: "Session " + child.session, exact: true })).toBeFocused();
      await page.keyboard.press("Enter");
      await expect(panel).toHaveCount(0);
      await expect(chat(page)).not.toHaveAttribute("data-thread", id);
      await expect(prompts(page)).toHaveText([/Count this season's Bartlett pears\./]);
      await expect(replies(page)).toHaveText([/The Bartlett report is in progress\./]);
      return chat(page).getAttribute("data-thread");
    };
    const parentHistory = server.history();
    const childId = await visit();
    await submit(page, "/back ");
    await expect(chat(page)).toHaveAttribute("data-thread", id);
    await expect(replies(page).last()).toContainText("Created the harvest session.");
    expect(server.history()).toEqual(parentHistory);
    expect(await visit()).toBe(childId);
    server.terminal.prompt("/quit ");
    await expect.poll(sockets).toEqual([child.pid + ".sock"]);
    const reason = "The session that started this one no longer runs on this computer.";
    await submit(page, "/back ");
    await expect(chat(page).getByRole("alert")).toContainText(reason);
    await expect(chat(page)).toHaveAttribute("data-thread", childId!);
    expect((await input(page).inputValue()).trimEnd()).toBe("/back");
    expect(sockets()).toEqual([child.pid + ".sock"]);
    await capture(page, "back-ended");
    expect(shared.model.requests).toHaveLength(4);
    expect(shared.model.received("/back")).toBe(false);
  } finally {
    release();
  }
});

test("/tasks requires confirmation to stop a StartSession child and leaves the parent running", async ({ shared }) => {
  const release = pendingChild(shared);
  try {
    const { page, server, id, child, tasks, panel, stop, sockets } = await startSession(shared);
    const field = input(page);
    await field.press("ArrowDown");
    const sessions = page.getByRole("button", { name: "Sessions · 1", exact: true });
    await expect(sessions).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(panel.getByRole("group", { name: "Session " + child.session, exact: true })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(field).toBeFocused();
    const ask = async () => {
      await tasks();
      await stop.click();
      await expect(panel.locator("pre")).toContainText(
        "Stop session " + child.session + " and interrupt its running work?",
      );
    };
    await ask();
    await page.keyboard.press("Escape");
    await expect(panel).toHaveCount(0);
    expect(sockets().sort()).toEqual([server.pid + ".sock", child.pid + ".sock"].sort());
    await ask();
    await capture(page, "tasks-confirm-stop");
    await panel.getByRole("button", { name: "Stop session", exact: true }).click();
    await expect(panel.locator("pre")).toHaveText("Stopped session " + child.session + ".");
    await expect.poll(sockets).toEqual([server.pid + ".sock"]);
    await panel.getByRole("button", { name: "Back to tasks" }).click();
    await expect(panel.locator("pre")).toHaveText("No background tasks yet.");
    await expect(stop).toHaveCount(0);
    await panel.getByRole("button", { name: "Done" }).click();
    await expect(chat(page)).toHaveAttribute("data-thread", id);
    expect(existsSync(join(shared.home, ".agents", "sessions", child.session + ".jsonl"))).toBe(true);
    expect(readFileSync(join(shared.home, ".agents", "sessions", child.session + ".jsonl"), "utf8")).toContain(
      childPrompt,
    );
    expect(shared.model.received("Stop session " + child.session + " and interrupt")).toBe(false);
  } finally {
    release();
  }
});

test("BAR-29 /tasks inspects and cancels a schedule without affecting a running agent, then stops the agent", async ({
  shared,
}) => {
  const { page, id, server } = await openSource(shared);
  const { model } = shared;
  const panel = dialog(page, "/tasks");
  const text = panel.locator("pre");
  const tasks = async () => {
    await submit(page, "/tasks ");
    await expect(panel).toBeVisible();
  };
  const action = (name: string) => panel.getByRole("button", { name, exact: true });
  await tasks();
  await expect(text).toHaveText("No background tasks yet.");
  await action("Done").click();
  const field = input(page);
  const background = page.getByRole("group", { name: "Background work", exact: true });
  await field.press("ArrowDown");
  await expect(field).toBeFocused();
  await expect(background).toHaveCount(0);
  const schedule = "Count pears after the growing season.";
  const release = pendingChild(shared);
  try {
    model.replies.push(
      { tool: { id: "schedule", name: "CronCreate", input: { cron: "0 0 31 2 *", prompt: schedule } } },
      {
        tool: {
          id: "agent",
          name: "Agent",
          input: { description: "Harvest report", prompt: childPrompt, run_in_background: true },
        },
      },
      { text: "Started both jobs." },
      { text: "The job stopped." },
    );
    await submit(page, "Schedule a fruit count and start a local background worker.");
    const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
    await expect(allow).toBeVisible();
    await allow.click();
    await expect(replies(page).last()).toContainText("Started both jobs.");
    await expect
      .poll(() => model.requests.some((request) => JSON.stringify(request.messages[0]?.content).includes(childPrompt)))
      .toBe(true);
    await byAttention(page);
    await unfold(page.getByTestId("sidebar-working-shelf-toggle"));
    await expect(page.locator(`[data-session="${id}"]`)).toHaveAttribute("data-section", "working");
    const before = server.history();
    await field.press("ArrowUp");
    await expect(field).toHaveValue("Schedule a fruit count and start a local background worker.");
    await field.press("ArrowDown");
    await expect(field).toHaveValue("");
    await expect(field).toBeFocused();
    await expect(background).toHaveCount(0);
    await field.press("ArrowDown");
    const agents = background.getByRole("button", { name: "Agents · 1", exact: true });
    const scheduled = background.getByRole("button", { name: "Scheduled · 1", exact: true });
    await expect(agents).toBeFocused();
    await page.keyboard.press("ArrowUp");
    await expect(field).toBeFocused();
    await field.press("ArrowDown");
    await expect(agents).toBeFocused();
    for (const key of ["ArrowRight", "ArrowLeft", "ArrowDown", "ArrowUp"]) {
      await page.keyboard.press(key);
      await expect(key === "ArrowRight" || key === "ArrowDown" ? scheduled : agents).toBeFocused();
    }
    await page.keyboard.press("Escape");
    await expect(field).toBeFocused();
    await expect(background).toHaveCount(0);
    await field.press("ArrowDown");
    await expect(agents).toBeFocused();
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("Enter");
    await expect(panel.getByRole("group", { name: "Schedule cr-1", exact: true })).toBeFocused();
    await expect(panel.getByRole("tab", { name: "Schedule", exact: true })).toHaveAttribute("aria-selected", "true");
    await page.keyboard.press("Escape");
    await expect(field).toBeFocused();
    expect(server.history()).toEqual(before);
    await tasks();
    const worker = panel.getByRole("group", { name: "Agent sa-1", exact: true });
    const job = panel.getByRole("group", { name: "Schedule cr-1", exact: true });
    await expect(worker.locator("pre")).toContainText("sa-1 Harvest report");
    await expect(job.locator("pre")).toContainText("cr-1");
    await expect(worker.getByRole("button", { name: "Stop sa-1", exact: true })).toBeEnabled();
    await expect(worker.getByRole("button", { name: "Cancel cr-1", exact: true })).toHaveCount(0);
    await expect(job.getByRole("button", { name: "Cancel cr-1", exact: true })).toBeEnabled();
    await capture(page, "tasks-jobs");
    const terminal = server.terminal;
    for (const key of ["Down", "Up", "Down", "Esc", "Down", "Right", "Left", "Right", "Enter"]) terminal.key(key);
    await expect.poll(terminal.screen).toContain("x to cancel");
    terminal.key("Left");
    await expect.poll(terminal.screen).toContain("enter to view");
    terminal.key("Esc");
    await expect(worker).toBeFocused();
    for (const key of ["Tab", "Shift+Tab", "ArrowRight", "ArrowLeft", "Tab"]) {
      await page.keyboard.press(key);
      const agent = key === "ArrowLeft" || key === "Shift+Tab";
      await expect(agent ? worker : job).toBeFocused();
      await expect(agent ? job : worker).toHaveCount(0);
      await expect(panel.getByRole("tab", { name: agent ? "Agent" : "Schedule", exact: true })).toHaveAttribute(
        "aria-selected",
        "true",
      );
    }
    await page.keyboard.press("Enter");
    await expect(action("Back to tasks")).toBeVisible();
    await expect(text).toContainText(schedule);
    await action("Back to tasks").click();
    await expect(worker).toBeFocused();
    await page.keyboard.press("ArrowRight");
    await expect(job).toBeFocused();
    await page.keyboard.press("x");
    await expect(job).toHaveCount(0);
    await expect(text).not.toContainText("cr-1");
    await expect(action("Stop sa-1")).toBeVisible();
    await action("View agent sa-1").click();
    await expect(text).toContainText(childPrompt);
    await action("Back to tasks").click();
    await action("Stop sa-1").click();
    await expect(text).toContainText(/stopped/i);
    await expect(action("Stop sa-1")).toHaveCount(0);
    await action("View agent sa-1").click();
    await expect(text).toContainText("Stopped by request.");
    await expect(text).not.toContainText(/failed|Error:/i);
    await action("Done").click();
    await expect(chat(page)).toHaveAttribute("data-thread", id);
    expect(model.received("Back to tasks")).toBe(false);
  } finally {
    release();
  }
});

test("BAR-61 attaching a StartSession child places it in the source group", async ({ shared }) => {
  seedPrefs(shared.home, { threadGroupsEnabled: true });
  const release = pendingChild(shared);
  try {
    const { page, id, tasks, attach } = await startSession(shared);
    await tasks();
    await attach.click();
    await expect(replies(page)).toHaveText([/The Bartlett report is in progress/]);
    const childId = await chat(page).getAttribute("data-thread");
    expect(childId).not.toBe(id);
    await expect.poll(() => sidebarOf(shared.home, id).group).toBeTruthy();
    expect(sidebarOf(shared.home, childId!).group).toBe(sidebarOf(shared.home, id).group);
  } finally {
    release();
  }
});

test("PKEY-22: shell output arrows select an adjacent shell and Escape returns to the list", async ({ shared }) => {
  const { page } = await openSource(shared);
  const runner = process.execPath.replaceAll("\\", "/").replaceAll("'", "'\\''");
  for (const id of ["one", "two"]) {
    const command = `'${runner}' -e 'console.log("result-${id}");setTimeout(()=>{},45000)'`;
    shared.model.replies.push(
      { tool: { id, name: "Bash", input: { command, description: "Report " + id, run_in_background: true } } },
      { text: "Running " + id + "." },
    );
    await submit(page, "Run " + id + ".");
    await chat(page).getByRole("button", { name: "Allow once", exact: true }).click();
    await expect(replies(page).last()).toContainText("Running " + id + ".");
  }
  const field = input(page);
  await field.fill("Unsent draft");
  await field.press("ArrowDown");
  await expect(field).toHaveValue("Unsent draft");
  await field.fill("");
  await field.press("ArrowDown");
  await expect(page.getByRole("button", { name: "Shells · 2", exact: true })).toBeFocused();
  await page.keyboard.press("Enter");
  const panel = dialog(page, "/tasks");
  const terminal = (n: number) => panel.getByRole("group", { name: "Terminal bt-" + n, exact: true });
  await expect(terminal(1)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(field).toBeFocused();
  await submit(page, "/tasks ");
  await expect(terminal(1)).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(terminal(2)).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(terminal(1)).toBeFocused();
  await page.keyboard.press("Enter");
  const log = panel.locator("pre");
  await expect(log).toHaveCount(1);
  await expect(log).toContainText("result-one");
  await page.keyboard.press("ArrowRight");
  await expect(log).toContainText("result-two");
  await page.keyboard.press("ArrowLeft");
  await expect(log).toContainText("result-one");
  await page.keyboard.press("Escape");
  await expect(terminal(1)).toBeFocused();
});

test("TOOL-17 session schedules share CronCreate, CronList and cancellation with Settings", async ({ shared }) => {
  const { page } = await openSource(shared);
  const { model } = shared;
  const prompt = "Count the pears after the growing season.";
  model.replies.push(
    { tool: { id: "schedule", name: "CronCreate", input: { cron: "0 0 31 2 *", prompt } } },
    { tool: { id: "inspect", name: "CronList", input: {} } },
    { text: "Created the schedule." },
    { tool: { id: "after", name: "CronList", input: {} } },
    { text: "Checked the schedule." },
  );
  await submit(page, "Schedule a fruit count.");
  const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
  await expect(async () => {
    if (await allow.isVisible()) await allow.click();
    await expect(replies(page).last()).toContainText("Created the schedule.", { timeout: 500 });
  }).toPass({ timeout: 15000 });
  expect(model.received("cr-1  0 0 31 2 * recurring")).toBe(true);
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Scheduled tasks", exact: true })
    .click();
  const schedules = settings.getByRole("region", { name: "Session schedules" });
  await schedules.getByRole("button", { name: "Show schedules" }).click();
  await expect(schedules).toContainText("0 0 31 2 * recurring");
  await schedules.getByRole("button", { name: "View cr-1" }).click();
  await expect(schedules).toContainText(prompt);
  await schedules.getByRole("button", { name: "Cancel cr-1" }).click();
  await expect(schedules).toContainText("No scheduled prompts");
  await page.keyboard.press("Escape");
  await expect(settings).toBeHidden();
  await submit(page, "Check the list again.");
  await expect(async () => {
    if (await allow.isVisible()) await allow.click();
    await expect(replies(page).last()).toContainText("Checked the schedule.", { timeout: 500 });
  }).toPass({ timeout: 15000 });
  expect(model.received("No scheduled tasks.")).toBe(true);
});

test("TOOL-17 a one-time cron wakes an idle process at the next local minute", async ({ shared }) => {
  test.setTimeout(105000);
  const { page } = await openSource(shared);
  const { model } = shared;
  model.replies.push(
    {
      tool: {
        id: "minute",
        name: "CronCreate",
        input: { cron: "* * * * *", prompt: "Inspect pear tree 243", recurring: false },
      },
    },
    { text: "Waiting for the local minute." },
    { tool: { id: "empty", name: "CronList", input: {} } },
    { text: "Finished the one-time reminder." },
  );
  await submit(page, "Schedule a one-time reminder.");
  const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
  await expect(async () => {
    if (await allow.isVisible()) await allow.click();
    await expect(replies(page).last()).toContainText("Waiting for the local minute.", { timeout: 500 });
  }).toPass({ timeout: 15000 });
  await expect
    .poll(() => model.received("Scheduled task cr-1 is due: Inspect pear tree 243"), { timeout: 70000 })
    .toBe(true);
  await expect(async () => {
    if (await allow.isVisible()) await allow.click();
    await expect(replies(page).last()).toContainText("Finished the one-time reminder.", { timeout: 500 });
  }).toPass({ timeout: 15000 });
  expect(model.received("No scheduled tasks.")).toBe(true);
});

/** A shell command whose child process appends to `file` until something ends it. */
function heartbeat(file: string) {
  const quote = (path: string) => path.replaceAll("\\", "/").replaceAll("'", "'\\''");
  return `'${quote(process.execPath)}' -e 'setInterval(()=>require("fs").appendFileSync("${quote(file)}","x"),100)'; echo ended`;
}

async function silent(file: string) {
  const before = statSync(file).size;
  await delay(1000);
  return statSync(file).size === before;
}

/** Allows every call the turn asks for until its last reply shows. */
async function allowUntil(page: Page, answer: string) {
  const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
  await expect(async () => {
    if (await allow.isVisible()) await allow.click();
    await expect(replies(page).last()).toContainText(answer, { timeout: 500 });
  }).toPass({ timeout: 30000 });
}

test("TOOL-16 TaskStop ends a shell, an agent, a workflow and a session and shows each final state", async ({
  shared,
}) => {
  test.setTimeout(90000);
  const settings = join(shared.home, ".agents", "settings.json");
  writeFileSync(settings, JSON.stringify({ ...JSON.parse(readFileSync(settings, "utf8")), expand_tools: true }));
  const git = (cwd: string, ...args: string[]) =>
    execFileSync("git", args, { cwd, env: shared.env, encoding: "utf8" }).trim();
  git(shared.cwd, "-c", "user.name=Test", "-c", "user.email=test@example.org", "commit", "--allow-empty", "-m", "Seed");
  const { page, server } = await openSource(shared, { trustProject: true });
  const { model } = shared;
  const beat = join(shared.home, "beat");
  const plums = "Count the plums in the shed.";
  const quinces = "Count the quinces by the gate.";
  let release!: () => void;
  const wait = new Promise<void>((ready) => (release = ready));
  model.scriptChild(childPrompt, { text: "Working.", wait }, { text: "Eleven pears after the restart." });
  model.scriptChild(plums, { text: "Working.", wait });
  model.scriptChild(quinces, { text: "Working.", wait });
  const script = `export const meta = { name: 'shed-count', description: 'Count plums.' }\nreturn await agent('${plums}', {label: 'Plums'})`;
  const calls: [string, string, object][] = [
    ["shell", "Bash", { command: heartbeat(beat), description: "Heartbeat", run_in_background: true }],
    ["agent", "Agent", { description: "Pears", prompt: childPrompt, run_in_background: true }],
    ["flow", "Workflow", { script }],
    ["session", "StartSession", { title: "Gate", prompt: quinces, worktree: "gate" }],
  ];
  try {
    model.replies.push(...calls.map(([id, name, input]) => ({ tool: { id, name, input } })), { text: "All four run." });
    await submit(page, "Start all four counts.");
    await allowUntil(page, "All four run.");
    const asked = (prompt: string) =>
      model.requests.some((request) => JSON.stringify(request.messages[0]?.content).includes(prompt));
    for (const prompt of [childPrompt, plums, quinces]) await expect.poll(() => asked(prompt)).toBe(true);
    await expect.poll(() => existsSync(beat)).toBe(true);
    const child = await shared.attach(server.pid);
    const checkout = join(shared.cwd, ".agents", "worktrees", "gate");

    const stop = (id: string) => ({ tool: { id: "stop-" + id, name: "TaskStop", input: { task_id: id } } });
    model.replies.push(stop("bt-1"), stop("sa-1"), stop("wf-1"), stop(child.session), { text: "Stopped all four." });
    await submit(page, "Stop them all.");
    await allowUntil(page, "Stopped all four.");
    for (const state of [
      'Killed bt-1 "Heartbeat"',
      "Stopped sa-1 Pears stopped: 0 tool calls",
      "Stopped wf-1 (shed-count) and its agents: stopped · 0/1 agents",
      `Stopped session ${child.session}. It stays saved, with its worktree and branch`,
    ]) {
      expect(model.received(JSON.stringify(state).slice(1, -1))).toBe(true);
      await expect(chat(page)).toContainText(state);
    }
    await capture(page, "task-stop");
    expect(await silent(beat)).toBe(true);
    expect(git(checkout, "branch", "--show-current")).toBe("worktree-gate");
    expect(readFileSync(join(shared.home, ".agents", "sessions", child.session + ".jsonl"), "utf8")).toContain(quinces);
    await submit(page, "/tasks ");
    const panel = dialog(page, "/tasks");
    await expect(panel.getByRole("group", { name: "Agent sa-1", exact: true })).toBeVisible();
    await expect(panel.getByRole("button", { name: /^Stop / })).toHaveCount(0);
    // Windows ends a process without its own cleanup; the list above then drops the socket it left.
    const sockets = () => readdirSync(join(shared.home, ".agents", "serve")).filter((name) => name.endsWith(".sock"));
    await expect.poll(sockets).toEqual([server.pid + ".sock"]);
    await panel.getByRole("button", { name: "Done" }).click();

    model.replies.push(
      { tool: { id: "resume", name: "SendMessage", input: { to: "sa-1", message: "Continue the count." } } },
      { text: "Asked it to continue." },
      { text: "The restarted count arrived." },
    );
    await submit(page, "Continue the pears.");
    await allowUntil(page, "The restarted count arrived.");
    expect(model.received("Eleven pears after the restart.")).toBe(true);
    const resumed = model.requests.findLast((request) =>
      JSON.stringify(request.messages[0]?.content).includes(childPrompt),
    );
    expect(JSON.stringify(resumed?.messages)).toContain("Continue the count.");
  } finally {
    release();
  }
});

test("TOOL-16 the stop button in /tasks ends a shell together with its child process", async ({ shared }) => {
  const { page } = await openSource(shared, { trustProject: true });
  const beat = join(shared.home, "beat");
  shared.model.replies.push(
    {
      tool: {
        id: "shell",
        name: "Bash",
        input: { command: heartbeat(beat), description: "Heartbeat", run_in_background: true },
      },
    },
    { text: "The shell runs." },
    { text: "The shell ended." },
  );
  await submit(page, "Start the heartbeat.");
  await allowUntil(page, "The shell runs.");
  await expect.poll(() => existsSync(beat)).toBe(true);
  await submit(page, "/tasks ");
  const panel = dialog(page, "/tasks");
  await panel.getByRole("button", { name: "Stop bt-1", exact: true }).click();
  await expect(panel).toContainText("bt-1 · killed · Heartbeat");
  await expect(panel.getByRole("button", { name: "Stop bt-1", exact: true })).toHaveCount(0);
  expect(await silent(beat)).toBe(true);
});
