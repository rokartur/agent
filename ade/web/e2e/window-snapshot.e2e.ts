// Pictures and recordings of a chosen window or device, from the composer's add menu to the draft's attachments
// (plans/ade-t3-evidence/media.md, CP-01…CP-07). The windows, devices and tools are the fakes of media-fixtures.ts.
import { execFileSync, spawn } from "node:child_process";
import { existsSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { expect, invoke, newHome, seedIndex, test } from "./app";
import {
  FAKE_VIDEO,
  NEEDS_INTERRUPTS,
  UDID,
  addMenu,
  attached,
  fakeTools,
  interruptsArrive,
  pngSize,
  removeFakeTools,
  storedBlobs,
} from "./media-fixtures";

test.skip(process.platform === "win32", "the fake capture tools are sh scripts");
test.afterEach(removeFakeTools);

const session = (home: string) => ({
  id: "capture",
  title: "Capture",
  cwd: home,
  updated: 1,
  command: [process.env.ADE_APP!, "--fake-agent"],
});
const NOTE = (label: string) =>
  `Snap shot of the window ${label}.\n\nThe window has no text the accessibility API can read.\n`;

test("the app lists the windows and devices it could capture, and listing captures nothing", async ({ launch }) => {
  const home = newHome();
  const tools = fakeTools();
  seedIndex(home, [session(home)]);
  const app = await launch(home, { ADE_MEDIA_TOOLS: tools.dir, AGENT_FEATURE_FLAGS: "phones" });
  expect(await invoke(app.page, "media_sources")).toEqual({
    windows: [
      { id: 41, app: "Fixture Editor", title: "notes.txt", label: "Fixture Editor: notes.txt" },
      { id: 42, app: "Fixture Terminal", title: "", label: "Fixture Terminal" },
    ],
    devices: [
      { id: UDID, kind: "simulator", name: "iPhone 17", detail: "iOS 27.0" },
      { id: "emulator-5554", kind: "android", name: "Pixel 9", detail: "emulator-5554" },
    ],
    notes: ["Android device R58M is not authorized: allow USB debugging on it."],
  });
  // adb was asked for its list and nothing else; no tool took a picture or started a recording.
  expect(tools.asked()).toEqual(["devices -l"]);
  // Under the fake no permission is asked of the system.
  expect(await invoke(app.page, "media_permissions")).toEqual({
    screen_recording: "granted",
    accessibility: "granted",
  });

  // Without the tools the list says what is missing instead of failing.
  tools.tool("xcrun", "echo 'xcrun: error: unable to find utility \"simctl\"' >&2\nexit 72\n");
  tools.tool("adb", "echo 'cannot bind to 127.0.0.1:5037' >&2\nexit 1\n");
  expect(await invoke(app.page, "media_sources")).toMatchObject({
    devices: [],
    notes: [
      "Xcode is not installed, so simulators are not listed.",
      "Android devices are not listed: cannot bind to 127.0.0.1:5037.",
    ],
  });
  await app.quit();
});

test("a capture is made only of a source that is still listed, and the settings open at the right page", async ({
  launch,
}) => {
  const home = newHome();
  const tools = fakeTools();
  seedIndex(home, [session(home)]);
  const app = await launch(home, { ADE_MEDIA_TOOLS: tools.dir, AGENT_FEATURE_FLAGS: "phones" });
  const capture = (source: unknown) => invoke(app.page, "media_capture", { source });
  await expect(capture({ kind: "window", id: 7 })).rejects.toThrow(/The window has closed\./);
  await expect(capture({ kind: "simulator", id: `${UDID}-off` })).rejects.toThrow(/no longer connected/);
  await expect(capture({ kind: "android", id: "R58M" })).rejects.toThrow(/no longer connected/);
  // An option is not an id, and no tool is asked about it.
  const before = tools.asked().length;
  await expect(capture({ kind: "simulator", id: "--help" })).rejects.toThrow(/not a device's id/);
  await expect(capture({ kind: "android", id: "-s" })).rejects.toThrow(/not a device's id/);
  expect(tools.asked()).toHaveLength(before);
  expect(tools.asked().filter((line) => line !== "devices -l")).toEqual([]);

  const record = (source: unknown) => invoke(app.page, "media_record_start", { source });
  await expect(record({ kind: "window", id: 7 })).rejects.toThrow(/The window has closed\./);
  await expect(invoke(app.page, "media_record_stop", { id: "none" })).rejects.toThrow(/no longer running/);
  await expect(invoke(app.page, "media_clip", { id: "none" })).rejects.toThrow(/already collected/);
  await invoke(app.page, "media_record_cancel", { id: "none" });

  for (const pane of ["screen_recording", "accessibility", "microphone", "speech_recognition"]) {
    await invoke(app.page, "media_open_privacy", { pane });
  }
  expect(tools.opened()).toEqual(
    ["ScreenCapture", "Accessibility", "Microphone", "SpeechRecognition"].map(
      (page) => `x-apple.systempreferences:com.apple.preference.security?Privacy_${page}`,
    ),
  );
  await app.quit();
});

test("the add menu offers captures, a window snapshot on a Mac, and annotation once there is a picture", async ({
  launch,
}) => {
  const home = newHome();
  const tools = fakeTools();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, {
    ADE_MEDIA_TOOLS: tools.dir,
    AGENT_FEATURE_FLAGS: "phones",
    ADE_FAKE_DICTATION: "menu fixture",
  });
  await page.getByRole("button", { name: "Add files and more" }).click();
  await expect(page.getByRole("menuitem", { name: "Add photos and files" })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Capture a device screen" })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Record a window or device" })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Record audio" })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Annotate an image" })).toBeDisabled();
  await expect(page.getByRole("menuitem", { name: "Attach a window snapshot" })).toHaveCount(
    process.platform === "darwin" ? 1 : 0,
  );
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menuitem", { name: "Record audio" })).toHaveCount(0);
  await quit();
});

