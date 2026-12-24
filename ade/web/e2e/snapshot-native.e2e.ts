// SnapShots of another app's real windows on macOS (VOX-12, VOX-13). The other app is snapshot-window.swift, so no
// window of the machine's user is read. Three kinds of runs, because macOS grants each permission by itself:
//
// - with Accessibility, the elements come from the real windows and the shortcut from keys posted to the session, while
//   `screencapture` is the fake of media-fixtures.ts;
// - with Screen Recording as well, nothing is fake: the shortcut, the picture and the note;
// - without Screen Recording, the app says what it needs. Nothing here asks the system for a permission.
//
// A run that lacks a permission is skipped, and says which one in the report and in the GitHub summary.
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { appendFileSync, existsSync, mkdtempSync, readFileSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, seedIndex, test } from "./app";
import { addMenu, attached, fakeTools, png, pngSize, removeFakeTools, storedBlobs } from "./media-fixtures";

test.skip(process.platform !== "darwin", "SnapShots are on macOS");

type Permissions = { screen: boolean; accessibility: boolean; keys: boolean };
type Opened = { id: number; width: number; height: number; square: [number, number, number, number] };
type Captured = { name: string; mime: string; data: string }[];

/** The virtual key codes of both Shift keys and both Option keys. */
const SHIFTS = ["56", "60"];
const OPTIONS = ["58", "61"];
const APP = "Snap Fixture";

let folder = "";
const helper = () => join(folder, "snapshot-window");
const ask = (...args: string[]) => execFileSync(helper(), args, { encoding: "utf8", timeout: 10_000 }).trim();
const permissions = () => JSON.parse(ask("probe")) as Permissions;

/** Brings an app to the front of the session. */
async function bring(pid: number) {
  await expect
    .poll(() => {
      ask("front", String(pid));
      return ask("frontmost");
    })
    .toBe(String(pid));
}

/**
 * Brings the app `pid` to the front and presses `keys` in it at once. Another program of the machine may come to the
 * front in between and take them: then they are pressed again. `then` is the app that may have come to the front because
 * of the keys.
 */
async function chord(keys: string[], pid: number, then = pid) {
  await expect(async () => {
    const { before, after } = JSON.parse(ask("chord", String(pid), ...keys)) as { before: number; after: number };
    expect(before === pid && [pid, then].includes(after), `the keys reached ${pid}, not ${before} and ${after}`).toBe(
      true,
    );
  }).toPass({ timeout: 20_000 });
}

test.beforeAll(() => {
  test.setTimeout(180_000);
  folder = realpathSync.native(mkdtempSync(join(tmpdir(), "ade-w2-snap-native-")));
  execFileSync("swiftc", [join(import.meta.dirname, "snapshot-window.swift"), "-o", helper()], { timeout: 170_000 });
});
test.afterAll(() => {
  if (folder) rmSync(folder, { recursive: true, force: true });
});
let other: ChildProcess | undefined;
test.afterEach(() => {
  other?.kill("SIGKILL");
  other = undefined;
  removeFakeTools();
});

/** Skips this test when `granted` is false, and says so where a reader of the run looks. */
function need(granted: boolean, permission: string) {
  if (granted) return;
  const reason = `${test.info().title}: not run, macOS does not grant ${permission} to the test's app on this machine`;
  if (process.env.GITHUB_ACTIONS) console.log(`::warning title=SnapShots not proven::${reason}`);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `- ${reason}\n`);
  test.skip(true, reason);
}

/** The other app. `tell` waits for its answer. */
function fixture() {
  const child = spawn(helper(), ["window"], { stdio: ["pipe", "pipe", "inherit"] });
  other = child;
  const answers = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const tell = async <T>(line: Record<string, unknown>) => {
    child.stdin.write(`${JSON.stringify(line)}\n`);
    return JSON.parse((await answers.next()).value as string) as T;
  };
  return {
    pid: child.pid!,
    tell,
    async open(key: string, title: string, text: string, more: Record<string, unknown> = {}) {
      const opened = await tell<Opened & { settled: number[] }>({ op: "open", key, title, text, ...more });
      expect(opened.settled, `the size of the window ${key} at rest`).toEqual([opened.width, opened.height]);
      return opened;
    },
  };
}

