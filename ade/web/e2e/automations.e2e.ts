// Scheduled tasks, webhook tasks and workflows in the built app, on a home of its own: what the pages write lands
// under `<home>/.agents/app/automations` and nowhere else, a task's run is a session of the fake agent, the webhook
// listener is off until its switch is turned and then answers on 127.0.0.1 only. Nothing here waits for a clock:
// when a task is due is covered by the engine's tests, which move the clock themselves.
import {
  mkdirSync,
  symlinkSync,
  existsSync,
  writeFileSync,
  unlinkSync,
  readFileSync,
  readdirSync,
  statSync,
} from "node:fs";
import { request } from "node:http";
import { join, resolve, dirname } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";

const fakeAgent = () => [process.env.ADE_APP!, "--fake-agent"];
const FAST = { ADE_FAKE_CHUNKS: "3", ADE_FAKE_RATE: "1000" };

const automations = (home: string) => join(home, ".agents", "app", "automations");
const saved = <T>(home: string, file: string) => JSON.parse(readFileSync(join(automations(home), file), "utf8")) as T;

type Answer = { status: number; body: string };

/** A request as another program on this computer sends it; `fetch` would add headers of its own. */
function send(url: string, body: string, headers: Record<string, string> = {}, method = "POST") {
  return new Promise<Answer>((resolve, reject) => {
    const sent = request(url, { method, headers: { "Content-Type": "application/json", ...headers } }, (answer) => {
      let text = "";
      answer.on("data", (chunk) => (text += chunk));
      answer.on("end", () => resolve({ status: answer.statusCode ?? 0, body: text }));
    });
    sent.on("error", reject);
    sent.end(body);
  });
}

async function openSettings(page: import("@playwright/test").Page, title: string) {
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: title, exact: true })
    .click();
  return settings;
}

test("a task made on its page is kept under the app's data folder and runs in a session of its own", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: fakeAgent() }]);
  const app = await launch(home, FAST);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  expect(existsSync(join(automations(home), "tasks.json")), "nothing is written before the user makes anything").toBe(
    false,
  );

  const settings = await openSettings(app.page, "Scheduled tasks");
  await expect(settings.getByText("No tasks yet.")).toBeVisible();
  await expect(settings.getByRole("switch", { name: "Receive webhooks on this computer" })).toHaveAttribute(
    "aria-checked",
    "false",
  );

  await settings.getByRole("button", { name: "New task" }).click();
  const dialog = app.page.getByRole("dialog", { name: "New task" });
  await dialog.getByRole("button", { name: "Add task" }).click();
  await expect(dialog.locator('[aria-hidden="true"]').filter({ hasText: "Give the task a name." })).toBeVisible();
  await dialog.getByLabel("Name").fill("Morning check");
  await dialog.getByLabel("Prompt").fill("Say what changed since yesterday.");
  await dialog.getByRole("button", { name: "Mon", exact: true }).click();
  await dialog.getByRole("button", { name: "Add task" }).click();
  await expect(dialog).toHaveCount(0);

  const row = settings.getByRole("group", { name: "Morning check" });
  await expect(row).toContainText("Mon at 09:00");
  await expect(row).toContainText(/Next in /);
  type Task = { id: string; title: string; enabled: boolean; trigger: unknown; command: string[] };
  const [task] = saved<Task[]>(home, "tasks.json");
  expect(task).toMatchObject({
    title: "Morning check",
    enabled: true,
    trigger: { type: "fixed_time", time_of_day: "09:00", weekdays: [1] },
    command: fakeAgent(),
  });
  if (process.platform !== "win32") {
    expect(statSync(automations(home)).mode & 0o077, "the folder is the user's alone").toBe(0);
    expect(statSync(join(automations(home), "tasks.json")).mode & 0o077).toBe(0);
  }

  await row.getByRole("button", { name: "Run now" }).click();
  const runs = row.getByRole("list", { name: "Runs of Morning check" });
  await expect(runs.getByRole("listitem")).toHaveCount(1);
  await expect(runs.getByRole("listitem")).toContainText("Done", { timeout: 20_000 });
  await expect(row).toContainText("Last run done");
  await runs.getByRole("button", { name: "Open session" }).click();
  await expect(settings).toHaveCount(0);
  await expect(app.page.getByTestId("chat")).not.toHaveAttribute("data-thread", "a");
  await expect(app.page.getByTestId("chat").locator('[data-row="user"]').first()).toContainText(
    "Say what changed since yesterday.",
  );
  await expect(app.page.locator("header.window-titlebar h2")).toHaveText("Morning check");

  // Pausing and deleting are written at once.
  const again = await openSettings(app.page, "Scheduled tasks");
  const kept = again.getByRole("group", { name: "Morning check" });
  await kept.getByRole("switch", { name: "Morning check enabled" }).click();
  await expect(kept).toContainText("Paused");
  expect(saved<Task[]>(home, "tasks.json")[0]!.enabled).toBe(false);
  await kept.getByRole("switch", { name: "Morning check enabled" }).click();
  await expect(kept).toContainText(/Next in /);
  await kept.getByRole("button", { name: "Edit" }).click();
  const edit = app.page.getByRole("dialog", { name: "Edit Morning check" });
  await edit.getByLabel("Prompt").fill("Summarize this week's changes.");
  await edit.getByRole("button", { name: "Save task" }).click();
  await expect(edit).toHaveCount(0);
  expect(saved<Task[]>(home, "tasks.json")).toMatchObject([
    { id: task!.id, enabled: true, prompt: "Summarize this week's changes." },
  ]);
  await kept.getByRole("button", { name: "Delete" }).click();
  await app.page
    .getByRole("dialog", { name: "Delete Morning check?" })
    .getByRole("button", { name: "Delete task" })
    .click();
  await expect(again.getByText("No tasks yet.")).toBeVisible();
  expect(saved<Task[]>(home, "tasks.json")).toEqual([]);
  await app.quit();
});