test("a window snapshot attaches the picture and the note of the chosen window and keeps the draft", async ({
  launch,
}) => {
  test.skip(process.platform !== "darwin", "window snapshots are offered on a Mac");
  const home = newHome();
  const tools = fakeTools();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir });
  const draft = page.getByRole("textbox", { name: "Message", exact: true });
  await draft.fill("Keep this draft");
  await addMenu(page, "Attach a window snapshot");
  const picker = page.getByRole("dialog", { name: "Attach a window snapshot" });
  await expect(picker.getByRole("button", { name: "Fixture Editor: notes.txt", exact: true })).toBeVisible();
  await expect(picker.getByRole("button", { name: "Fixture Terminal", exact: true })).toBeVisible();
  // A device is not a window, and opening the list took no picture.
  await expect(picker.getByRole("button", { name: /iPhone 17|Pixel 9/ })).toHaveCount(0);
  expect(tools.asked().filter((line) => line.startsWith("-x"))).toEqual([]);

  // Escape leaves the draft as it was.
  await page.keyboard.press("Escape");
  await expect(picker).toHaveCount(0);
  await expect(draft).toHaveValue("Keep this draft");
  await expect(attached(page, /.+/)).toHaveCount(0);

  await addMenu(page, "Attach a window snapshot");
  await picker.getByRole("button", { name: "Fixture Terminal", exact: true }).click();
  await expect(picker).toHaveCount(0);
  await expect(attached(page, /snapshot-\d+\.png/)).toHaveCount(1);
  await expect(attached(page, /snapshot-\d+\.md/)).toHaveCount(1);
  await expect(draft).toHaveValue("Keep this draft");
  // Silent, without the shadow, and of the one window that was chosen.
  expect(tools.asked().filter((line) => line.startsWith("-x"))).toEqual([
    expect.stringMatching(/^-x -o -l42 \S+\/snapshot-\d+\.png$/),
  ]);
  await expect
    .poll(() => storedBlobs(home, ".md").map((path) => readFileSync(path, "utf8")))
    .toEqual([NOTE("Fixture Terminal")]);
  await expect
    .poll(() => storedBlobs(home, ".png").map((path) => pngSize(readFileSync(path))))
    .toEqual([{ width: 96, height: 64 }]);
  await quit();
});