const session = (home: string) => ({
  id: "capture",
  title: "Capture",
  cwd: home,
  updated: 1,
  command: [process.env.ADE_APP!, "--fake-agent"],
});
const noteOf = (files: Captured) => {
  const note = files.find((file) => file.mime === "text/markdown");
  return note && Buffer.from(note.data, "base64").toString("utf8");
};
const notes = (home: string) => storedBlobs(home, ".md").map((path) => readFileSync(path, "utf8"));

async function openSettings(page: Page) {
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "SnapShots", exact: true })
    .click();
  return settings;
}

/** Turns the shortcut on, without the sound. */
async function enable(page: Page) {
  const settings = await openSettings(page);
  await settings.getByRole("combobox", { name: "Snapshot sound" }).click();
  await page.getByRole("option", { name: "Off", exact: true }).click();
  const enabled = settings.getByRole("switch", { name: "Enable SnapShots" });
  await expect(enabled).not.toBeChecked();
  await enabled.click();
  await expect(enabled).toBeEnabled();
  await expect(enabled).toBeChecked();
  await expect(settings.getByRole("alert")).toHaveCount(0);
  await settings.getByRole("button", { name: "Done", exact: true }).click();
}

/** The place the note gives an element, `[x,y width×height]`. */
function place(note: string, element: string) {
  const line = note.split("\n").find((line) => line.trim().startsWith(`- ${element}`));
  const found = line?.match(/\[(\d+),(\d+) (\d+)×(\d+)\]/);
  expect(found, `${element} has a place in:\n${note}`).toBeTruthy();
  return found!.slice(1).map(Number);
}

