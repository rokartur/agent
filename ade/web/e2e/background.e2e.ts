// OPS-03, OPS-04, OPS-05 in the built app: Settings → Background activity, the footer's keep awake button with the
// process that holds the computer awake, and what a start does with the threads a quit cut off. Every home is a
// synthetic one of the harness and the agent is the fake one; nothing here installs a service or changes the system.
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import {
  closeWindow,
  expect,
  invoke,
  launchAgain,
  newHome,
  readIndex,
  readSession,
  seedIndex,
  seedSession,
  seesWindows,
  test,
  windowsOf,
} from "./app";

const FAST = { ADE_FAKE_CHUNKS: "3", ADE_FAKE_RATE: "1000" };
const fakeAgent = () => [process.env.ADE_APP!, "--fake-agent"];
/** `resume::PROMPT` of ade/host/src/background/resume.rs: what the app sends a thread it resumes. */
const RESUME =
  "Resume working. Agent restarted while this turn ran, so a command or an edit it started may have finished or may still be running. Before you repeat one that changes state, check that it did not take effect and is not still running; if you cannot tell, say so instead of repeating it.";

/** The device's settings as the window's store keeps them; `~/.agents/settings.json` beside it is the CLI's. */
const settingsFile = (home: string) => join(home, ".agents", "app", "settings.json");
const saved = (home: string): Record<string, unknown> =>
  existsSync(settingsFile(home))
    ? (JSON.parse(readFileSync(settingsFile(home), "utf8")) as Record<string, unknown>)
    : {};
function writeSettings(home: string, settings: Record<string, unknown>) {
  mkdirSync(join(home, ".agents", "app"), { recursive: true });
  writeFileSync(settingsFile(home), JSON.stringify(settings, null, 2));
}

const meta = (cwd: string, id: string, updated: number, more: Record<string, unknown> = {}) => ({
  id,
  title: id,
  cwd,
  updated,
  command: fakeAgent(),
  agent_session: `fake-${id}`,
  working: true,
  ...more,
});
const records = (events: unknown[]) => events.map((event, seq) => ({ seq, at: 1_000 * seq, event }));
const user = (text: string) => ({ type: "user", text, attachments: [] });
const START = { type: "turn_start" };
const end = (stop_reason: string) => ({ type: "turn_end", stop_reason });
/** A turn the quit cut off: started, with part of a reply and no end. */
const cutOff = [user("go"), START, { type: "agent_text", text: "partial" }];
/** A resume the next quit cut off, as the log keeps it once the thread was opened again. */
const cutRecovery = [user(RESUME), START, end("aborted")];

/** The prompts in a thread's log, the user's and the app's. */
const prompts = (home: string, id: string) =>
  readSession(home, id)
    .map((record) => record.event as { type: string; text?: string })
    .filter((event) => event.type === "user")
    .map((event) => event.text);
const working = (home: string, id: string) => readIndex(home).findLast((record) => record.id === id)?.working ?? false;

async function openBackground(page: Page) {
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Background activity", exact: true })
    .click();
  return settings;
}

async function chooseProfile(page: Page, name: string) {
  const profile = page.getByRole("combobox", { name: "Background activity profile" });
  await profile.click();
  await page.getByRole("option", { name, exact: true }).click();
  // The focus comes back to the list a moment after it closes: a key pressed before that would open it again.
  await expect(page.getByRole("option")).toHaveCount(0);
  // Custom's values are set in a dialog, which opens with it.
  if (name === "Custom") await expect(custom(page)).toBeVisible();
  else await expect(profile).toBeFocused();
}

const custom = (page: Page) => page.getByRole("dialog", { name: "Background activity", exact: true });
async function configure(page: Page) {
  await page.getByRole("button", { name: "Configure background activity" }).click();
  await expect(custom(page)).toBeVisible();
  return custom(page);
}
async function done(page: Page) {
  await custom(page).getByRole("button", { name: "Done", exact: true }).click();
  await expect(custom(page)).toHaveCount(0);
}