test("a window that gives no picture attaches its note alone and says why", async ({ launch }) => {
  test.skip(process.platform !== "darwin", "window snapshots are offered on a Mac");
  const home = newHome();
  const tools = fakeTools();
  // As without the Screen Recording permission: the tool fails, the text of the window is still there.
  tools.tool("screencapture", "exit 1\n");
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir });
  await addMenu(page, "Attach a window snapshot");
  const picker = page.getByRole("dialog", { name: "Attach a window snapshot" });
  await picker.getByRole("button", { name: "Fixture Editor: notes.txt", exact: true }).click();
  await expect(picker).toHaveCount(0);
  await expect(attached(page, /snapshot-\d+\.md/)).toHaveCount(1);
  await expect(attached(page, /snapshot-\d+\.png/)).toHaveCount(0);
  await expect(
    page.getByRole("status").filter({ hasText: "Attached the window note only. Check Screen Recording" }).first(),
  ).toBeVisible();
  await expect
    .poll(() => storedBlobs(home, ".md").map((path) => readFileSync(path, "utf8")))
    .toEqual([NOTE("Fixture Editor: notes.txt")]);
  await quit();
});

test("a device screen is attached from a simulator and from an Android device", async ({ launch }) => {
  const home = newHome();
  const tools = fakeTools();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir, AGENT_FEATURE_FLAGS: "phones" });
  await addMenu(page, "Capture a device screen");
  const picker = page.getByRole("dialog", { name: "Capture a device screen" });
  await expect(picker.getByRole("button", { name: "iPhone 17 — iOS 27.0", exact: true })).toBeVisible();
  await expect(picker.getByRole("button", { name: "Pixel 9 — emulator-5554", exact: true })).toBeVisible();
  // Only what is ready is offered: the simulator that is shut down and the phone that is not authorized are not.
  await expect(picker.getByRole("button", { name: /iPhone 16|R58M|Fixture/ })).toHaveCount(0);
  await expect(picker.getByText("Android device R58M is not authorized: allow USB debugging on it.")).toBeVisible();

  await picker.getByRole("button", { name: "Pixel 9 — emulator-5554", exact: true }).click();
  await expect(picker).toHaveCount(0);
  await expect(attached(page, /android-\d+\.png/)).toHaveCount(1);

  await addMenu(page, "Capture a device screen");
  await picker.getByRole("button", { name: "iPhone 17 — iOS 27.0", exact: true }).click();
  await expect(picker).toHaveCount(0);
  await expect(attached(page, /simulator-\d+\.png/)).toHaveCount(1);
  expect(tools.asked().filter((line) => line !== "devices -l")).toEqual([
    "-s emulator-5554 exec-out screencap -p",
    expect.stringMatching(new RegExp(`^simctl io ${UDID} screenshot --type=png \\S+/shot\\.png$`)),
  ]);
  await expect
    .poll(() => storedBlobs(home, ".png").map((path) => pngSize(readFileSync(path))))
    .toEqual([
      { width: 48, height: 96 },
      { width: 48, height: 96 },
    ]);
  await quit();
});

test("a device that went away after it was listed says so, and nothing is attached", async ({ launch }) => {
  const home = newHome();
  const tools = fakeTools();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir, AGENT_FEATURE_FLAGS: "phones" });
  await addMenu(page, "Capture a device screen");
  const picker = page.getByRole("dialog", { name: "Capture a device screen" });
  const phone = picker.getByRole("button", { name: "Pixel 9 — emulator-5554", exact: true });
  await expect(phone).toBeVisible();
  tools.file("devices.txt", "List of devices attached\n");
  await phone.click();
  await expect(picker.getByRole("alert")).toHaveText("The device is no longer connected.");
  await expect(attached(page, /.+/)).toHaveCount(0);
  expect(tools.asked()).not.toContain("-s emulator-5554 exec-out screencap -p");

  // A device that answers with something that is not a picture is refused as well.
  tools.file("devices.txt", "List of devices attached\nemulator-5554 device model:Pixel_9\n");
  tools.file("device.png", "not a picture");
  await phone.click();
  await expect(picker.getByRole("alert")).toHaveText("The device gave no picture.");
  await expect(attached(page, /.+/)).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(picker).toHaveCount(0);
  await quit();
});