test("CMD-91 the next run of a task moves once or is skipped, a past time is refused and the schedule goes on", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: fakeAgent() }]);
  const app = await launch(home, FAST);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  const trigger = { type: "fixed_time", time_of_day: "09:00", weekdays: [] };
  await invoke(app.page, "automation_task_save", {
    draft: {
      id: null,
      title: "Daily check",
      prompt: "Say what changed.",
      trigger,
      thread: null,
      thread_mode: "new_thread",
      send_mode: "queue",
      project: home,
      command: fakeAgent(),
      workflow: null,
      concurrency: null,
      secret: null,
    },
  });
  type Task = { id: string; next_run_at: number; trigger: unknown; run_count: number };
  const task = async () => ((await invoke(app.page, "automations_view")) as { tasks: Task[] }).tasks[0]!;
  const DAY = 86_400_000;
  const first = (await task()).next_run_at;
  const settings = await openSettings(app.page, "Scheduled tasks");
  const row = settings.getByRole("group", { name: "Daily check" });
  const upcoming = settings.getByRole("list", { name: "Upcoming runs" });
  const times = () =>
    upcoming.locator("time").evaluateAll((all) => all.map((one) => Date.parse(one.getAttribute("datetime")!)));
  await expect.poll(async () => (await times())[0]).toBe(first);
  await expect(upcoming.getByRole("listitem").first()).toContainText("Daily check");
  expect((await times()).length).toBeGreaterThanOrEqual(7);

  await row.getByRole("button", { name: "Postpone…" }).click();
  const dialog = app.page.getByRole("dialog", { name: "Postpone Daily check" });
  const time = dialog.getByLabel(/^New time/);
  await time.fill("2020-01-01T09:00");
  await dialog.getByRole("button", { name: "Postpone", exact: true }).click();
  await expect(dialog.locator('[aria-hidden="true"]').filter({ hasText: "Pick a time in the future." })).toBeVisible();
  expect((await task()).next_run_at, "a refused time changes nothing").toBe(first);
  // Two hours after the scheduled run, as a clock on this computer shows it.
  const moved = first + 7_200_000;
  await time.fill(
    await app.page.evaluate((at) => {
      const two = (value: number) => String(value).padStart(2, "0");
      const date = new Date(at);
      return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}T${two(date.getHours())}:${two(date.getMinutes())}`;
    }, moved),
  );
  await dialog.getByRole("button", { name: "Postpone", exact: true }).click();
  await expect(dialog).toHaveCount(0);
  expect(await task()).toMatchObject({ next_run_at: moved, trigger, run_count: 0 });
  await expect.poll(async () => (await times())[0]).toBe(moved);
  const after = (await times())[1]!;
  // A day with a clock change is an hour longer or shorter.
  expect(Math.abs(after - (first + DAY)), "the schedule itself did not move").toBeLessThanOrEqual(3_600_000);

  await row.getByRole("button", { name: "Skip next" }).click();
  await expect.poll(async () => (await task()).next_run_at).toBe(after);
  await expect.poll(async () => (await times())[0]).toBe(after);
  expect(await task()).toMatchObject({ trigger, run_count: 0 });
  await row.getByRole("switch", { name: "Daily check enabled" }).click();
  await expect(row.getByRole("button", { name: "Skip next" })).toBeDisabled();
  await expect(upcoming).toHaveCount(0);
  await app.quit();
});

test("the webhook listener is off until its switch is turned, answers on 127.0.0.1, and a request starts the task", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: fakeAgent() }]);
  const app = await launch(home, FAST);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");

  const settings = await openSettings(app.page, "Scheduled tasks");
  await settings.getByRole("button", { name: "New task" }).click();
  const dialog = app.page.getByRole("dialog", { name: "New task" });
  await dialog.getByLabel("Name").fill("On push");
  await dialog.getByLabel("Prompt").fill("Look at {{body.ref}} pushed by {{body.pusher}}.");
  await dialog.getByRole("combobox", { name: "Runs" }).click();
  await app.page.getByRole("option", { name: "Webhook" }).click();
  await expect(
    dialog.locator('[aria-hidden="true"]').filter({ hasText: "Filled from each request: body.ref, body.pusher." }),
  ).toBeVisible();
  await dialog.getByRole("button", { name: "Add task" }).click();
  await expect(dialog).toHaveCount(0);

  const row = settings.getByRole("group", { name: "On push" });
  await expect(row).toContainText("Webhooks are off.");
  type Address = { path: string; url: string | null; has_secret: boolean };
  type Task = { id: string };
  const id = saved<Task[]>(home, "tasks.json")[0]!.id;
  const off = (await invoke(app.page, "automation_webhook_address", { task: id })) as Address;
  expect(off.url, "no address while nothing listens").toBeNull();
  expect(off.path).toMatch(/^\/hooks\/[0-9a-f]{64}$/);
  expect(
    readFileSync(join(automations(home), "tasks.json"), "utf8"),
    "the address is not in the tasks file",
  ).not.toContain(off.path.slice("/hooks/".length));

  await settings.getByRole("switch", { name: "Receive webhooks on this computer" }).click();
  await expect(settings.getByText(/Listening at http:\/\/127\.0\.0\.1:\d+/)).toBeVisible();
  const { url } = (await invoke(app.page, "automation_webhook_address", { task: id })) as Address;
  expect(url).toMatch(/^http:\/\/127\.0\.0\.1:\d+\/hooks\/[0-9a-f]{64}$/);
  await expect(row.getByRole("button", { name: "Run now" })).toBeDisabled();
  await row.getByRole("button", { name: "Address" }).click();
  const address = app.page.getByRole("dialog", { name: "Address of On push" });
  await expect(address.getByText(url!, { exact: true })).toBeVisible();
  await address.getByRole("button", { name: "Done" }).click();

  // Refused without a word about whether the path exists.
  expect((await send(url!.replace(/[0-9a-f]{64}$/, "0".repeat(64)), "{}")).status).toBe(404);
  expect((await send(url!, "{}", {}, "GET")).status).toBe(405);
  expect((await send(url!, "{}", { Origin: "https://example.test" })).status, "a web page cannot call it").toBe(403);

  const accepted = await send(url!, JSON.stringify({ ref: "refs/heads/main", pusher: "$(whoami) @everyone" }), {
    Authorization: "Bearer secret-token-value",
  });
  expect(accepted.status).toBe(202);
  expect(JSON.parse(accepted.body)).toMatchObject({ status: "accepted" });

  await row.getByRole("button", { name: "Runs" }).click();
  const runs = row.getByRole("list", { name: "Runs of On push" });
  await expect(runs.getByRole("listitem")).toContainText("Webhook");
  await expect(runs.getByRole("listitem")).toContainText("Done", { timeout: 20_000 });

  await row.getByRole("button", { name: "Deliveries" }).click();
  const deliveries = app.page.getByRole("dialog", { name: "Deliveries to On push" });
  const first = deliveries.getByRole("listitem").first();
  await expect(first).toContainText("Accepted");
  await first.locator("summary").click();
  await expect(first).toContainText("refs/heads/main");
  await expect(first).toContainText("authorization: [redacted]");
  await expect(first).not.toContainText("secret-token-value");
  await deliveries.getByRole("button", { name: "Done" }).click();
  for (const file of readdirSync(join(automations(home), "deliveries")))
    expect(readFileSync(join(automations(home), "deliveries", file), "utf8")).not.toContain("secret-token-value");

  // The run's session got the values framed as data from outside.
  await runs.getByRole("button", { name: "Open session" }).click();
  const prompt = app.page.getByTestId("chat").locator('[data-row="user"]').first();
  await expect(prompt).toContainText("webhook-data-");
  await expect(prompt).toContainText("refs/heads/main");

  // Replacing the address ends the old one; turning the switch off ends the listener.
  const rotated = (await invoke(app.page, "automation_webhook_rotate", { task: id })) as Address;
  expect(rotated.url).not.toBe(url);
  expect((await send(url!, "{}")).status).toBe(404);
  const again = await openSettings(app.page, "Scheduled tasks");
  await again.getByRole("switch", { name: "Receive webhooks on this computer" }).click();
  await expect(again.getByRole("switch", { name: "Receive webhooks on this computer" })).toHaveAttribute(
    "aria-checked",
    "false",
  );
  await expect(send(rotated.url!, "{}")).rejects.toThrow();
  await app.quit();
});

test("a workflow is saved, started and listed once Labs turns workflows on", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: fakeAgent() }]);
  const app = await launch(home, FAST);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");

  const settings = await openSettings(app.page, "Labs");
  const labs = settings.getByRole("group", { name: "Workflows" });
  await expect(labs.getByRole("switch", { name: "Workflows" })).toHaveAttribute("aria-checked", "false");
  await labs.getByRole("button", { name: "Open Workflows" }).click();
  const page = app.page.getByRole("region", { name: "Workflows" });
  await expect(page.getByText("Workflows are off")).toBeVisible();

  await page.getByRole("tab", { name: "Definitions" }).click();
  await page.getByRole("button", { name: "New workflow" }).click();
  const editor = app.page.getByRole("dialog", { name: "New workflow" });
  const code = editor.getByRole("textbox", { name: "Script" });
  await editor.getByLabel("Name").fill("Initial name");
  await expect(code).toHaveValue(/name: "Initial name"/);
  await editor.getByLabel("Name").fill("Nightly triage");
  await expect(editor.locator('[aria-hidden="true"]').filter({ hasText: "Saved as nightly-triage.js" })).toBeVisible();
  await expect(code).toHaveValue(/name: "Nightly triage"/);
  const ownCode = (await code.inputValue()) + "\n// Keep this edit.";
  await code.fill(ownCode);
  await editor.getByLabel("Name").fill("Changed file name");
  await expect(code).toHaveValue(ownCode);
  await editor.getByLabel("Name").fill("Nightly triage");
  await editor.getByRole("button", { name: "Save workflow" }).click();
  await expect(editor).toHaveCount(0);
  const definition = page.getByRole("group", { name: "nightly-triage.js" });
  await expect(definition).toContainText("Nightly triage");
  await expect(definition.getByRole("button", { name: "Run", exact: true })).toBeDisabled();
  const script = join(automations(home), "workflows", "nightly-triage.js");
  expect(readFileSync(script, "utf8")).toContain('name: "Nightly triage"');

  await page.getByRole("button", { name: "Turn on" }).click();
  await expect(page.getByText("Workflows are off")).toHaveCount(0);
  expect(saved<{ workflows: boolean; webhooks: boolean }>(home, "settings.json")).toMatchObject({
    workflows: true,
    webhooks: false,
  });
  await definition.getByRole("button", { name: "Run", exact: true }).click();
  const start = app.page.getByRole("dialog", { name: "Run Nightly triage" });
  await start.getByLabel("Input").fill("the release branch");
  await start.getByLabel("Key").fill("night-1");
  await start.getByRole("button", { name: "Start run" }).click();
  await expect(start).toHaveCount(0);

  await expect(page.getByRole("tab", { name: "All runs" })).toHaveAttribute("aria-selected", "true");
  const runs = page.getByRole("listbox", { name: "Runs" });
  await expect(runs.getByRole("option")).toHaveCount(1);
  await expect(runs.getByRole("option")).toContainText("Done", { timeout: 20_000 });
  // The same key opens the same run.
  type Run = { id: string; key: string | null };
  const first = (await invoke(app.page, "automation_runs", { task: null, workflows: true })) as Run[];
  const second = (await invoke(app.page, "workflow_start", {
    file: "nightly-triage.js",
    input: "again",
    key: "night-1",
    project: "",
    command: fakeAgent(),
  })) as Run;
  expect(second.id).toBe(first[0]!.id);

  // Enter opens the selected run's session, which was asked to run the saved script.
  await page.focus();
  await app.page.keyboard.press("l");
  const linked = page.getByRole("region", { name: "Linked session" });
  await expect(linked).toContainText("the release branch");
  await app.page.keyboard.press("l");
  await expect(linked).toHaveCount(0);
  await app.page.keyboard.press("j");
  await app.page.keyboard.press("Enter");
  await expect(page).toHaveCount(0);
  const prompt = app.page.getByTestId("chat").locator('[data-row="user"]').first();
  await expect(prompt).toContainText("Workflow");
  await expect(prompt).toContainText("nightly-triage.js");
  await expect(prompt).toContainText("the release branch");
  await app.quit();
});

const sampleWorkflow =
  "export const meta = { name: 'Dispatch', description: 'Choose a shipping lane' };\nreturn await agent('Dispatch');";
test("AUTO-11 workflow webhook accepts one MiB, rejects excess and rate limits after sixty deliveries", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: fakeAgent() }]);
  const { page, quit } = await launch(home, FAST);
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
    await invoke(page, "workflow_definition_save", { file: "ship.js", text: sampleWorkflow, expected: null });
    await invoke(page, "automation_settings", { patch: { webhooks: true, workflows: true } });
    const view = (await invoke(page, "automation_task_save", {
      draft: {
        title: "Shipping",
        prompt: "Inspect",
        workflow: "ship.js",
        command: fakeAgent(),
        trigger: { type: "webhook", coalesce_key: "{{headers.x-group}}", coalesce_window_seconds: 300 },
      },
    })) as { tasks: { id: string }[] };
    const task = view.tasks[0].id;
    const url = async () =>
      ((await invoke(page, "automation_webhook_address", { task })) as { url: string | null }).url;
    await expect.poll(url).toBeTruthy();
    const target = (await url())!;
    const post = async (size: number) =>
      (
        await send(target, JSON.stringify("x".repeat(size - 2)), {
          "X-Group": "combined",
          "Content-Length": String(size),
        })
      ).status;
    expect(await post((1 << 20) + 1)).toBe(413);
    expect(await post(1 << 20)).toBe(202);
    for (let i = 1; i < 60; i++) expect(await post(3)).toBe(202);
    expect(await post(3)).toBe(429);
    expect(await invoke(page, "automation_runs", { task: null, workflows: true })).toEqual([]);
  } finally {
    await quit();
  }
});
test("AUTO-10 keyboard answers and cancels independent workflow runs with linked sessions", async ({ launch }) => {
  const { appearanceAgent, answers } = await import("./appearance-agent");
  const home = newHome();
  const command = appearanceAgent(home);
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command }]);
  const { page, quit } = await launch(home);
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
    const settings = await openSettings(page, "Labs");
    const labs = settings.getByRole("group", { name: "Workflows" });
    await labs.getByRole("switch", { name: "Workflows" }).click();
    const kept = labs.getByLabel("Skipped runs kept");
    await expect(kept).toHaveValue("500");
    await kept.fill("10000");
    await kept.press("Enter");
    await expect.poll(() => saved<{ skipped_runs_kept: number }>(home, "settings.json").skipped_runs_kept).toBe(10000);
    await expect(invoke(page, "automation_settings", { patch: { skipped_runs_kept: 10001 } })).rejects.toThrow(/10000/);
    await invoke(page, "workflow_definition_save", { file: "ship.js", text: sampleWorkflow, expected: null });
    const launchRun = (key: string) =>
      invoke(page, "workflow_start", {
        file: "ship.js",
        input: "ask-workflow " + key,
        key,
        project: home,
        command,
      }) as Promise<{ id: string }>;
    const first = await launchRun("first");

    const list = () =>
      invoke(page, "automation_runs", { task: null, workflows: true }) as Promise<{ id: string; status: string }[]>;
    await expect.poll(async () => (await list()).map((r) => r.status)).toEqual(["waiting"]);
    const next = await launchRun("second");
    await expect.poll(async () => (await list()).map((r) => r.status)).toEqual(["waiting", "waiting"]);
    await labs.getByRole("button", { name: "Open Workflows" }).click();
    const runs = page.getByRole("region", { name: "Workflows" });
    await expect(runs.getByRole("tab", { name: "Needs you (2)" })).toHaveAttribute("aria-selected", "true");
    const current = runs.locator("[data-run-detail]");
    await expect(current).toHaveAttribute("data-run-detail", first.id);
    await runs.focus();
    await page.keyboard.press("j");
    await expect(current).toHaveAttribute("data-run-detail", next.id);
    await page.keyboard.press("k");
    await expect(current).toHaveAttribute("data-run-detail", first.id);
    await page.keyboard.press("l");
    await expect(runs.getByRole("region", { name: "Linked session" })).toContainText("ask-workflow first");
    await page.keyboard.press("l");
    await page.keyboard.press("2");
    expect(answers(home)).toEqual([]);
    await page.keyboard.press("Enter");
    await expect.poll(() => answers(home)[0]?.result).toEqual({ action: "accept", content: { lane: "Rail" } });
    await expect(current).toHaveAttribute("data-run-detail", next.id);
    await current.getByRole("button", { name: "Stop run" }).click();
    await page.getByRole("alertdialog").or(page.getByRole("dialog")).getByRole("button", { name: "Stop run" }).click();
    await expect.poll(async () => (await list()).map((r) => r.status)).toEqual(["cancelled", "succeeded"]);
    await runs.getByRole("tab", { name: "All runs" }).click();
    await expect(runs.getByRole("option")).toHaveCount(2);
  } finally {
    await quit();
  }
});
test("AUTO-09 Definitions observes external edits and two failed saves never adopt another editor's revision", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: fakeAgent() }]);
  const { page, quit } = await launch(home, FAST);
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
    await invoke(page, "workflow_definition_save", { file: "ship.js", text: sampleWorkflow, expected: null });
    const settings = await openSettings(page, "Labs");
    await settings.getByRole("button", { name: "Open Workflows" }).click();
    const workflows = page.getByRole("region", { name: "Workflows" });
    await workflows.getByRole("tab", { name: "Definitions" }).click();
    const entry = workflows.getByRole("group", { name: "ship.js" });
    await expect(entry).toContainText("Dispatch");
    const file = join(automations(home), "workflows", "ship.js");
    const original = sampleWorkflow.replace("Dispatch", "Freight");
    writeFileSync(file, original);
    await expect(entry).toContainText("Freight", { timeout: 7000 });
    await entry.getByRole("button", { name: "Edit" }).click();
    const editor = page.getByRole("dialog", { name: "Edit ship.js" });
    const script = editor.getByRole("textbox", { name: "Script" });
    await expect(script).toHaveValue(/Freight/);
    const draft = original + "\n// User edit";
    await script.fill(draft);
    const external = original + "\n// External edit";
    writeFileSync(file, external);
    for (let i = 0; i < 2; i++) {
      await editor.getByRole("button", { name: "Save workflow" }).click();
      await expect(editor.getByText(/changed outside this window/)).toBeVisible();
      await expect(script).toHaveValue(draft);
      expect(readFileSync(file, "utf8")).toBe(external);
    }
    await editor.getByRole("button", { name: "Cancel" }).click();
    unlinkSync(file);
    await expect(entry).toHaveCount(0, { timeout: 7000 });
  } finally {
    await quit();
  }
});
test("AUTO-10 a failed workflow agent stays paused until Resume in the same session", async ({ launch }) => {
  const { appearanceAgent } = await import("./appearance-agent");
  const home = newHome();
  const command = appearanceAgent(home, false, true);
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command }]);
  const { page, quit } = await launch(home);
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
    await invoke(page, "workflow_definition_save", { file: "ship.js", text: sampleWorkflow, expected: null });
    await invoke(page, "automation_settings", { patch: { workflows: true } });
    await invoke(page, "workflow_start", {
      file: "ship.js",
      input: "workflow-fail-once",
      key: "once",
      project: home,
      command,
    });
    const state = async () =>
      (
        (await invoke(page, "automation_runs", { task: null, workflows: true })) as {
          id: string;
          status: string;
          session: string;
          retry_at: number | null;
        }[]
      )[0];
    await expect.poll(async () => (await state()).status).toBe("paused");
    const initial = await state();
    expect(initial.retry_at).toBeNull();
    expect(initial.session).toBeTruthy();
    const settings = await openSettings(page, "Labs");
    await settings.getByRole("button", { name: "Open Workflows" }).click();
    const panel = page.getByRole("region", { name: "Workflows" });
    await panel.getByRole("button", { name: "Resume", exact: true }).click();
    await expect.poll(async () => (await state()).status).toBe("succeeded");
    expect(await state()).toMatchObject({ id: initial.id, session: initial.session });
  } finally {
    await quit();
  }
});

test("AUTO-09 TypeScript checkpoints survive relaunch and a disabled interval, then launch the chosen agent", async ({
  launch,
}) => {
  const home = newHome();
  const exe = process.platform === "win32" ? ".exe" : "";
  const cli = resolve(process.env.ADE_AGENT_CLI ?? `../../cli/target/debug/agent${exe}`);
  expect(existsSync(cli)).toBe(true);
  const env = { ...FAST, PATH: dirname(cli) };
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: fakeAgent() }]);
  let app = await launch(home, env);
  try {
    await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
    const settings = await openSettings(app.page, "Labs");
    const labs = settings.getByRole("group", { name: "Workflows" });
    await labs.getByRole("switch", { name: "Workflows" }).click();
    await labs.getByRole("button", { name: "Open Workflows" }).click();
    const sheet = app.page.getByRole("region", { name: "Workflows" });
    await sheet.getByRole("tab", { name: "Definitions" }).click();
    await sheet.getByRole("button", { name: "New workflow" }).click();
    const editor = app.page.getByRole("dialog", { name: "New workflow" });
    await editor.getByLabel("Name").fill("Ship.ts");
    const code = editor.getByRole("textbox", { name: "Script" });
    await expect(code).toHaveValue(/export default workflow/);
    const script = await code.inputValue();
    await code.fill(script.replace("const brief", "const brief: string"));
    await editor.getByRole("button", { name: "Save workflow" }).click();
    await expect(editor).toHaveCount(0);
    await expect(sheet.getByRole("group", { name: "ship.ts" })).toBeVisible();

    const run = (await invoke(app.page, "workflow_start", {
      file: "ship.ts",
      input: '{"name":"new release"}',
      key: "manual",
      project: home,
      command: fakeAgent(),
    })) as { id: string };
    type Run = {
      id: string;
      status: string;
      session: string | null;
      checkpoint: { history: Record<string, unknown>; result?: string };
      question?: { title: string };
      attempts: number;
      retry_at: number;
    };
    const read = async () =>
      ((await invoke(app.page, "automation_runs", { task: null, workflows: true })) as Run[]).find(
        (x) => x.id === run.id,
      )!;
    await expect.poll(async () => (await read()).status).toBe("waiting");
    const initial = await read();
    expect(initial.session).toBeNull();
    expect(initial.question?.title).toContain("new release");
    expect(initial.checkpoint.history.brief).toEqual(initial.question?.title);
    await invoke(app.page, "automation_settings", { patch: { workflows: false } });
    await app.quit();
    app = await launch(home, env);
    await expect(app.page.getByTestId("chat")).toBeVisible();
    expect((await read()).status).toBe("waiting");
    await invoke(app.page, "workflow_run_answer", { run: run.id, choice: "Continue", reason: null });
    await expect.poll(async () => (await read()).status).toBe("held");
    expect((await read()).session).toBeNull();
    await invoke(app.page, "automation_settings", { patch: { workflows: true } });
    await expect.poll(async () => (await read()).status, { timeout: 20000 }).toBe("succeeded");
    const completed = await read();
    expect(completed.session).toBeTruthy();
    expect(completed.checkpoint.history.brief).toEqual(initial.checkpoint.history.brief);
    expect(completed.checkpoint.history.confirm).toMatchObject({ choice: "Continue" });
    expect(completed.checkpoint.result).toBeTruthy();
  } finally {
    await app.quit();
  }
});

test("AUTO-09 a step retries on its schedule, and a question nobody answers goes on without one after a relaunch", async ({
  launch,
}) => {
  test.setTimeout(120_000);
  const home = newHome();
  const cli = resolve(process.env.ADE_AGENT_CLI ?? "../../cli/target/debug/agent");
  const env = { ...FAST, PATH: dirname(cli) };
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: fakeAgent() }]);
  type Run = {
    workflow: string;
    status: string;
    attempts: number;
    error: string | null;
    checkpoint: {
      history: Record<string, unknown>;
      result?: unknown;
      retry?: { tries: Record<string, number> };
    } | null;
    question: {
      title: string;
      asked_at: number;
      expires_at: number;
      answered_at: number;
      answer: string | null;
    } | null;
  };
  let app = await launch(home, env);
  const read = async (workflow: string) =>
    ((await invoke(app.page, "automation_runs", { task: null, workflows: true })) as Run[]).find(
      (run) => run.workflow === workflow,
    );
  const start = async (name: string, options: string, body: string) => {
    const file = `${name}.ts`;
    const text = `const { workflow, step, ask, agent } = T3;
export default workflow("${name}", { version: 1${options} }, Effect.fn(function* () {
${body}
}));`;
    await invoke(app.page, "workflow_definition_save", { file, text, expected: null });
    await invoke(app.page, "workflow_start", { file, input: "", key: null, project: home, command: fakeAgent() });
    return file;
  };
  try {
    await expect(app.page.getByTestId("chat")).toBeVisible();
    await invoke(app.page, "automation_settings", { patch: { workflows: true } });
    const timed = await start(
      "timed",
      `, asks: { gate: "Release gate" }`,
      `  const from = yield* step("from", { returns: Schema.Number }, Effect.sync(() => Date.now()));
  const flaky = yield* step("flaky", { returns: Schema.String, retry: { times: 20, schedule: Schedule.spaced("1 second") } },
    Effect.sync(() => { if (Date.now() < from + 2500) throw new Error("not yet"); return "done"; }));
  const answer = yield* ask("ship", { title: "Ship it?", kind: "gate", choices: ["Ship", "Hold"], timeout: "20 seconds" });
  return flaky + ", " + (Option.isNone(answer) ? "no answer" : answer.value.choice);`,
    );
    const down = await start(
      "down",
      "",
      `  yield* step("work", { returns: Schema.Number, retry: { times: 1, schedule: Schedule.spaced("1 second") } }, Effect.fail("always down"));`,
    );
    const model = await start("model", "", `  yield* agent("writer", { brief: "Write", model: "opus" });`);

    // The step's own tries are not the run's attempts: those begin once the step has used its tries up.
    await expect.poll(async () => (await read(timed))?.checkpoint?.retry?.tries.flaky ?? 0).toBeGreaterThan(0);
    expect((await read(timed))!).toMatchObject({
      attempts: 0,
      status: "queued",
      error: expect.stringContaining("not yet"),
    });
    await expect.poll(async () => (await read(timed))!.status, { timeout: 30_000 }).toBe("waiting");
    const waiting = (await read(timed))!;
    expect(waiting.checkpoint!.history).toMatchObject({ from: expect.any(Number), flaky: "done" });
    expect(waiting.question!.expires_at - waiting.question!.asked_at).toBe(20_000);
    await expect.poll(async () => (await read(down))!.attempts, { timeout: 30_000 }).toBe(1);
    expect((await read(down))!.error).toContain("always down");
    await expect.poll(async () => (await read(model))!.error).toContain('agent("writer") does not support model');

    await openSettings(app.page, "Labs");
    await app.page.getByRole("button", { name: "Open Workflows" }).click();
    const question = app.page.getByRole("region", { name: "Workflows" }).getByRole("group", { name: "Question" });
    await expect(question).toContainText("Release gate");
    await expect(question).toContainText("Ship it?");
    await expect(question).toContainText(/Without an answer by .+, the run goes on\./);

    await app.quit();
    await expect.poll(() => Date.now(), { timeout: 30_000 }).toBeGreaterThan(waiting.question!.expires_at);
    app = await launch(home, env);
    await expect(app.page.getByTestId("chat")).toBeVisible();
    await expect.poll(async () => (await read(timed))!.status, { timeout: 30_000 }).toBe("succeeded");
    const done = (await read(timed))!;
    expect(done.checkpoint!.result).toBe("done, no answer");
    expect(done.question!).toMatchObject({ answer: null, answered_at: expect.any(Number) });
  } finally {
    await app.quit();
  }
});

test("AUTO-09 a run that waits to retry a step keeps its pool, and a due retry without a place waits quietly", async ({
  launch,
}) => {
  test.setTimeout(120_000);
  const home = newHome();
  const cli = resolve(process.env.ADE_AGENT_CLI ?? "../../cli/target/debug/agent");
  const calls = join(home, "calls.log");
  let path = dirname(cli);
  // Each step of a run starts the CLI, so a script in front of it counts them.
  if (process.platform !== "win32") {
    path = join(home, "bin");
    mkdirSync(path);
    writeFileSync(join(path, "agent"), `#!/bin/sh\necho call >> "${calls}"\nexec "${cli}" "$@"\n`, { mode: 0o755 });
  }
  const called = () => (existsSync(calls) ? readFileSync(calls, "utf8").trim().split("\n").length : 0);
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: fakeAgent() }]);
  type Run = {
    id: string;
    status: string;
    error: string | null;
    retry_at: number | null;
    checkpoint?: { retry?: { tries: Record<string, number> }; result?: string } | null;
  };
  const { page, quit } = await launch(home, { ...FAST, PATH: path });
  const read = async (id: string) =>
    ((await invoke(page, "automation_runs", { task: null, workflows: true })) as Run[]).find((run) => run.id === id)!;
  const start = async (input: string) =>
    (
      (await invoke(page, "workflow_start", {
        file: "deploy.ts",
        input,
        key: input,
        project: home,
        command: fakeAgent(),
      })) as Run
    ).id;
  const answer = (run: string) => invoke(page, "workflow_run_answer", { run, choice: "Go", reason: null });
  try {
    await expect(page.getByTestId("chat")).toBeVisible();
    await invoke(page, "automation_settings", { patch: { workflows: true } });
    const text = `const { workflow, step, ask, within } = T3;
const flaky = Effect.fn(function* () {
  const from = yield* step("from", { returns: Schema.Number }, Effect.sync(() => Date.now()));
  yield* step("flaky", { retry: { times: 60, schedule: Schedule.spaced("1 second") } },
    Effect.sync(() => { if (Date.now() < from + 4000) throw new Error("not yet"); }));
});
export default workflow("deploy", { version: 1 }, Effect.fn(function* (input) {
  if (input === "outside") yield* flaky();
  yield* within("deploy", { limit: 1 }, Effect.gen(function* () {
    if (input === "inside") yield* flaky();
    yield* ask("gate", { title: "Go?", choices: ["Go"] });
  }));
  return input;
}));`;
    await invoke(page, "workflow_definition_save", { file: "deploy.ts", text, expected: null });

    // The step fails inside the pool. A second run does not get in between its tries.
    const inside = await start("inside");
    await expect.poll(async () => (await read(inside)).checkpoint?.retry?.tries.flaky ?? 0).toBeGreaterThan(0);
    const second = await start("second");
    await expect
      .poll(
        async () => {
          const { status, checkpoint = null } = await read(second);
          expect({ status, checkpoint }).toEqual({ status: "queued", checkpoint: null });
          return (await read(inside)).status;
        },
        { timeout: 30_000 },
      )
      .toBe("waiting");
    await answer(inside);
    await expect.poll(async () => (await read(inside)).status).toBe("succeeded");
    await expect.poll(async () => (await read(second)).status, { timeout: 40_000 }).toBe("waiting");

    // The step passes on a later try and finds the pool taken: the run waits without its past retry time.
    const outside = await start("outside");
    await expect.poll(async () => (await read(outside)).retry_at ?? 0).toBeGreaterThan(0);
    await expect
      .poll(async () => ((await read(outside)).retry_at ? "retries" : "waits"), { timeout: 30_000 })
      .toBe("waits");
    expect(await read(outside)).toMatchObject({ status: "queued", error: null });
    const before = called();
    await page.waitForTimeout(5_000);
    expect(called() - before).toBeLessThan(3);
    await answer(second);
    await expect.poll(async () => (await read(outside)).status, { timeout: 40_000 }).toBe("waiting");
    await answer(outside);
    await expect.poll(async () => (await read(outside)).checkpoint?.result).toBe("outside");
  } finally {
    await quit();
  }
});