test("VOX-12: the note is the element tree of the chosen window and never another document's", async ({ launch }) => {
  need(permissions().accessibility, "Accessibility");
  const home = newHome();
  const tools = fakeTools();
  const app = fixture();
  const notesWindow = await app.open("a", "Snap notes", "The first fixture");
  const similar = await app.open("b", "Snap notes 2", "The second fixture", { x: 500 });
  const listed = (...windows: [Opened, string][]) =>
    tools.file(
      "windows.json",
      JSON.stringify(windows.map(([window, title]) => ({ id: window.id, pid: app.pid, app: APP, title }))),
    );
  listed([notesWindow, "Snap notes"], [similar, "Snap notes 2"]);
  tools.file("window.png", png(notesWindow.width * 2, notesWindow.height * 2, [32, 96, 160]));
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir });
  const capture = (window: Opened) =>
    invoke(page, "media_capture", { source: { kind: "window", id: window.id } }) as Promise<Captured>;
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "capture");
    // The way of a person: the add menu, the window, the draft.
    await addMenu(page, "Attach a window snapshot");
    const picker = page.getByRole("dialog", { name: "Attach a window snapshot" });
    await picker.getByRole("button", { name: `${APP}: Snap notes`, exact: true }).click();
    await expect(picker).toHaveCount(0);
    await expect(attached(page, /snapshot-\d+\.png/)).toHaveCount(1);
    await expect(attached(page, /snapshot-\d+\.md/)).toHaveCount(1);
    await expect.poll(() => notes(home)).toHaveLength(1);
    const [note] = notes(home);
    expect(note).toContain(`Snap shot of the window ${APP}: Snap notes.\n`);
    // Roles, names, values and states, one level below what holds them.
    expect(note).toMatch(/^- window "Snap notes"/m);
    expect(note).toMatch(/^ {2}- scroll_area.*\n {4}- text_area value="The first fixture"/m);
    expect(note).toMatch(/^ {2}- button "Save fixture" .*\(disabled\)$/m);
    expect(note).toMatch(/^ {2}- group .*\n( {4}.*\n)* {4}- check_box "Wrap lines" .*\(checked\)$/m);
    expect(note).toMatch(/- close_button/);
    expect(note).toMatch(/- secure_text_field/);
    expect(note).not.toContain("hunter2");
    expect(note).not.toContain("The second fixture");
    // The places are pixels of the picture, which is twice the window's size in points.
    expect(note).toContain(`picture of ${notesWindow.width * 2}×${notesWindow.height * 2} pixels`);
    expect(place(note, 'image description="Red square"')).toEqual(notesWindow.square.map((value) => value * 2));

    // The similar title is another document, and a title that changed since the list is none.
    expect(noteOf(await capture(similar))).toContain('value="The second fixture"');
    await app.tell({ op: "title", key: "a", title: "Snap notes — Edited" });
    expect(noteOf(await capture(notesWindow))).toBe(
      `Snap shot of the window ${APP}: Snap notes.\n\nThe window has no text the accessibility API can read.\n`,
    );
    // Two windows of one title are told apart by their places, and not at all when these are the same too.
    await app.tell({ op: "title", key: "a", title: "Snap notes 2" });
    listed([notesWindow, "Snap notes 2"], [similar, "Snap notes 2"]);
    expect(noteOf(await capture(notesWindow))).toContain('value="The first fixture"');
    const above = await app.open("c", "Snap notes 2", "The third fixture", { over: "b" });
    expect(await app.tell({ op: "place", key: "c" })).toEqual(await app.tell({ op: "place", key: "b" }));
    listed([similar, "Snap notes 2"], [above, "Snap notes 2"]);
    expect(noteOf(await capture(similar))).toContain("The window has no text the accessibility API can read.");
    // An untitled window is known by its place; the title of a window that has one is not taken for untitled.
    const untitled = await app.open("d", "", "The untitled fixture", { x: 950 });
    listed([untitled, ""], [notesWindow, ""]);
    expect(noteOf(await capture(untitled))).toContain('value="The untitled fixture"');
    expect(noteOf(await capture(notesWindow))).toContain("The window has no text the accessibility API can read.");

    // A document too long for the tree gives its text.
    const long = await app.open("e", "Long", "word ".repeat(3000).trim(), { x: 950 });
    listed([long, "Long"]);
    const text = noteOf(await capture(long))!;
    expect(text).toContain("The window has too many elements for a tree, so this is its text.");
    expect(text).toContain("word ".repeat(3000).trim());
    expect(text).not.toContain("hunter2");

    // An app that answers slowly gives what it said in time; one that does not answer gives its picture alone.
    const slow = await app.open("f", "Slow", "The slow fixture", { x: 950, slow: 400 });
    listed([slow, "Slow"]);
    let started = Date.now();
    const partial = noteOf(await capture(slow))!;
    expect(Date.now() - started).toBeLessThan(5_000);
    expect(partial).toContain("Some elements were left out.");
    expect(partial).toContain('value="The slow fixture"');
    // Also when single answers take a second or more, and the next capture does not wait for the ones that never came.
    const slower = await app.open("g", "Slower", "The slower fixture", { x: 950, slow: 5, delay: 1000 });
    listed([slower, "Slower"], [similar, "Snap notes 2"]);
    started = Date.now();
    const some = noteOf(await capture(slower));
    expect(Date.now() - started).toBeLessThan(5_000);
    expect(some).toContain("Some elements were left out.");
    expect(some).toContain('value="The slower fixture"');
    expect(noteOf(await capture(slower))).toContain('value="The slower fixture"');
    listed([similar, "Snap notes 2"]);
    await app.tell({ op: "hang", seconds: 8 });
    await page.waitForTimeout(200);
    started = Date.now();
    const silent = await capture(similar);
    expect(noteOf(silent), "no note").toBeUndefined();
    expect(silent.map((file) => file.mime)).toEqual(["image/png"]);
    expect(Date.now() - started).toBeLessThan(5_000);

    // A window that closes leaves the list, and is not captured.
    await app.tell({ op: "close", key: "b" });
    tools.file("windows.json", "[]");
    await expect(capture(similar)).rejects.toThrow(/The window has closed\./);
  } finally {
    await quit();
  }
});