test("Background activity: a profile is saved at once, and Custom keeps its values across another profile and a restart (OPS-03)", async ({
  launch,
}) => {
  const home = newHome();
  let app = await launch(home, FAST);
  let settings = await openBackground(app.page);
  const profile = () => settings.getByRole("combobox", { name: "Background activity profile" });
  const git = () => custom(app.page).getByRole("spinbutton", { name: "Git fetch interval" });
  const configured = () => settings.getByRole("button", { name: "Configure background activity" });
  await expect(profile()).toContainText("Balanced");
  await expect(settings.getByText("Automatic pull fetches again every 30 seconds.", { exact: false })).toBeVisible();
  // The line follows the machine the suite runs on: its screen may be locked.
  await expect(settings.getByTestId("background-pause")).toHaveText(/^(Running now\.|Paused now: .+)$/);
  // The default writes nothing, and its values are not offered for editing.
  expect(saved(home).background_activity).toBeUndefined();
  await expect(configured()).toHaveCount(0);

  // Custom starts from the values in effect and saves each change.
  await chooseProfile(app.page, "Custom");
  await expect(git()).toHaveValue("30");
  await git().fill("45");
  await git().press("Enter");
  await custom(app.page).getByRole("switch", { name: "Pause on battery" }).click();
  const own = {
    git_fetch_seconds: 45,
    health_check_seconds: 300,
    power_check_seconds: 30,
    pause_when_locked: true,
    pause_on_low_power: true,
    pause_on_battery: true,
  };
  await expect.poll(() => saved(home).background_activity).toEqual({ profile: "custom", custom: own });

  // A value out of bounds is not saved and says so; Escape puts the saved one back and the dialog stays.
  await git().fill("3");
  await git().press("Enter");
  const refused = custom(app.page).locator("#background-git-fetch-seconds").getByRole("alert");
  await expect(refused).toHaveText("Not saved. Enter 0 or a whole number from 5 to 86400.");
  await expect(git()).toHaveAttribute("aria-invalid", "true");
  expect(saved(home).background_activity).toEqual({ profile: "custom", custom: own });
  await git().press("Escape");
  await expect(git()).toHaveValue("45");
  await expect(refused).toHaveCount(0);
  await done(app.page);
  await expect(profile()).toBeVisible();
  await expect(configured()).toBeVisible();

  // Another profile takes effect and leaves Custom's values in the file.
  await chooseProfile(app.page, "Performance");
  await expect(settings.getByText("Automatic pull fetches again every 15 seconds.", { exact: false })).toBeVisible();
  await expect.poll(() => saved(home).background_activity).toEqual({ profile: "performance", custom: own });
  await chooseProfile(app.page, "Battery saver");
  await expect(profile()).toContainText("Battery saver");
  await expect(configured()).toHaveCount(0);
  await expect(settings.getByText("Automatic pull fetches once and not again.", { exact: false })).toBeVisible();
  await expect.poll(() => saved(home).background_activity).toEqual({ profile: "battery-saver", custom: own });

  // Back on Custom the values are the user's own again.
  await chooseProfile(app.page, "Custom");
  await expect(git()).toHaveValue("45");
  await expect(custom(app.page).getByRole("switch", { name: "Pause on battery" })).toBeChecked();
  await expect.poll(() => saved(home).background_activity).toEqual({ profile: "custom", custom: own });
  await app.quit();

  app = await launch(home, FAST);
  settings = await openBackground(app.page);
  await expect(profile()).toContainText("Custom");
  await configure(app.page);
  await expect(git()).toHaveValue("45");
  await done(app.page);
  // The reset goes back to Balanced and takes the key out of the file.
  await settings.getByRole("button", { name: "Reset background activity to default" }).click();
  await expect(profile()).toContainText("Balanced");
  await expect.poll(() => saved(home).background_activity).toBeUndefined();
  await app.quit();
});

/** A Git command of the test's own: its own identity, and none of the machine's configuration. */
function git(cwd: string, ...args: string[]) {
  return execFileSync("git", args, {
    cwd,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
    env: {
      ...process.env,
      GIT_CONFIG_GLOBAL: join(cwd, "no-such-gitconfig"),
      GIT_CONFIG_NOSYSTEM: "1",
      GIT_AUTHOR_NAME: "E2E",
      GIT_AUTHOR_EMAIL: "e2e@example.invalid",
      GIT_COMMITTER_NAME: "E2E",
      GIT_COMMITTER_EMAIL: "e2e@example.invalid",
    },
  }).trim();
}

