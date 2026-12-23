// EVT-08 up to the system's own notification service: a real dunst on a private D-Bus session under Linux, the Action
// Center under Windows. macOS first asks the user for permission, so no run without a person at the Mac gets there.
//
// The two tests that move the focus also need openbox, xdotool and kitty on a display of their own:
//   ADE_TEST_ISOLATED_X11=1 xvfb-run -a -s "-screen 0 1280x800x24 -noreset" bun run e2e push-notification.e2e.ts
import { execFileSync, spawn, spawnSync, type ChildProcess } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { invoke } from "./app";
import { chat, openSource, prompts, replies, submit } from "./serve-command-fixture";
import { expect, openExisting, test, type Shared } from "./serve-fixture";

type Shown = { title: string; body: string };

const has = (tool: string) => spawnSync("sh", ["-c", `command -v ${tool}`]).status === 0;
const isolated = process.platform === "linux" && process.env.ADE_TEST_ISOLATED_X11 === "1";
const started: ChildProcess[] = [];

test.skip(process.platform === "darwin", "macOS asks the user for the notification permission first.");
test.skip(process.platform === "linux" && !has("dunst"), "Requires dunst and dbus-daemon.");
test.beforeEach(({ shared }) => {
  // The other suites turn the CLI's setting off.
  const settings = join(shared.home, ".agents", "settings.json");
  writeFileSync(settings, JSON.stringify({ ...JSON.parse(readFileSync(settings, "utf8")), notifications: true }));
});
test.afterEach(async ({ shared }) => {
  // CEF does not end cleanly once its bus is gone.
  await shared.stop();
  for (const child of started.splice(0).reverse()) child.kill();
});

function run(shared: Shared, command: string, ...args: string[]) {
  const child = spawn(command, args, { cwd: shared.cwd, env: shared.env, stdio: "ignore" });
  started.push(child);
  return child;
}