test("VOX-13: real keys capture the app in front, and recording a new pair pauses the old one", async ({ launch }) => {
  const granted = permissions();
  need(granted.accessibility && granted.keys, "Accessibility");
  const home = newHome();
  const tools = fakeTools();
  const app = fixture();
  const window = await app.open("a", "Snap notes", "The first fixture");
  const list = (title = "Snap notes") =>
    tools.file("windows.json", JSON.stringify([{ id: window.id, pid: app.pid, app: APP, title }]));
  list();
  // The monitor of the system's keys is the real one; the picture is not.
  tools.file("native-shortcut", "");
  seedIndex(home, [session(home)]);
  const { page, quit, process: agent } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir });
  const pictures = attached(page, /snapshot-\d+\.png/);
  const capture = (keys: string[]) => chord(keys, app.pid, agent.pid);
  /** Presses keys that must do nothing, and gives a capture the time it would take. */
  const quiet = async (keys: string[], count: number) => {
    await chord(keys, app.pid);
    await page.waitForTimeout(1_500);
    await expect(pictures).toHaveCount(count);
    expect(ask("frontmost"), "Agent stays behind").not.toBe(String(agent.pid));
  };
  const front = () =>
    expect.poll(() => ask("frontmost"), { message: "Agent comes to the front" }).toBe(String(agent.pid));
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "capture");
    const prompt = page.locator('textarea[data-slot="prompt-input-textarea"]').first();
    await prompt.fill("leave this unsent");
    await quiet(SHIFTS, 0);
    await enable(page);
    await capture(SHIFTS);
    await expect(pictures).toHaveCount(1);
    await front();
    await expect.poll(() => notes(home)).toEqual([expect.stringContaining('value="The first fixture"')]);
    await expect(prompt).toHaveValue("leave this unsent");
    // Another pair is not the shortcut.
    await quiet(OPTIONS, 1);

    // Recording pauses the old pair. Agent gets no capture from keys pressed in itself, and a recording ends once Agent
    // loses the front, so that end is held back: the pair then goes to the other app while the recording still runs.
    const settings = await openSettings(page);
    const record = settings.getByRole("button", { name: "Record snapshot shortcut" });
    await page.evaluate(() => {
      const hold = (event: Event) => event.stopImmediatePropagation();
      globalThis.addEventListener("blur", hold, true);
      globalThis.addEventListener("release-blur", () => globalThis.removeEventListener("blur", hold, true), {
        once: true,
      });
    });
    await record.click();
    await expect(record).toHaveText("Recording shortcut…");
    await chord(SHIFTS, app.pid);
    await page.waitForTimeout(1_500);
    expect(storedBlobs(home, ".png")).toHaveLength(1);
    expect(ask("frontmost"), "Agent stays behind").not.toBe(String(agent.pid));
    await expect(record).toHaveText("Recording shortcut…");
    await bring(agent.pid!);
    await page.evaluate(() => globalThis.dispatchEvent(new Event("release-blur")));
    await page.keyboard.press("Escape");
    await expect(record).toHaveText("⇧ ← + ⇧ →");
    // Pressed in Agent, the old pair becomes the new choice.
    const press = async (keys: string[]) => {
      await record.click();
      await expect(record).toHaveText("Recording shortcut…");
      await chord(keys, agent.pid!);
    };
    await press(SHIFTS);
    await expect(record).toHaveText("⇧ ← + ⇧ →");
    await page.waitForTimeout(1_500);
    expect(storedBlobs(home, ".png")).toHaveLength(1);
    await press(OPTIONS);
    await expect(record).toHaveText("⌥ ← + ⌥ →");
    await settings.getByRole("button", { name: "Done", exact: true }).click();
    // The new pair works at once, and the old one no longer does.
    await quiet(SHIFTS, 1);
    await capture(OPTIONS);
    await expect(pictures).toHaveCount(2);
    await front();

    // The window goes away while it is captured: nothing is attached, and the app says why.
    tools.tool(
      "screencapture",
      `here="$(dirname "$0")"\nfor last; do :; done\ncp "$here/window.png" "$last"\necho '[]' > "$here/windows.json"\n`,
    );
    await capture(OPTIONS);
    await expect(page.getByText("The captured window changed or closed. Try again.").first()).toBeVisible();
    await expect(pictures).toHaveCount(2);
    await capture(OPTIONS);
    await expect(page.getByText("No visible window in the active application.").first()).toBeVisible();

    // Turned off, the keys are the other app's alone.
    list();
    const again = await openSettings(page);
    await again.getByRole("switch", { name: "Enable SnapShots" }).click();
    await expect(again.getByRole("switch", { name: "Enable SnapShots" })).not.toBeChecked();
    await again.getByRole("button", { name: "Done", exact: true }).click();
    await quiet(OPTIONS, 2);
    await expect(prompt).toHaveValue("leave this unsent");
  } finally {
    await quit();
  }
});