test("automatic pull repeats on the profile's Git fetch interval, never beside a turn, and not at all at 0 (OPS-03)", async ({
  launch,
}) => {
  test.setTimeout(150_000);
  const home = newHome();
  // The remote is a bare repository in the test's own home: nothing leaves the machine.
  const [origin, other, work] = ["origin.git", "other", "work"].map((name) => join(home, name));
  git(home, "init", "-q", "--bare", "-b", "main", origin);
  git(home, "clone", "-q", origin, other);
  /** A commit someone else pushed. */
  const pushed = (name: string) => {
    writeFileSync(join(other, name), name);
    git(other, "add", name);
    git(other, "commit", "-q", "-m", name);
    git(other, "push", "-q", "origin", "HEAD:main");
    return git(other, "rev-parse", "HEAD");
  };
  pushed("one");
  git(home, "clone", "-q", origin, work);
  const head = () => git(work, "rev-parse", "HEAD");

  // Custom with no pause, since the machine the suite runs on may be locked; five seconds is the shortest interval.
  const values = {
    git_fetch_seconds: 5,
    health_check_seconds: 300,
    power_check_seconds: 30,
    pause_when_locked: false,
    pause_on_low_power: false,
    pause_on_battery: false,
  };
  writeSettings(home, { background_activity: { profile: "custom", custom: values } });
  writeFileSync(join(home, ".agents", "app", "forge.json"), JSON.stringify({ auto_pull: true }));
  seedIndex(home, [meta(work, "t", 1, { working: false })]);
  seedSession(home, "t", records([user("first"), START, { type: "agent_text", text: "done" }, end("end_turn")]));

  const app = await launch(home, FAST);
  // Wide enough for the thread's details to sit beside the chat: automatic pull works while they are open, whether
  // or not Settings show the Git actions row in them.
  const cdp = await app.page.context().newCDPSession(app.page);
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 1440,
    height: 780,
    deviceScaleFactor: 2,
    mobile: false,
  });
  const toggle = app.page.getByRole("button", { name: "Toggle thread details panel" });
  if ((await toggle.getAttribute("aria-pressed")) !== "true") await toggle.click();
  const details = app.page.getByRole("region", { name: "Thread details", exact: true });
  await expect(details).toBeVisible();

  // The remote gets a commit: the repeat fetches it and fast-forwards the clean checkout, with nothing clicked.
  const two = pushed("two");
  await expect.poll(head, { timeout: 30_000, message: "the repeat pulls what the remote got" }).toBe(two);

  // While a turn runs nothing is pulled under it, however many intervals pass.
  const thread = app.page.getByTestId("chat");
  const composer = thread.getByRole("textbox", { name: "Message" });
  await composer.fill("hold");
  await composer.press("Enter");
  await expect(thread.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
  // A pull that began just before the turn has ended by now.
  await app.page.waitForTimeout(1_500);
  const three = pushed("three");
  await app.page.waitForTimeout(12_000);
  expect(head(), "no pull beside a running turn").toBe(two);
  await thread.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(thread.getByRole("button", { name: "Send message" })).toBeVisible();
  await expect.poll(head, { timeout: 30_000, message: "the repeat goes on once the turn ended" }).toBe(three);

  // At 0 automatic pull fetches once, as the details open, and not again.
  await invoke(app.page, "background_set_custom", { values: { ...values, git_fetch_seconds: 0 } });
  await app.page.waitForTimeout(1_500);
  pushed("four");
  await app.page.waitForTimeout(12_000);
  expect(head(), "no repeat while the interval is 0").toBe(three);
  await app.quit();
});