/** Starts this test's own notification service; call it before the app and the CLI start. */
async function service(shared: Shared): Promise<() => Shown[]> {
  if (process.platform === "win32") return () => toasts("com.rokartur.ade");
  const address = `unix:path=${join(shared.home, "bus")}`;
  run(shared, "dbus-daemon", "--session", "--nofork", `--address=${address}`);
  shared.env.DBUS_SESSION_BUS_ADDRESS = address;
  run(shared, "dunst", "-conf", "/dev/null");
  const dunst = (...args: string[]) =>
    execFileSync("dunstctl", args, { env: shared.env, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
  await expect(() => dunst("count")).toPass({ timeout: 10000 });
  return () => {
    // The history lists closed notifications only.
    dunst("close-all");
    const { data } = JSON.parse(dunst("history")) as {
      data: { summary: { data: string }; body: { data: string } }[][];
    };
    return data[0]!.map(({ summary, body }) => ({ title: summary.data, body: body.data }));
  };
}

/** The toasts Windows keeps for `app`. */
function toasts(app: string): Shown[] {
  const script = `
$type = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
$shown = foreach ($toast in $type::History.GetHistory('${app}')) {
  $texts = @($toast.Content.GetElementsByTagName('text') | ForEach-Object { $_.InnerText })
  @{ title = $texts[0]; body = $texts[1] }
}
[Console]::OutputEncoding = [Text.Encoding]::UTF8
ConvertTo-Json -Compress -InputObject @($shown)`;
  const shown = JSON.parse(
    execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", script], { encoding: "utf8" }),
  ) as Shown[];
  return shown.filter(Boolean);
}

/** `ask` starts a turn, `then` runs while the model still works, and after that the model pushes `message`. */
async function push(
  shared: Shared,
  server: Awaited<ReturnType<Shared["attach"]>>,
  message: string,
  ask: (text: string) => unknown,
  then: () => Promise<unknown> = async () => {},
) {
  const ends = () => server.observer.lines.filter((line) => line.turn === "end").length;
  const before = ends();
  const asked = shared.model.requests.length;
  const release = shared.model.pause({
    tool: { id: message.replaceAll(" ", "-"), name: "PushNotification", input: { message } },
  });
  shared.model.replies.push({ text: "Told you: " + message });
  try {
    await ask("Tell me: " + message);
    await expect.poll(() => shared.model.requests.length).toBe(asked + 1);
    await then();
  } finally {
    release();
  }
  await expect.poll(ends, { timeout: 15000 }).toBe(before + 1);
}

const mode = (page: Page, value: string) =>
  invoke(page, "set_setting", { project: null, path: ["notifications", "notificationMode"], value });
/** Time enough for a notification that must not come. */
const settle = (page: Page) => page.waitForTimeout(1500);

test("EVT-08 the app posts a system notification of a session it does not show, once the mode allows it", async ({
  shared,
}) => {
  const shown = await service(shared);
  shared.model.titleReplies.push({ text: "Orchard watch" });
  const { page, id, server } = await openSource(shared);
  const ask = (text: string) => submit(page, text);
  const leave = async () => {
    await page.getByRole("button", { name: "New thread", exact: true }).first().click();
    await expect(prompts(page)).toHaveCount(0);
  };
  await push(shared, server, "Default mode 204", ask, leave);
  await settle(page);
  await mode(page, "notifications");
  await openExisting(page, server.session, "Running");
  await push(shared, server, "Pears are ripe 871", ask, leave);
  await expect.poll(() => shown().map(({ body }) => body), { timeout: 15000 }).toContain("Pears are ripe 871");
  expect(shown().map(({ body }) => body)).not.toContain("Default mode 204");
  const title = await page.locator(`[data-session="${id}"] .sb-title`).innerText();
  expect(shown()).toContainEqual({ title, body: "Pears are ripe 871" });
  await openExisting(page, server.session, "Running");
  await expect(replies(page).last()).toContainText("Told you: Pears are ripe 871");
});

/** The id of the visible X window titled or classed as asked. */
async function xWindow(...search: string[]) {
  let id = "";
  await expect(() => {
    id = execFileSync("xdotool", ["search", "--all", "--onlyvisible", ...search], { encoding: "utf8" })
      .trim()
      .split("\n")
      .at(-1)!;
    expect(id).not.toBe("");
  }).toPass({ timeout: 15000 });
  return {
    name: () => execFileSync("xdotool", ["getwindowname", id], { encoding: "utf8" }).trim(),
    async focus() {
      execFileSync("xdotool", ["windowactivate", "--sync", id]);
      await expect.poll(() => execFileSync("xdotool", ["getactivewindow"], { encoding: "utf8" }).trim()).toBe(id);
    },
  };
}

test("EVT-08 the app posts nothing in front and a system notification from the background", async ({ shared }) => {
  test.skip(!isolated || !has("openbox") || !has("xdotool"), "Requires a display of its own with openbox and xdotool.");
  run(shared, "openbox");
  const shown = await service(shared);
  const { app, page, server } = await openSource(shared);
  await mode(page, "notifications");
  run(shared, "xterm", "-T", "elsewhere");
  const elsewhere = await xWindow("--name", "^elsewhere$");
  const ade = await xWindow("--pid", String(app.process.pid), "--name", ".");
  await ade.focus();
  const ask = (text: string) => submit(page, text);
  await push(shared, server, "In front 316", ask);
  await settle(page);
  expect(shown().map(({ body }) => body)).not.toContain("In front 316");
  await push(shared, server, "Behind 542", ask, elsewhere.focus);
  await expect.poll(() => shown().map(({ body }) => body), { timeout: 15000 }).toContain("Behind 542");
  expect(shown().map(({ body }) => body)).not.toContain("In front 316");
  await expect(chat(page)).toContainText("Told you: Behind 542");
});

test("EVT-08 a real terminal shows the system notification only while it is in the background", async ({ shared }) => {
  test.skip(
    !isolated || !has("openbox") || !has("xdotool") || !has("kitty"),
    "Requires a display of its own with kitty.",
  );
  run(shared, "openbox");
  const shown = await service(shared);
  shared.model.replies.push({ text: "Original answer." });
  shared.startCLI();
  const server = await shared.attach();
  server.terminal.send({ input: { type: "focus", focused: false } });
  run(shared, "xterm", "-T", "elsewhere");
  const elsewhere = await xWindow("--name", "^elsewhere$");
  const agent = join(shared.home, "bin", "agent");
  run(shared, "kitty", "--config", "NONE", "--class", "agent-terminal", agent, "attach", server.session);
  const terminal = await xWindow("--class", "agent-terminal");
  server.terminal.prompt("Keep the original conversation.");
  await expect.poll(() => server.observer.lines.some((line) => line.turn === "end"), { timeout: 15000 }).toBe(true);
  await expect.poll(terminal.name).toBe(server.terminal.title());
  // A terminal reports a change of its focus, not the focus it starts with.
  await elsewhere.focus();
  await terminal.focus();
  await new Promise((done) => setTimeout(done, 1000));
  await push(shared, server, "In front 428", server.terminal.prompt);
  await new Promise((done) => setTimeout(done, 1500));
  expect(shown().filter(({ title, body }) => (title + body).includes("428"))).toEqual([]);
  await elsewhere.focus();
  await new Promise((done) => setTimeout(done, 1000));
  await push(shared, server, "Behind 759", server.terminal.prompt);
  // kitty gives the whole text as the title. The end of the turn posts its own notification.
  await expect.poll(() => shown().map(({ title }) => title), { timeout: 15000 }).toContain("agent: Behind 759");
  expect(shown().filter(({ title, body }) => (title + body).includes("428"))).toEqual([]);
});