test("AUTO-10 code failures wait five minutes, agent steps do not run, and reserved steps are rejected", async ({
  launch,
}) => {
  const home = newHome();
  const cli = resolve(process.env.ADE_AGENT_CLI ?? "../../cli/target/debug/agent");
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: fakeAgent() }]);
  const { page, quit } = await launch(home, { ...FAST, PATH: dirname(cli) });
  try {
    await expect(page.getByTestId("chat")).toBeVisible();
    await invoke(page, "automation_settings", { patch: { workflows: true } });
    const run = async (file: string, step: string) => {
      const text = `export default T3.workflow("run",{version:1},Effect.fn(function*(){
         yield* T3.step(${JSON.stringify(step)},{returns:Schema.Number},Effect.fail("planned failure"));
         yield* T3.agent("unreachable",{brief:"Never run"});
      }));`;
      await invoke(page, "workflow_definition_save", { file, text, expected: null });
      await invoke(page, "workflow_start", { file, input: "", key: null, project: home, command: fakeAgent() });
    };
    await run("fault.ts", "work");
    await run("reserved.ts", "@pool:reserved");
    type Run = {
      workflow: string;
      status: string;
      attempts: number;
      retry_at: number;
      created_at: number;
      session: string | null;
      error: string;
    };
    const runs = () => invoke(page, "automation_runs", { task: null, workflows: true }) as Promise<Run[]>;
    await expect.poll(async () => (await runs()).map((x) => x.attempts)).toEqual([1, 1]);
    const [reserved, fault] = await runs();
    expect(reserved!.error).toContain("@pool:");
    expect(fault!.error).toContain("planned failure");
    expect(fault!.status).toBe("queued");
    expect(fault!.retry_at - fault!.created_at).toBeGreaterThanOrEqual(300000);
    expect(fault!.retry_at - fault!.created_at).toBeLessThan(310000);
    expect((await runs()).every((run) => !run.session)).toBe(true);
  } finally {
    await quit();
  }
});