test("a recording of a window runs until it is stopped and is attached as a video", async ({ launch }) => {
  expect(interruptsArrive(), NEEDS_INTERRUPTS).toBe(true);
  const home = newHome();
  const tools = fakeTools();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir, AGENT_FEATURE_FLAGS: "phones" });
  await addMenu(page, "Record a window or device");
  const dialog = page.getByRole("dialog", { name: "Record a window or device" });
  // Windows and devices together, and nothing records before one is chosen.
  await expect(dialog.getByRole("button", { name: "Fixture Terminal", exact: true })).toBeVisible();
  await expect(dialog.getByRole("button", { name: "iPhone 17 — iOS 27.0", exact: true })).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Pixel 9 — emulator-5554", exact: true })).toBeVisible();
  expect(tools.asked().filter((line) => line !== "devices -l")).toEqual([]);

  await dialog.getByRole("button", { name: "Fixture Editor: notes.txt", exact: true }).click();
  const face = dialog.getByRole("group", { name: "Screen recording" });
  await expect(face.getByRole("status")).toHaveText("Recording…");
  await expect(face).toContainText("Fixture Editor: notes.txt");
  await expect(face).toContainText("/ 3:00");
  await tools.recorderReady();
  // One recording at a time.
  await expect(invoke(page, "media_record_start", { source: { kind: "window", id: 42 } })).rejects.toThrow(
    /A recording is already running\. Stop it first\./,
  );

  await dialog.getByRole("button", { name: "Stop and attach" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(attached(page, /recording-\d+\.mov/)).toHaveCount(1);
  // Video of the one chosen window, without sound, with the recorder's own limit a little past the page's.
  expect(tools.asked().filter((line) => line.startsWith("-v"))).toEqual([
    expect.stringMatching(/^-v -x -V 185 -l41 \S+\/recording-\d+\.mov$/),
  ]);
  expect(tools.wasInterrupted()).toBe(true);
  expect(tools.recorderRuns()).toBe(false);
  await expect.poll(() => storedBlobs(home, ".mov").map((path) => readFileSync(path, "utf8"))).toEqual([FAKE_VIDEO]);
  await quit();
});