test("VOX-12, VOX-13: both Shift keys attach the real picture and elements of the window in front", async ({
  launch,
}) => {
  const granted = permissions();
  need(granted.accessibility && granted.keys, "Accessibility");
  need(granted.screen, "Screen Recording");
  const home = newHome();
  const app = fixture();
  await app.open("b", "Snap notes 2", "The second fixture", { x: 500 });
  const window = await app.open("a", "Snap notes", "The first fixture");
  seedIndex(home, [session(home)]);
  // No ADE_MEDIA_TOOLS: the windows, the picture, the elements and the keys are the system's.
  const { page, quit, process: agent } = await launch(home);
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "capture");
    expect(await invoke(page, "media_permissions")).toMatchObject({
      screen_recording: "granted",
      accessibility: "granted",
    });
    const prompt = page.locator('textarea[data-slot="prompt-input-textarea"]').first();
    await prompt.fill("leave this unsent");
    await enable(page);
    await app.tell({ op: "front", key: "a" });
    await chord(SHIFTS, app.pid, agent.pid);
    await expect(attached(page, /snapshot-\d+\.png/)).toHaveCount(1, { timeout: 15_000 });
    await expect(attached(page, /snapshot-\d+\.md/)).toHaveCount(1);
    await expect.poll(() => ask("frontmost"), { message: "Agent comes to the front" }).toBe(String(agent.pid));
    await expect(prompt).toHaveValue("leave this unsent");

    await expect.poll(() => storedBlobs(home, ".png")).toHaveLength(1);
    await expect.poll(() => notes(home)).toHaveLength(1);
    const [picture] = storedBlobs(home, ".png");
    const [note] = notes(home);
    const size = pngSize(readFileSync(picture));
    const scale = size.width / window.width;
    expect([1, 2]).toContain(scale);
    expect(size.height).toBe(window.height * scale);
    expect(note).toMatch(/^- window "Snap notes"/m);
    expect(note).toContain('value="The first fixture"');
    expect(note).not.toContain("The second fixture");
    // The note's place of the red square is where the picture is red, and beside it the picture is not.
    const [x, y, width, height] = place(note, 'image description="Red square"');
    expect([x, y, width, height]).toEqual(window.square.map((value) => value * scale));
    const pixel = (x: number, y: number) =>
      (JSON.parse(ask("pixel", picture, String(x), String(y))) as { rgb: [number, number, number] }).rgb;
    const [red, green, blue] = pixel(x + width / 2, y + height / 2);
    expect(red).toBeGreaterThan(200);
    expect(Math.max(green, blue)).toBeLessThan(90);
    expect(Math.min(...pixel(x + width + 8, y + height / 2).slice(1))).toBeGreaterThan(20);

    // A window that closed after it was listed is not captured.
    const source = { kind: "window", id: window.id };
    await app.tell({ op: "close", key: "a" });
    await expect
      .poll(async () => JSON.stringify(await invoke(page, "media_sources")).includes(`"id":${window.id},`))
      .toBe(false);
    await expect(invoke(page, "media_capture", { source })).rejects.toThrow(/The window has closed\./);
  } finally {
    await quit();
  }
});

test("VOX-12, VOX-13: without Screen Recording the shortcut stays off and says what it needs", async ({ launch }) => {
  test.skip(permissions().screen, "macOS grants Screen Recording on this machine; the real capture runs instead");
  const home = newHome();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home);
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "capture");
    const settings = await openSettings(page);
    const enabled = settings.getByRole("switch", { name: "Enable SnapShots" });
    await enabled.click();
    await expect(settings.getByRole("alert")).toHaveText("Allow Screen Recording for Agent before enabling SnapShots.");
    await expect(enabled).not.toBeChecked();
    await settings.getByRole("button", { name: "Check access", exact: true }).click();
    await expect(settings.getByText(/^Access denied\. Enable Agent/).first()).toBeVisible();
    await settings.getByRole("button", { name: "Done", exact: true }).click();
    // The add menu's dialog says it too. Only opening it takes no picture and shows no prompt.
    await addMenu(page, "Attach a window snapshot");
    await expect(
      page.getByRole("dialog", { name: "Attach a window snapshot" }).getByText(/Screen Recording/),
    ).toBeVisible();
    expect(existsSync(join(home, ".agents", "app", "blobs"))).toBe(false);
  } finally {
    await quit();
  }
});