test("AUTO-09 TypeScript triggers need a separate save, redact webhook input and refuse externally changed code", async ({
  launch,
}) => {
  const home = newHome();
  const cli = resolve(process.env.ADE_AGENT_CLI ?? "../../cli/target/debug/agent");
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: fakeAgent() }]);
  const { page, quit } = await launch(home, { ...FAST, PATH: dirname(cli) });
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
    await invoke(page, "automation_settings", { patch: { webhooks: true, workflows: true } });
    const file = "dispatch.ts";
    const text = `export default T3.workflow("dispatch",{version:1,triggers:[T3.every("10 minutes"), T3.daily("11:30",{weekdays:[1,3]}), T3.webhook("issue")]},Effect.fn(function*(payload:unknown){return payload;}));`;
    await invoke(page, "workflow_definition_save", { file, text, expected: null });
    type Task = { id: string; trigger: { type: string; every_ms?: number; time_of_day?: string; weekdays?: number[] } };
    const tasks = async () => ((await invoke(page, "automations_view", {})) as { tasks: Task[] }).tasks;
    expect(await tasks()).toHaveLength(0);
    const settings = await openSettings(page, "Labs");
    await settings.getByRole("button", { name: "Open Workflows" }).click();
    const sheet = page.getByRole("region", { name: "Workflows" });
    await sheet.getByRole("tab", { name: "Definitions" }).click();
    const edit = sheet.getByRole("group", { name: file }).getByRole("button", { name: "Edit" });
    await edit.click();
    const dialog = page.getByRole("dialog", { name: "Edit dispatch.ts" });
    await dialog.getByRole("button", { name: "Save and enable triggers" }).click();
    await expect(dialog).toHaveCount(0);
    const active = await tasks();
    expect(active).toHaveLength(3);
    expect(active.find((t) => t.trigger.type === "interval")?.trigger.every_ms).toBe(600000);
    expect(active.find((t) => t.trigger.type === "fixed_time")?.trigger).toMatchObject({
      time_of_day: "11:30",
      weekdays: [1, 3],
    });
    const task = active.find((t) => t.trigger.type === "webhook")!.id;
    const url = ((await invoke(page, "automation_webhook_address", { task })) as { url: string }).url;
    const post = async (id: string) =>
      send(url + "?token=omega&ref=b", "{}", { "X-GitHub-Delivery": id, Authorization: "Bearer alpha" });
    expect((await post("1")).status).toBe(202);
    type Run = { status: string; error?: string; checkpoint?: { result: unknown } };
    const runs = () => invoke(page, "automation_runs", { task: null, workflows: true }) as Promise<Run[]>;
    await expect.poll(async () => (await runs())[0]?.status).toBe("succeeded");
    expect((await runs())[0]!.checkpoint?.result).toMatchObject({
      body: "{}",
      method: "POST",
      headers: { "x-github-delivery": "1" },
    });
    expect(JSON.stringify(await runs())).not.toMatch(/omega|Bearer alpha/);
    expect((await post("1")).status).toBe(200);
    expect(await runs()).toHaveLength(1);
    writeFileSync(join(automations(home), "workflows", file), text + "\n// Changed outside the editor");
    expect((await post("2")).status).toBe(202);
    await expect.poll(async () => (await runs())[0]?.error).toMatch(/enable its triggers again/);
    await edit.click();
    await dialog.getByRole("button", { name: "Save workflow" }).click();
    await expect(dialog).toHaveCount(0);
    expect(await tasks()).toHaveLength(0);
    expect((await post("3")).status).toBe(404);
    await expect.poll(async () => (await runs()).map((x) => x.status)).toEqual(["cancelled", "succeeded"]);
  } finally {
    await quit();
  }
});