test("device recordings are made by the device's own tool and come as mp4", async ({ launch }) => {
  expect(interruptsArrive(), NEEDS_INTERRUPTS).toBe(true);
  const home = newHome();
  const tools = fakeTools();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir, AGENT_FEATURE_FLAGS: "phones" });
  const dialog = page.getByRole("dialog", { name: "Record a window or device" });
  const face = dialog.getByRole("group", { name: "Screen recording" });

  await addMenu(page, "Record a window or device");
  await dialog.getByRole("button", { name: "iPhone 17 — iOS 27.0", exact: true }).click();
  await expect(face).toContainText("iPhone 17");
  await tools.recorderReady();
  await dialog.getByRole("button", { name: "Stop and attach" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(attached(page, /recording-\d+\.mp4/)).toHaveCount(1);
  expect(tools.wasInterrupted()).toBe(true);
  expect(tools.asked().filter((line) => line.startsWith("simctl io"))).toEqual([
    expect.stringMatching(new RegExp(`^simctl io ${UDID} recordVideo --codec=h264 --force \\S+/recording-\\d+\\.mp4$`)),
  ]);

  // An Android recording is made on the device, fetched when it ends, and removed from the device.
  await addMenu(page, "Record a window or device");
  await dialog.getByRole("button", { name: "Pixel 9 — emulator-5554", exact: true }).click();
  await expect(face).toContainText("Pixel 9");
  await tools.recorderReady();
  await dialog.getByRole("button", { name: "Stop and attach" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(attached(page, /recording-\d+\.mp4/)).toHaveCount(2);
  expect(tools.wasInterrupted()).toBe(true);
  const remote = "/data/local/tmp/agent-recording-[0-9a-f]+\\.mp4";
  expect(tools.asked().filter((line) => line.startsWith("-s emulator-5554"))).toEqual([
    expect.stringMatching(
      new RegExp(`^-s emulator-5554 shell screenrecord --bit-rate 2000000 --time-limit 180 ${remote}$`),
    ),
    expect.stringMatching(/^-s emulator-5554 shell pkill -INT -f 'agent-recordin\[g\]-[0-9a-f]+'$/),
    expect.stringMatching(new RegExp(`^-s emulator-5554 pull ${remote} \\S+/recording-\\d+\\.mp4$`)),
    expect.stringMatching(
      new RegExp(`^-s emulator-5554 shell pkill -KILL -f 'agent-recordin\\[g\\]-[0-9a-f]+'; rm -f ${remote}$`),
    ),
  ]);
  await expect
    .poll(() => storedBlobs(home, ".mp4").map((path) => readFileSync(path, "utf8")))
    .toEqual([FAKE_VIDEO, FAKE_VIDEO]);
  await quit();
});

test("a discarded recording ends its recorder, attaches nothing, and the next one starts at once", async ({
  launch,
}) => {
  expect(interruptsArrive(), NEEDS_INTERRUPTS).toBe(true);
  const home = newHome();
  const tools = fakeTools();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir, AGENT_FEATURE_FLAGS: "phones" });
  const dialog = page.getByRole("dialog", { name: "Record a window or device" });
  const face = dialog.getByRole("group", { name: "Screen recording" });
  const start = async () => {
    await addMenu(page, "Record a window or device");
    await dialog.getByRole("button", { name: "Fixture Editor: notes.txt", exact: true }).click();
    await expect(face.getByRole("status")).toHaveText("Recording…");
    await tools.recorderReady();
    expect(tools.recorderRuns()).toBe(true);
  };

  await start();
  await dialog.getByRole("button", { name: "Discard" }).click();
  await expect(dialog).toHaveCount(0);
  await expect.poll(() => tools.recorderRuns(), { message: "the discarded recorder is ended" }).toBe(false);
  // It was ended, not asked for its file.
  expect(tools.wasInterrupted()).toBe(false);

  // Closing the dialog with Escape discards as well.
  await start();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect.poll(() => tools.recorderRuns(), { message: "the recorder of a closed dialog is ended" }).toBe(false);
  expect(tools.wasInterrupted()).toBe(false);
  await expect(attached(page, /.+/)).toHaveCount(0);

  await start();
  await dialog.getByRole("button", { name: "Stop and attach" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(attached(page, /recording-\d+\.mov/)).toHaveCount(1);
  await expect.poll(() => storedBlobs(home, ".mov")).toHaveLength(1);
  expect(readFileSync(storedBlobs(home, ".mov")[0], "utf8")).toBe(FAKE_VIDEO);
  await quit();
});

test("a recorder that refuses says why, and the list is there to choose again", async ({ launch }) => {
  const home = newHome();
  const tools = fakeTools();
  tools.tool("screencapture", "echo 'could not create image from window' >&2\nexit 1\n");
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir, AGENT_FEATURE_FLAGS: "phones" });
  await addMenu(page, "Record a window or device");
  const dialog = page.getByRole("dialog", { name: "Record a window or device" });
  await dialog.getByRole("button", { name: "Fixture Terminal", exact: true }).click();
  await expect(dialog.getByRole("alert")).toHaveText(
    "The recording did not start: could not create image from window.",
  );
  await expect(dialog.getByRole("group", { name: "Screen recording" })).toHaveCount(0);
  await expect(dialog.getByRole("button", { name: "Fixture Terminal", exact: true })).toBeEnabled();
  await page.keyboard.press("Escape");
  await expect(attached(page, /.+/)).toHaveCount(0);
  await quit();
});