test("keep awake: the footer button holds the computer awake while a turn runs and lets go with the switch, the turn and the app (OPS-04)", async ({
  launch,
}) => {
  test.skip(process.platform !== "darwin", "The hold is a caffeinate process on macOS; the probe is pgrep.");
  const home = newHome();
  seedIndex(home, [meta(home, "t", 1, { working: false })]);
  seedSession(home, "t", records([user("first"), START, { type: "agent_text", text: "done" }, end("end_turn")]));
  const app = await launch(home, FAST);
  const pid = app.process.pid!;
  /** The app's own caffeinate, by its parent. */
  const holds = () => spawnSync("/usr/bin/pgrep", ["-P", String(pid), "-x", "caffeinate"]).status === 0;
  /** Any caffeinate that waits on the app's pid, whoever its parent is now. */
  const leftBehind = () => spawnSync("/usr/bin/pgrep", ["-f", `caffeinate -i -w ${pid}$`]).status === 0;
  const thread = app.page.getByTestId("chat");
  const composer = thread.getByRole("textbox", { name: "Message" });
  const button = app.page.getByTestId("keep-awake");

  // On by default, and nothing is held while no turn runs.
  await expect(button).toHaveAttribute("aria-pressed", "true");
  await expect(button).toHaveAccessibleName("Keep awake while agents work");
  expect(holds()).toBe(false);

  // The fake agent holds a prompt of "hold" until it is cancelled.
  await composer.fill("hold");
  await composer.press("Enter");
  await expect(thread.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
  await expect.poll(holds, { message: "caffeinate runs while the turn does" }).toBe(true);
  await button.hover();
  await expect(button).toHaveAttribute("data-held", "true");

  // Off: the process ends at once though the turn runs on, and the setting is saved.
  await button.click();
  await expect(button).toHaveAttribute("aria-pressed", "false");
  await expect.poll(holds, { message: "the switch ends caffeinate" }).toBe(false);
  await expect(button).toHaveAttribute("data-held", "false");
  await expect(thread.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
  await expect.poll(() => saved(home).keep_awake).toBe(false);

  // On again while the turn runs: the hold is taken again.
  await button.click();
  await expect(button).toHaveAttribute("aria-pressed", "true");
  await expect.poll(holds, { message: "the switch takes the hold for the running turn" }).toBe(true);

  // The turn's end lets the computer sleep.
  await thread.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(thread.getByRole("button", { name: "Send message" })).toBeVisible();
  await expect.poll(holds, { message: "caffeinate ends with the last turn" }).toBe(false);

  // Settings shows the same switch and what it does now.
  const settings = await openBackground(app.page);
  await expect(settings.getByRole("switch", { name: "Keep awake while agents work" })).toBeChecked();
  await expect(settings.getByTestId("keep-awake-status")).toHaveText(
    "On. No turn runs now, so the computer may sleep.",
  );
  // Done leaves Settings for the thread it was opened over.
  await settings.getByRole("button", { name: "Done", exact: true }).click();
  await expect(composer).toBeVisible();

  // A quit in the middle of a turn leaves no caffeinate behind.
  await composer.fill("hold");
  await composer.press("Enter");
  await expect(thread.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
  await expect.poll(holds).toBe(true);
  await app.quit();
  await expect.poll(leftBehind, { message: "no caffeinate outlives the app" }).toBe(false);
});

test("continue after restarts: only the turn a quit cut off is resumed, once, and the page says what was left (OPS-05)", async ({
  launch,
}) => {
  const home = newHome();
  writeSettings(home, { resume_on_start: true });
  const waits = (event: Record<string, unknown>) => records([user("go"), START, event]);
  seedIndex(home, [
    meta(home, "finished", 1),
    meta(home, "archived", 2, { archived: true }),
    meta(home, "approval", 3),
    meta(home, "question", 4),
    meta(home, "secret", 5),
    // The newest, so the window shows it.
    meta(home, "cut", 6),
  ]);
  seedSession(home, "finished", records([...cutOff, end("end_turn")]));
  seedSession(home, "archived", records(cutOff));
  seedSession(
    home,
    "approval",
    waits({
      type: "permission",
      request: 7,
      title: "Run a command",
      options: [{ id: "allow", name: "Allow", kind: "allow_once" }],
      tool: {},
    }),
  );
  seedSession(
    home,
    "question",
    waits({
      type: "question",
      request: 8,
      message: "Which branch?",
      schema: { type: "object", properties: { branch: { type: "string" } } },
    }),
  );
  seedSession(
    home,
    "secret",
    waits({
      type: "question",
      request: 9,
      message: "The deploy token?",
      schema: { type: "object", properties: { token: { type: "string", format: "password" } } },
    }),
  );
  seedSession(home, "cut", records(cutOff));

  let app = await launch(home, FAST);
  // The cut-off turn gets the resume prompt, and its turn runs to the end like any other.
  await expect.poll(() => prompts(home, "cut"), { message: "the cut-off thread is resumed" }).toEqual(["go", RESUME]);
  await app.page.locator('[data-session="cut"]').click();
  await expect(app.page.getByTestId("chat").locator('[data-row="user"]').last()).toContainText("Resume working.");
  await expect.poll(() => working(home, "cut")).toBe(false);
  // The others get no prompt and stop reading as working: nothing runs in them after a start.
  for (const id of ["finished", "archived", "approval", "question", "secret"]) {
    await expect.poll(() => working(home, id), { message: `${id} is settled` }).toBe(false);
    expect(prompts(home, id), id).toEqual(["go"]);
  }

  let settings = await openBackground(app.page);
  await expect(settings.getByRole("switch", { name: "Continue threads after restarts" })).toBeChecked();
  await expect(settings.getByTestId("resume-report")).toHaveText("This start resumed 1 and left 5 as they were.");
  const rows = settings.getByRole("list", { name: "Threads cut off before this start" }).getByRole("listitem");
  await expect(rows).toHaveCount(6);
  const row = (title: string) => rows.filter({ has: app.page.getByText(title, { exact: true }) });
  await expect(row("cut")).toContainText("Resumed.");
  await expect(row("finished")).toContainText("Left as it was: its turn had ended.");
  await expect(row("archived")).toContainText("Left as it was: it is archived.");
  await expect(row("approval")).toContainText("Left as it was: it waits for your approval.");
  await expect(row("question")).toContainText("Left as it was: it waits for your answer.");
  await expect(row("secret")).toContainText("Left as it was: it waits for a secret from you.");
  await app.quit();

  // The resumed turn ended, so the next start finds nothing to resume and sends nothing twice.
  app = await launch(home, FAST);
  settings = await openBackground(app.page);
  await expect(settings.getByTestId("resume-report")).toHaveText("This start found no thread that was cut off.");
  expect(prompts(home, "cut")).toEqual(["go", RESUME]);
  for (const id of ["finished", "archived", "approval", "question", "secret"])
    expect(prompts(home, id), id).toEqual(["go"]);
  await app.quit();
});

test("a quit during a running turn leaves it cut off: the next start resumes it, or says that the app closed (OPS-05, OPS-17)", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [meta(home, "t", 1, { working: false })]);
  seedSession(home, "t", records([user("first"), START, { type: "agent_text", text: "done" }, end("end_turn")]));
  const events = () => readSession(home, "t").map((record) => (record.event as { type: string }).type);
  const quitDuringTurn = async () => {
    const app = await launch(home, FAST);
    const thread = app.page.getByTestId("chat");
    const composer = thread.getByRole("textbox", { name: "Message" });
    // The fake agent holds this prompt, and dies on the quit's SIGTERM while the app still shuts down.
    await composer.fill("hold");
    await composer.press("Enter");
    await expect(thread.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
    await expect.poll(() => working(home, "t")).toBe(true);
    await app.quit();
    // The agent's end is the quit's doing: no error and no end of the turn.
    expect(events().slice(events().lastIndexOf("turn_start"))).not.toContain("turn_end");
    expect(events()).not.toContain("error");
    expect(working(home, "t")).toBe(true);
  };

  await quitDuringTurn();
  let app = await launch(home, FAST);
  await expect.poll(() => working(home, "t")).toBe(false);
  expect(prompts(home, "t")).toEqual(["first", "hold"]);
  const thread = app.page.getByTestId("chat");
  await thread.getByRole("textbox", { name: "Message" }).fill("more");
  await thread.getByRole("textbox", { name: "Message" }).press("Enter");
  await expect(thread).toContainText("Interrupted: the app closed during this turn");
  await expect
    .poll(() => readSession(home, "t").at(-1)?.event)
    .toMatchObject({ type: "turn_end", stop_reason: "end_turn" });
  await app.quit();

  writeSettings(home, { ...saved(home), resume_on_start: true });
  await quitDuringTurn();
  app = await launch(home, FAST);
  await expect.poll(() => prompts(home, "t")).toEqual(["first", "hold", "more", "hold", RESUME]);
  await expect.poll(() => working(home, "t")).toBe(false);
  await app.quit();
});

test("continue after restarts is off until the user turns it on: a start resumes nothing and the switch is for the next one (OPS-05)", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [meta(home, "cut", 1)]);
  seedSession(home, "cut", records(cutOff));
  const app = await launch(home, FAST);
  // Nothing runs in the thread after a start, so it stops reading as working; it gets no prompt.
  await expect.poll(() => working(home, "cut")).toBe(false);
  expect(prompts(home, "cut")).toEqual(["go"]);

  const settings = await openBackground(app.page);
  const toggle = settings.getByRole("switch", { name: "Continue threads after restarts" });
  await expect(toggle).not.toBeChecked();
  await expect(settings.getByTestId("resume-report")).toHaveText("This start left 1 thread as it was.");
  await expect(settings.getByRole("list", { name: "Threads cut off before this start" })).toContainText(
    "Left as it was: continuing after restarts is off.",
  );

  // Turning it on saves the key. It is for the next start: this one sends nothing.
  await toggle.click();
  await expect(toggle).toBeChecked();
  await expect.poll(() => saved(home).resume_on_start).toBe(true);
  expect(prompts(home, "cut")).toEqual(["go"]);
  await app.quit();
});