test("AUTO-09 import previews T3 files on request and never replaces an existing copy or arms triggers", async ({
  launch,
}) => {
  const home = newHome();
  const cli = resolve(process.env.ADE_AGENT_CLI ?? "../../cli/target/debug/agent");
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: fakeAgent() }]);
  const source = join(home, ".t3", "workflows");
  const file = "inspect.ts";
  const original = join(source, file);
  const target = join(automations(home), "workflows", file);
  const text = `export default T3.workflow("inspect",{version:1,triggers:[T3.every("5 minutes")]},Effect.fn(function*(){return "sample";}));`;
  mkdirSync(source, { recursive: true });
  writeFileSync(original, text);
  writeFileSync(join(source, ".hidden.ts"), text);
  writeFileSync(join(source, "other.js"), sampleWorkflow);
  if (process.platform !== "win32") symlinkSync(original, join(source, "alias.ts"));
  const { page, quit } = await launch(home, { ...FAST, PATH: dirname(cli) });
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
    await invoke(page, "automation_settings", { patch: { workflows: true } });
    const settings = await openSettings(page, "Labs");
    await settings.getByRole("button", { name: "Open Workflows" }).click();
    const sheet = page.getByRole("region", { name: "Workflows" });
    await sheet.getByRole("tab", { name: "Definitions" }).click();
    await expect(sheet.getByText("No workflow is saved yet.")).toBeVisible();
    const open = sheet.getByRole("button", { name: "Import from T3 Code" });
    await open.click();
    const dialog = page.getByRole("dialog", { name: "Import from T3 Code" });
    const available = dialog.getByRole("group", { name: "Available workflows" });
    await expect(available.getByRole("button")).toHaveCount(1);
    const choose = available.getByRole("button", { name: file });
    await choose.click();
    const preview = dialog.getByLabel("Script preview");
    await expect(preview).toHaveValue(text);
    expect(existsSync(target)).toBe(false);
    const changed = text + "\n// updated before import";
    writeFileSync(original, changed);
    const copy = dialog.getByRole("button", { name: "Import copy" });
    await copy.click();
    await expect(dialog.getByRole("alert")).toContainText("source changed");
    expect(existsSync(target)).toBe(false);
    await dialog.getByRole("button", { name: "Reload preview" }).click();
    await expect(preview).toHaveValue(changed);
    await copy.click();
    await expect(dialog).toHaveCount(0);
    await expect(sheet.getByRole("group", { name: file })).toBeVisible();
    expect(readFileSync(original, "utf8")).toBe(changed);
    expect(readFileSync(target, "utf8")).toBe(changed);
    expect((await invoke(page, "automations_view", {})) as { tasks: unknown[] }).toMatchObject({ tasks: [] });
    expect(await invoke(page, "automation_runs", { task: null, workflows: true })).toEqual([]);
    writeFileSync(original, text);
    await open.click();
    await choose.click();
    await expect(dialog.getByRole("alert")).toContainText("already exists");
    await expect(copy).toBeDisabled();
    const read = async (name: string) =>
      invoke(page, "workflow_import", { file: name, expected: null }) as Promise<{ definition: { hash: string } }>;
    const latest = await read(file);
    await expect(invoke(page, "workflow_import", { file, expected: latest.definition.hash })).rejects.toThrow(
      /already exists/,
    );
    await expect(read("../inspect.ts")).rejects.toThrow();
    if (process.platform !== "win32") await expect(read("alias.ts")).rejects.toThrow();
    expect(readFileSync(target, "utf8")).toBe(changed);
  } finally {
    await quit();
  }
});