test("VOX-15: snapshot sound, flash and motion are independent, including a failed capture", async ({ launch }) => {
  test.skip(process.platform !== "darwin", "window snapshots use macOS");
  const home = newHome(),
    tools = fakeTools();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir });
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "capture");
    await page.emulateMedia({ reducedMotion: "no-preference" });
    // Count real buffers and image animations but never play audio in the suite.
    await page.evaluate(() => {
      const body = document.body;
      AudioBufferSourceNode.prototype.start = function () {
        body.dataset.testSounds =
          (body.dataset.testSounds ?? "") + Math.round((this.buffer?.duration ?? 0) * 1000) + ",";
        this.dispatchEvent(new Event("ended"));
      };
      new MutationObserver((records) => {
        for (const record of records)
          for (const node of record.addedNodes) {
            if (node instanceof HTMLImageElement && node.hasAttribute("data-snapshot-animation"))
              body.dataset.testFlights = (body.dataset.testFlights ?? "") + "x";
          }
      }).observe(body, { childList: true });
    });
    const body = page.locator("body");
    const settings = page.getByRole("region", { name: "Settings" });
    const open = async () => {
      await page.keyboard.press("ControlOrMeta+Comma");
      await settings
        .getByRole("navigation", { name: "Settings pages" })
        .getByRole("button", { name: "SnapShots", exact: true })
        .click();
    };
    const close = () => settings.getByRole("button", { name: "Done", exact: true }).click();
    const sound = settings.getByRole("combobox", { name: "Snapshot sound" });
    const choose = async (name: string) => {
      await sound.click();
      await page.getByRole("option", { name, exact: true }).click();
      await expect(sound).toContainText(name);
    };
    const capture = async () => {
      await addMenu(page, "Attach a window snapshot");
      const picker = page.getByRole("dialog", { name: "Attach a window snapshot" });
      await picker.getByRole("button", { name: "Fixture Terminal", exact: true }).click();
      await expect(picker).toHaveCount(0);
    };
    const flash = tools.dir + "/flash";
    await capture();
    await expect(body).toHaveAttribute("data-test-sounds", "120,");
    await expect(body).toHaveAttribute("data-test-flights", "x");
    await expect(page.locator("[data-snapshot-animation]")).toHaveCount(0);
    expect(readFileSync(flash, "utf8")).toBe("42");
    rmSync(flash);
    await open();
    await expect(sound).toContainText("Pop");
    await choose("Click");
    await settings.getByRole("switch", { name: "Flash captured window" }).click();
    await settings.getByRole("switch", { name: "Include accessibility text" }).click();
    await close();
    await page.emulateMedia({ reducedMotion: "reduce" });
    await capture();
    await expect(body).toHaveAttribute("data-test-sounds", "120,180,");
    await expect
      .poll(() => storedBlobs(home, ".md").map((p) => readFileSync(p, "utf8")))
      .toContain("Snap shot of the window Fixture Terminal.\n");
    expect(existsSync(flash)).toBe(false);
    await open();
    await expect(sound).toContainText("Click");
    await choose("Off");
    await settings.getByRole("switch", { name: "Animate snapshots" }).click();
    await close();
    await page.emulateMedia({ reducedMotion: "no-preference" });
    await capture();
    tools.tool("screencapture", "exit 1\n");
    await capture();
    await expect(page.getByRole("status").filter({ hasText: "Attached the window note only." }).first()).toBeVisible();
    await open();
    await expect(sound).toContainText("Off");
    await expect(settings.getByRole("switch", { name: "Animate snapshots" })).not.toBeChecked();
    await expect(body).toHaveAttribute("data-test-sounds", "120,180,");
    await expect(body).toHaveAttribute("data-test-flights", "x");
    expect(existsSync(flash)).toBe(false);
  } finally {
    await quit();
  }
});

