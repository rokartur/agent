// Scheduled tasks, webhook tasks and workflows in the built app, on a home of its own: what the pages write lands
// under `<home>/.agents/app/automations` and nowhere else, a task's run is a session of the fake agent, the webhook
// listener is off until its switch is turned and then answers on 127.0.0.1 only. Nothing here waits for a clock:
// when a task is due is covered by the engine's tests, which move the clock themselves.
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { request } from "node:http";
import { join } from "node:path";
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
  await kept.getByRole("button", { name: "Delete" }).click();
  await app.page
    .getByRole("dialog", { name: "Delete Morning check?" })
    .getByRole("button", { name: "Delete task" })
    .click();
  await expect(again.getByText("No tasks yet.")).toBeVisible();
  expect(saved<Task[]>(home, "tasks.json")).toEqual([]);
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
  await app.page.keyboard.press("j");
  await app.page.keyboard.press("Enter");
  await expect(page).toHaveCount(0);
  const prompt = app.page.getByTestId("chat").locator('[data-row="user"]').first();
  await expect(prompt).toContainText("Workflow");
  await expect(prompt).toContainText("nightly-triage.js");
  await expect(prompt).toContainText("the release branch");
  await app.quit();
});