test("AUTO-10 wrong typed output pauses the agent and a manual resume can repair the same step", async ({ launch }) => {
  const { appearanceAgent } = await import("./appearance-agent");
  const home = newHome();
  const cli = resolve(process.env.ADE_AGENT_CLI ?? "../../cli/target/debug/agent");
  const command = appearanceAgent(home, false, true);
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command }]);
  const { page, quit } = await launch(home, { PATH: dirname(cli) });
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
    await invoke(page, "automation_settings", { patch: { workflows: true } });
    const file = "typed.ts";
    const text = `export default T3.workflow("typed",{version:1},Effect.fn(function*(){
      const answer=yield* T3.agent("estimate",{brief:"workflow-typed-once",returns:Schema.Number});return answer.value;
    }));`;
    await invoke(page, "workflow_definition_save", { file, text, expected: null });
    await invoke(page, "workflow_start", { file, input: "", key: null, project: home, command });
    type Run = {
      id: string;
      status: string;
      session: string | null;
      checkpoint: { history: Record<string, unknown>; result?: number };
      error: string | null;
      retry_at: number | null;
    };
    const run = async () => ((await invoke(page, "automation_runs", { task: null, workflows: true })) as Run[])[0]!;
    await expect.poll(async () => (await run()).status, { timeout: 15000 }).toBe("paused");
    const paused = await run();
    expect(paused.error).toMatch(/Invalid workflow data/);
    expect(paused.retry_at).toBeNull();
    expect(paused.checkpoint.history).not.toHaveProperty("estimate");
    await invoke(page, "workflow_run_resume", { run: paused.id });
    await expect.poll(async () => (await run()).status, { timeout: 15000 }).toBe("succeeded");
    expect(await run()).toMatchObject({ session: paused.session, checkpoint: { result: 42 } });
  } finally {
    await quit();
  }
});