test("VOX-15: the flash lights up another app's window for a moment and takes neither clicks nor focus, with an audible pop", async ({
  launch,
}) => {
  test.skip(process.platform !== "darwin", "window snapshots use macOS");
  test.setTimeout(90_000);
  const home = newHome(),
    tools = fakeTools();
  const watcher = join(tools.dir, "watch-flash");
  execFileSync("swiftc", ["e2e/snapshot-flash.swift", "-o", watcher]);
  seedIndex(home, [session(home)]);
  const { page, quit, process: app } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir });
  const watch = spawn(watcher, [String(app.pid)], { stdio: ["pipe", "pipe", "inherit"] });
  try {
    type Seen = { alpha: number; bounds: number[]; hit: number; front: number };
    type Line = { window?: number; bounds?: number[]; front?: number; flash?: Seen; gone?: number };
    const lines: Line[] = [];
    createInterface({ input: watch.stdout }).on("line", (line) => lines.push(JSON.parse(line) as Line));
    await expect.poll(() => lines.length).toBe(1);
    const target = lines[0]!;
    tools.file("windows.json", JSON.stringify([{ id: target.window, app: "Flash target", title: "" }]));
    tools.file("show-flash", "");
    // Listen to what the cue's own AudioContext renders, and let no loudspeaker have it.
    await page.evaluate(() => {
      const connect = AudioNode.prototype.connect as (this: AudioNode, to: AudioNode) => AudioNode;
      AudioBufferSourceNode.prototype.connect = function (this: AudioBufferSourceNode, to: AudioNode) {
        const context = this.context as AudioContext;
        const tap = context.createAnalyser();
        // The longest window, about 0.7 s, holds the whole 0.12 s pop: a timer a busy runner runs late still sees it.
        tap.fftSize = 32768;
        const mute = context.createGain();
        mute.gain.value = 0;
        connect.call(this, tap);
        connect.call(tap, mute);
        connect.call(mute, to);
        const heard = new Float32Array(tap.fftSize);
        let peak = 0;
        const listen = () => {
          tap.getFloatTimeDomainData(heard);
          peak = heard.reduce((most, sample) => Math.max(most, Math.abs(sample)), peak);
          document.body.dataset.testPeak = String(peak);
        };
        const timer = setInterval(listen, 15);
        context.addEventListener("statechange", () => {
          if (context.state !== "closed") return;
          clearInterval(timer);
          listen();
          document.body.dataset.testCues = String(Number(document.body.dataset.testCues ?? 0) + 1);
        });
        return to;
      } as typeof AudioNode.prototype.connect;
    });
    const capture = async () => {
      await addMenu(page, "Attach a window snapshot");
      const picker = page.getByRole("dialog", { name: "Attach a window snapshot" });
      await picker.getByRole("button", { name: "Flash target", exact: true }).click();
      await expect(picker).toHaveCount(0);
    };
    await capture();
    await expect.poll(() => lines.length).toBe(3);
    const { flash } = lines[1]!;
    // The whole window and nothing else, faintly; a click there still reaches the window, and the app in front stays.
    expect(flash!.bounds).toEqual(target.bounds);
    expect(flash!.alpha).toBeCloseTo(0.16, 2);
    expect(flash!.hit).toBe(target.window);
    expect(flash!.front).toBe(target.front);
    const { gone } = lines[2]!;
    test.info().annotations.push({ type: "flash", description: JSON.stringify(lines) });
    expect(gone).toBeGreaterThan(80);
    expect(gone).toBeLessThan(500);
    // The pop is heard once, and its context is closed after it.
    const body = page.locator("body");
    await expect(body).toHaveAttribute("data-test-cues", "1");
    expect(Number(await body.getAttribute("data-test-peak"))).toBeGreaterThan(0.05);
    // A capture without a picture flashes nothing.
    tools.tool("screencapture", "exit 1\n");
    await capture();
    await expect(page.getByRole("status").filter({ hasText: "Attached the window note only." }).first()).toBeVisible();
    await page.waitForTimeout(400);
    expect(lines).toHaveLength(3);
  } finally {
    watch.kill();
    await quit();
  }
});

test("WIN-28 manual permission check and system settings routes never repeat a denied request", async ({ launch }) => {
  test.skip(process.platform !== "darwin", "macOS Settings only");
  const home = newHome(),
    tools = fakeTools();
  for (const key of ["screen", "accessibility", "microphone", "disk"]) tools.file("deny-" + key, "");
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir });
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "capture");
    await page.keyboard.press("ControlOrMeta+Comma");
    const settings = page.getByRole("region", { name: "Settings" });
    await settings
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "SnapShots", exact: true })
      .click();
    const check = settings.getByRole("button", { name: "Check access", exact: true });
    await check.click();
    await expect(settings.getByText(/^Access denied\. Enable Agent/)).toHaveCount(4);
    expect(tools.opened()).toEqual([]);
    for (const name of ["Screen Recording", "Accessibility", "Microphone", "Full Disk Access"]) {
      await settings.getByRole("button", { name, exact: true }).click();
    }
    await expect
      .poll(() => tools.opened().map((url) => url.split("?")[1]))
      .toEqual(["Privacy_ScreenCapture", "Privacy_Accessibility", "Privacy_Microphone", "Privacy_AllFiles"]);
    rmSync(tools.dir + "/deny-disk");
    await check.click();
    await expect(settings.getByText("Access granted", { exact: true })).toBeVisible();
    expect(tools.opened()).toHaveLength(4);
  } finally {
    await quit();
  }
});