test("continue after restarts stops after three resumes in a row were cut off, and not after two (OPS-05)", async ({
  launch,
}) => {
  const home = newHome();
  writeSettings(home, { resume_on_start: true });
  seedIndex(home, [meta(home, "loop", 1), meta(home, "twice", 2)]);
  const first = [user("go"), START, end("aborted")];
  // The third resume was running when the app went down.
  seedSession(home, "loop", records([...first, ...cutRecovery, ...cutRecovery, user(RESUME), START]));
  seedSession(home, "twice", records([...first, ...cutRecovery, user(RESUME), START]));

  const app = await launch(home, FAST);
  await expect
    .poll(() => prompts(home, "twice"), { message: "two cut-off resumes leave room for a third" })
    .toEqual(["go", RESUME, RESUME, RESUME]);
  await expect.poll(() => working(home, "loop"), { message: "the looping thread waits for its user" }).toBe(false);
  expect(prompts(home, "loop")).toEqual(["go", RESUME, RESUME, RESUME]);

  const settings = await openBackground(app.page);
  await expect(settings.getByTestId("resume-report")).toHaveText("This start resumed 1 and left 1 as they were.");
  const rows = settings.getByRole("list", { name: "Threads cut off before this start" }).getByRole("listitem");
  await expect(rows.filter({ has: app.page.getByText("loop", { exact: true }) })).toContainText(
    "Left as it was: 3 resumes in a row were cut off. Send it a message to go on.",
  );
  await expect(rows.filter({ has: app.page.getByText("twice", { exact: true }) })).toContainText("Resumed.");
  // Still no fourth prompt once the start has done all it does.
  expect(prompts(home, "loop")).toEqual(["go", RESUME, RESUME, RESUME]);
  await app.quit();
});