test("AUTO-09 opted-in issue and PR triggers use the selected project after restart, with no replay", async ({
  launch,
}) => {
  const { execFileSync } = await import("node:child_process");
  const { delimiter } = await import("node:path");
  const home = newHome();
  const bin = join(home, "bin");
  mkdirSync(bin);
  execFileSync("rustc", ["e2e/fixtures/gh.rs", "-o", join(bin, process.platform === "win32" ? "gh.exe" : "gh")]);
  writeFileSync(join(bin, "commands"), "issue list\npr list");
  const cli = resolve(process.env.ADE_AGENT_CLI ?? "../../cli/target/debug/agent");
  const env = { PATH: [bin, dirname(cli)].join(delimiter) };
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: fakeAgent() }]);
  let app = await launch(home, env);
  try {
    await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
    await invoke(app.page, "automation_settings", { patch: { workflows: true } });
    const file = "tracker.ts";
    const text = `const {workflow,issues,pullRequests,title,tags,subject,step}=T3;
    const project=${JSON.stringify(home)};
    workflow("tracker",{
      version:1,triggers:[issues.opened({project,labels:["bug","accepted"]}),pullRequests.opened({project,query:"draft:false"})]
    },Effect.fn(function*(item){
      yield* title(item.displayKey+" "+item.title);
      yield* tags(item.labels.map(label=>label.name));
      yield* subject(item);
      return yield* step("seen",{returns:Schema.String},Effect.succeed(item.url));
    }));`;
    const initial = (await invoke(app.page, "workflow_definition_save", { file, text, expected: null })) as {
      hash: string;
    };
    const tasks = () =>
      saved<
        {
          id: string;
          anchor: number;
          created_at: number;
          updated_at: number;
          enabled: boolean;
          trigger: { type: string; project: string };
        }[]
      >(home, "tasks.json");
    expect(!existsSync(join(automations(home), "tasks.json")) || tasks().length === 0).toBe(true);
    await invoke(app.page, "workflow_definition_save", { file, text, expected: initial.hash, enableTriggers: true });
    const active = tasks();
    expect(active).toHaveLength(2);
    for (const task of active)
      expect(task).toMatchObject({ enabled: true, trigger: { type: "opened", project: home } });
    await app.quit();
    // Simulate reopening after three minutes. The fake host is the only program named gh in PATH.
    const now = Date.now();
    const item = (number: number, age: number, labels: string[]) => ({
      number,
      title: "Example",
      labels: labels.map((name) => ({ name })),
      state: "OPEN",
      url: "https://example.test/team/repo/" + (number === 4 ? "pull/" : "issues/") + number,
      createdAt: new Date(now - age).toISOString(),
    });
    const matching = ["accepted", "bug"];
    writeFileSync(
      join(bin, "answer-0"),
      JSON.stringify([item(1, 300000, matching), item(2, 60000, ["bug"]), item(3, 60000, matching)]),
    );
    writeFileSync(join(bin, "answer-1"), JSON.stringify([item(4, 30000, [])]));
    const makeDue = () =>
      writeFileSync(
        join(automations(home), "tasks.json"),
        JSON.stringify(
          tasks().map((task) => ({
            ...task,
            created_at: now - 180000,
            updated_at: now - 180000,
            anchor: now - 180000,
          })),
        ),
      );
    makeDue();
    app = await launch(home, env);
    const runs = () =>
      invoke(app.page, "automation_runs", { task: null, workflows: true }) as Promise<
        {
          status: string;
          cause: string;
          title: string;
          session: string | null;
          checkpoint: { tags: string[]; subject: { number: number }; result: string };
        }[]
      >;
    await expect
      .poll(async () => (await runs()).map((x) => x.status), { timeout: 23000 })
      .toEqual(["succeeded", "succeeded"]);
    const done = (await runs()).sort((a, b) => a.title.localeCompare(b.title));
    expect(done[0]).toMatchObject({
      cause: "opened",
      title: "#3 Example",
      session: null,
      checkpoint: {
        tags: matching,
        subject: { number: 3, host: "example.test", key: "3", scope: "team/repo", state: { category: "open" } },
        result: "https://example.test/team/repo/issues/3",
      },
    });
    expect(done[1]).toMatchObject({
      cause: "opened",
      title: "#4 Example",
      session: null,
      checkpoint: {
        subject: { number: 4, host: "example.test", repository: "team/repo", state: "open" },
        result: "https://example.test/team/repo/pull/4",
      },
    });
    await app.quit();
    makeDue();
    app = await launch(home, env);
    await expect.poll(() => tasks().every((task) => task.anchor >= now), { timeout: 17000 }).toBe(true);
    expect(await runs()).toHaveLength(2);
  } finally {
    await app.quit();
  }
});