test("VOX-13: opt in, record a pair without firing, and attach one external snapshot without sending", async ({
  launch,
}) => {
  test.skip(process.platform !== "darwin", "the modifier monitor is on macOS");
  const home = newHome(),
    tools = fakeTools();
  seedIndex(home, [session(home)]);
  const trigger = tools.dir + "/snapshot-trigger";
  tools.file("snapshot-trigger", "");
  const { page, quit } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir });
  try {
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "capture");
    const prompt = page.locator('textarea[data-slot="prompt-input-textarea"]').first();
    await prompt.fill("leave this unsent");
    const settings = page.getByRole("region", { name: "Settings" });
    const open = async () => {
      await page.keyboard.press("ControlOrMeta+Comma");
      await settings
        .getByRole("navigation", { name: "Settings pages" })
        .getByRole("button", { name: "SnapShots", exact: true })
        .click();
    };
    await open();
    const enabled = settings.getByRole("switch", { name: "Enable SnapShots" });
    await expect(enabled).not.toBeChecked();
    expect(existsSync(trigger)).toBe(true);
    await settings.getByRole("combobox", { name: "Snapshot sound" }).click();
    await page.getByRole("option", { name: "Off", exact: true }).click();
    const record = settings.getByRole("button", { name: "Record snapshot shortcut" });
    await expect(record).toHaveText("⇧ ← + ⇧ →");
    await enabled.click();
    await expect.poll(() => existsSync(trigger)).toBe(false);
    await expect(attached(page, /snapshot-\d+\.png/)).toHaveCount(1);
    await expect(attached(page, /snapshot-\d+\.md/)).toHaveCount(1);
    await expect(prompt).toHaveValue("leave this unsent");
    await expect(invoke(page, "snapshot_take", { flash: false, includeAccessibility: false })).rejects.toThrow(
      /No pending snapshot/,
    );
    await open();
    await expect(enabled).toBeChecked();
    tools.file("snapshot-trigger", "");
    await record.click();
    await expect(enabled).toBeDisabled();
    await expect(record).toHaveText("Recording shortcut…");
    await page.keyboard.down("ShiftLeft");
    await expect(record).toHaveText("⇧ ← + …");
    expect(existsSync(trigger)).toBe(true);
    rmSync(trigger);
    await page.keyboard.down("AltRight");
    await page.keyboard.up("AltRight");
    await page.keyboard.up("ShiftLeft");
    await expect(record).toHaveText("⇧ ← + ⌥ →");
    await record.click();
    await expect(enabled).toBeDisabled();
    await expect(record).toHaveText("Recording shortcut…");
    await page.keyboard.press("Escape");
    await expect(record).toHaveText("⇧ ← + ⌥ →");
    await settings.getByRole("button", { name: "Reset shortcut" }).click();
    await expect(record).toHaveText("⇧ ← + ⇧ →");
    await enabled.click();
    await expect(enabled).not.toBeChecked();
    await settings.getByRole("button", { name: "Done", exact: true }).click();
    await expect(attached(page, /snapshot-\d+\.png/)).toHaveCount(1);
    await expect(prompt).toHaveValue("leave this unsent");
  } finally {
    await quit();
  }
});

test("VOX-12: a snapshot never enters a remote draft, it opens a separate local scratch thread", async ({ launch }) => {
  test.skip(process.platform !== "darwin", "the modifier monitor is on macOS");
  const home = newHome(),
    tools = fakeTools();
  // Keep the session inert. No shell, network or real window ever backs this remote marker.
  seedIndex(home, [{ ...session(home), command: [...session(home).command, "--on", "test.invalid"] }]);
  const { page, quit } = await launch(home, { ADE_MEDIA_TOOLS: tools.dir });
  try {
    const chat = page.getByTestId("chat");
    await expect(chat).toHaveAttribute("data-thread", "capture");
    await page.keyboard.press("ControlOrMeta+Comma");
    const settings = page.getByRole("region", { name: "Settings" });
    await settings
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "SnapShots", exact: true })
      .click();
    await settings.getByRole("combobox", { name: "Snapshot sound" }).click();
    await page.getByRole("option", { name: "Off", exact: true }).click();
    tools.file("snapshot-trigger", "");
    await settings.getByRole("switch", { name: "Enable SnapShots" }).click();
    await expect(attached(page, /snapshot-\d+\.png/)).toHaveCount(1);
    await expect(attached(page, /snapshot-\d+\.md/)).toHaveCount(1);
    await expect(chat).not.toHaveAttribute("data-thread", "capture");
    await page.getByRole("button", { name: "Go back" }).click();
    await expect(chat).toHaveAttribute("data-thread", "capture");
    await expect(attached(page, /snapshot-\d+\.(png|md)/)).toHaveCount(0);
  } finally {
    await quit();
  }
});