test("OPS-03 the Providers page checks installed agents again at the custom interval", async ({ launch }) => {
  test.skip(process.platform === "win32", "The local version recorder uses a POSIX shell.");
  test.setTimeout(75000);
  const home = newHome();
  const bin = join(home, "tools");
  mkdirSync(bin);
  writeFileSync(
    join(bin, "agent"),
    '#!/bin/sh\nif [ "$1" = "--version" ]; then echo check >> "$HOME/checks"; echo "agent 0.1.142"; fi\n',
    { mode: 0o700 },
  );
  const checks = () => {
    const file = join(home, "checks");
    return existsSync(file) ? readFileSync(file, "utf8").trim().split("\n").length : 0;
  };
  writeSettings(home, {
    background_activity: {
      profile: "custom",
      custom: {
        git_fetch_seconds: 0,
        health_check_seconds: 30,
        power_check_seconds: 30,
        pause_when_locked: false,
        pause_on_low_power: false,
        pause_on_battery: false,
      },
    },
  });
  const { page } = await launch(home, { ...FAST, PATH: [bin, "/usr/bin", "/bin"].join(":") });
  const settings = await openBackground(page);
  const values = await configure(page);
  await expect(values.getByRole("spinbutton", { name: "Provider health interval" })).toHaveValue("30");
  await done(page);
  await settings
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Providers", exact: true })
    .click();
  await expect(settings.locator('button[data-provider="agent"]')).toBeVisible();
  await expect.poll(checks).toBeGreaterThan(0);
  // Both built-in Agent transports can ask for the version when the page first opens.
  await page.waitForTimeout(3000);
  const initial = checks();
  const started = Date.now();
  await expect.poll(checks, { timeout: 42000 }).toBeGreaterThan(initial);
  expect(Date.now() - started).toBeGreaterThan(20000);
});

