// Scheduled tasks, webhook tasks and workflows in the built app, on a home of its own: what the pages write lands
// under `<home>/.agents/app/automations` and nowhere else, a task's run is a session of the fake agent, the webhook
// listener is off until its switch is turned and then answers on 127.0.0.1 only. Nothing here waits for a clock:
// when a task is due is covered by the engine's tests, which move the clock themselves.
import { mkdirSync, symlinkSync, existsSync, writeFileSync, unlinkSync, readFileSync, readdirSync } from "node:fs";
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
  await expect(dialog.getByText("Filled from each request: body.ref, body.pusher.")).toBeVisible();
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

const sampleWorkflow =
  "export const meta = { name: 'Dispatch', description: 'Choose a shipping lane' };\nreturn await agent('Dispatch');";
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
