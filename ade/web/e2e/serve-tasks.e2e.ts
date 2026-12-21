import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { capture, chat, dialog, input, openSource, prompts, replies, submit } from "./serve-command-fixture";
import { expect, test, type Shared } from "./serve-fixture";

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

async function startSession(shared: Shared) {
  const source = await openSource(shared);
  const { page, server } = source;
  const { home, model } = shared;
  const directory = join(home, ".agents", "serve");
  const sockets = () => readdirSync(directory).filter((name) => name.endsWith(".sock"));
  model.replies.push(
    { tool: { id: "start-bartlett", name: "StartSession", input: { prompt: childPrompt, title: "Bartlett harvest" } } },
    { text: "Created the harvest session." },
    { text: "Harvest acknowledged." },
  );
  await submit(page, "Use another session for the fruit count.");
  const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
  await expect(allow).toBeVisible();
  expect(sockets()).toEqual([server.pid + ".sock"]);
  expect(model.requests).toHaveLength(2);
  await allow.click();
  await expect(replies(page).last()).toContainText("Created the harvest session.");
  const child = await shared.attach(server.pid);
  expect(child.session).not.toBe(server.session);
  await expect.poll(() => model.requests.length).toBe(4);
  const childRequest = model.requests.find((request) =>
    JSON.stringify(request.messages[0]?.content).includes(childPrompt),
  );
  expect(childRequest).toBeDefined();
  expect(childRequest!.tools).not.toContainEqual(expect.objectContaining({ name: "StartSession" }));
  const panel = dialog(page, "/tasks");
  const attach = panel.getByRole("button", { name: "Attach to " + child.session, exact: true });
  const stop = panel.getByRole("button", { name: "Stop session " + child.session, exact: true });
  const tasks = async () => {
    await submit(page, "/tasks ");
    await expect(attach).toBeVisible();
    await expect(panel.locator("pre")).toContainText(child.session + " · working · Bartlett harvest");
  };
  return { ...source, child, panel, attach, stop, tasks, sockets };
}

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
      await attach.click();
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

test("/tasks inspects and cancels a schedule without affecting a running agent, then stops the agent", async ({
  shared,
}) => {
  const { page, id } = await openSource(shared);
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
    await tasks();
    const worker = panel.getByRole("group", { name: "Agent sa-1", exact: true });
    const job = panel.getByRole("group", { name: "Schedule cr-1", exact: true });
    await expect(worker.locator("pre")).toContainText("sa-1 Harvest report");
    await expect(job.locator("pre")).toContainText("cr-1");
    await expect(worker.getByRole("button", { name: "Stop sa-1", exact: true })).toBeEnabled();
    await expect(worker.getByRole("button", { name: "Cancel cr-1", exact: true })).toHaveCount(0);
    await expect(job.getByRole("button", { name: "Cancel cr-1", exact: true })).toBeEnabled();
    await capture(page, "tasks-jobs");
    await action("View schedule cr-1").click();
    await expect(action("Back to tasks")).toBeVisible();
    await expect(text).toContainText(schedule);
    await action("Back to tasks").click();
    await action("Cancel cr-1").click();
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