/** What starts Agent at login: a launch agent's file on macOS, a value of the user's Run key on Windows. */
function loginItem(home: string) {
  const file = join(home, "Library", "LaunchAgents", "com.rokartur.agent.window.plist");
  if (process.platform !== "win32")
    return {
      read: () => (existsSync(file) ? readFileSync(file, "utf8") : ""),
      write: (text: string) => writeFileSync(file, text),
      remove: () => rmSync(file),
    };
  const run = (command: string, ...args: string[]) =>
    spawnSync(
      "reg",
      [command, String.raw`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, "/v", "Agent", ...args],
      { encoding: "utf8" },
    );
  return {
    read: () => /REG_SZ\s+(.+)/.exec(run("query").stdout)?.[1]?.trim() ?? "",
    write: (text: string) => expect(run("add", "/t", "REG_SZ", "/d", text, "/f").status).toBe(0),
    remove: () => expect(run("delete", "/f").status).toBe(0),
  };
}

test("CMD-92 the switches decide what closing the window does, and the login item is the file itself", async ({
  launch,
}) => {
  test.skip(!seesWindows, "asks macOS, or Windows in CI, for the windows on the screen");
  const home = newHome();
  seedIndex(home, [meta(home, "a", 1, { working: false })]);
  const item = loginItem(home);
  const app = await launch(home, FAST, { bundled: true });
  const pid = app.process.pid!;
  await expect.poll(() => windowsOf(pid)).toBe(1);
  const settings = await openBackground(app.page);
  const stay = settings.getByRole("switch", { name: "Keep working after the window closes" });
  const login = settings.getByRole("switch", { name: "Start Agent at login" });
  await expect(stay).not.toBeChecked();
  await expect(login).not.toBeChecked();
  await login.click();
  await expect(login).toBeChecked();
  expect(item.read()).toContain("--background");
  // Taken away or put back outside Agent: a page opened again shows what the file says, not what was last chosen.
  const text = item.read();
  const reopen = async () => {
    await app.page.keyboard.press("Escape");
    await expect(settings).toHaveCount(0);
    await openBackground(app.page);
  };
  item.remove();
  await reopen();
  await expect(login).not.toBeChecked();
  item.write(text);
  await reopen();
  await expect(login).toBeChecked();
  await login.click();
  await expect(login).not.toBeChecked();
  expect(item.read()).toBe("");
  expect(JSON.stringify(saved(home))).not.toContain("login");

  await stay.click();
  await expect.poll(() => saved(home).run_in_background).toBe(true);
  await closeWindow(app.page, pid);
  await expect.poll(() => windowsOf(pid)).toBe(0);
  expect(app.process.exitCode, "hidden, still at work").toBeNull();
  expect(await launchAgain(home, [])).toBe(0);
  await expect.poll(() => windowsOf(pid)).toBe(1);
  await stay.click();
  await expect.poll(() => saved(home).run_in_background ?? false).toBe(false);
  const closed = new Promise((resolve) => app.process.once("exit", resolve));
  await closeWindow(app.page, pid).catch(() => {});
  expect(await closed, "without it, closing the window ends Agent").toBe(0);
  await app.quit();
});
