// Devices end to end (plans/ade-t3-evidence/devices.md, DEV-01 to DEV-06), on a home and device tools the test owns.
// Nothing here reaches a real simulator, emulator, phone or machine:
//
// - `xcrun`, `xcodebuild`, `axe` and the Android SDK's `adb` and `emulator` are scripts of the test. Each logs its
//   arguments and answers from fixed text: a booted iPhone simulator and one that is off, a running emulator, a USB
//   phone and an emulator image that is off. Starting the simulator or the image that is off lists it as running until
//   it is powered off. A screen is a PNG the test made. A device keeps the appearance and network it was set to, so
//   Tools reads back what it changed. The app's PATH holds the scripts and the system's own folders only, ANDROID_HOME
//   names the test's SDK and ANDROID_AVD_HOME its images, so no SDK of the computer is found. On Windows a program
//   named like the tool runs its script in the shell that Git for Windows has.
// - The machine over SSH is `ssh`, a script too. It refuses every host but `lab`, and runs `lab`'s commands in a shell
//   of this computer with an empty environment, a home of its own and fake tools first on its PATH: its `adb` lists one
//   emulator of its own and its `xcrun` no simulator.
// - Agents are the app's fake agent. `ADE_FAKE_DUMP` keeps what each session was started with, and the test runs the
//   MCP server a session got itself, over stdio, as the agent would.
//
// The Device panel's test opens the panel with `openDevicePanel`: the one place that knows where the app mounts it.
import { execFileSync, spawn } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { basename, delimiter, dirname, join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { deflateSync } from "node:zlib";
import type { Locator, Page } from "@playwright/test";
import type {
  DeviceSession_Serialize,
  DeviceState_Serialize,
  HostTest_Serialize,
  Screenshot_Serialize,
} from "../src/device-bindings";
import { expect, invoke, newHome, seedIndex, test } from "./app";
import { expectPrivate } from "./private-file";
import { standIn } from "./stand-in";

type DeviceState = DeviceState_Serialize;

const mac = process.platform === "darwin";
const windows = process.platform === "win32";
const SYSTEM_PATH = windows ? join(process.env.SystemRoot!, "System32") : "/usr/bin:/bin:/usr/sbin:/sbin";
const UDID = "6F1E2B5C-0A6B-4E2D-9C8B-1D2E3F4A5B6C";
/** A simulator that is off until the app starts it. */
const OFF_UDID = "0D3C9A1E-5B7F-4C2A-8E6D-2F1A3B4C5D6E";
const WIDTH = 360;
const HEIGHT = 640;
const TOP: Rgb = [32, 160, 96];
const BOTTOM: Rgb = [24, 48, 160];
const ACCESS_OFF = "Agent device access is turned off.";
const OFF = "Devices are off. Turn on Use devices in Settings → Devices first.";

type Rgb = [number, number, number];

const call = <T>(app: Page, command: string, args: Record<string, unknown> = {}) =>
  invoke(app, command, args) as Promise<T>;
const refused = (app: Page, command: string, args: Record<string, unknown> = {}) =>
  call(app, command, args).then(
    () => "",
    // Playwright names the call that failed before the app's own message.
    (error: unknown) =>
      String(error instanceof Error ? error.message : error).replace(/^page\.evaluate: (Error: )?/, ""),
  );
const deviceState = (app: Page) => call<DeviceState>(app, "device_state");
const configure = (app: Page, change: { enabled?: boolean; agent_access?: boolean }) =>
  call<DeviceState>(app, "device_configure", { change });

function script(path: string, text: string) {
  writeFileSync(path, text);
  chmodSync(path, 0o755);
  if (!windows) return;
  const git = execFileSync("git", ["--exec-path"], { encoding: "utf8" }).trim();
  standIn(dirname(path), basename(path), [join(git, "..", "..", "..", "usr", "bin", "sh.exe"), path]);
}

function crc32(bytes: Buffer) {
  let crc = 0xffffffff;
  for (const byte of bytes) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit++) crc = crc & 1 ? (crc >>> 1) ^ 0xedb88320 : crc >>> 1;
  }
  return (crc ^ 0xffffffff) >>> 0;
}

/** A PNG of `width` by `height` pixels, its top half `top` and its bottom half `bottom`. */
function png(width: number, height: number, top: Rgb, bottom: Rgb) {
  const row = 1 + 3 * width;
  const raw = Buffer.alloc(row * height);
  for (let y = 0; y < height; y++) {
    const color = y < height / 2 ? top : bottom;
    for (let x = 0; x < width; x++) raw.set(color, y * row + 1 + 3 * x);
  }
  const chunk = (type: string, data: Buffer) => {
    const length = Buffer.alloc(4);
    length.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(body));
    return Buffer.concat([length, body, crc]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = 8; // bits a channel
  header[9] = 2; // RGB
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", header),
    chunk("IDAT", deflateSync(raw)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

type Lab = {
  /** The app's environment: the fake tools' PATH, SDK and emulator images. */
  env: Record<string, string>;
  /** Every device tool call, in order; the other machine's start with `lab `. */
  calls: () => string[];
  /** `~/.agents/app/devices.json`. */
  config: string;
  screen: Buffer;
};

/** The test's device tools under `home`; see the top of this file. */
function lab(home: string): Lab {
  const state = join(home, ".harness");
  const bin = join(state, "bin");
  const sdk = join(state, "sdk");
  const avds = join(state, "avd");
  const remote = join(state, "lab");
  const remoteBin = join(remote, "bin");
  for (const dir of [bin, join(sdk, "platform-tools"), join(sdk, "emulator"), join(avds, "Tablet_35.avd"), remoteBin])
    mkdirSync(dir, { recursive: true });
  const log = join(state, "calls.log");
  const screenFile = join(state, "screen.png");
  const screen = png(WIDTH, HEIGHT, TOP, BOTTOM);
  writeFileSync(screenFile, screen);
  writeFileSync(
    join(avds, "Tablet_35.avd", "config.ini"),
    "image.sysdir.1=system-images/android-35/google_apis/arm64-v8a/\n",
  );
  // `simctl list` before and after the simulator that is off was started.
  const simulators = (started: boolean) => ({
    devices: {
      "com.apple.CoreSimulator.SimRuntime.iOS-26-2": [
        { udid: UDID, isAvailable: true, state: "Booted", name: "iPhone 17 Pro" },
        { udid: OFF_UDID, isAvailable: true, state: started ? "Booted" : "Shutdown", name: "iPhone 17" },
      ],
    },
  });
  writeFileSync(join(state, "simctl.json"), JSON.stringify(simulators(false)));
  writeFileSync(join(state, "simctl-started.json"), JSON.stringify(simulators(true)));

  script(
    join(bin, "xcrun"),
    `#!/bin/sh
echo "xcrun $*" >> '${log}'
case "$*" in
  "simctl list devices available --json") [ -f '${state}/iphone-on' ] && exec /bin/cat '${state}/simctl-started.json'; exec /bin/cat '${state}/simctl.json' ;;
  "simctl io "*" screenshot "*) exec /bin/cat '${screenFile}' ;;
  "simctl bootstatus ${OFF_UDID} -b") : > '${state}/iphone-on' ;;
  "simctl shutdown ${OFF_UDID}") /bin/rm -f '${state}/iphone-on' ;;
  "simctl ui ${UDID} appearance "*) echo "$5" > '${state}/appearance' ;;
  "simctl ui ${UDID} appearance") /bin/cat '${state}/appearance' 2>/dev/null || echo light ;;
esac
exit 0
`,
  );
  script(
    join(bin, "xcodebuild"),
    `#!/bin/sh\necho "xcodebuild $*" >> '${log}'\nprintf 'Xcode 26.2\\nBuild version 17C52\\n'\n`,
  );
  script(join(bin, "axe"), `#!/bin/sh\necho "axe $*" >> '${log}'\n[ "$1" = --version ] && echo "axe 1.1.0"\nexit 0\n`);
  script(
    join(sdk, "platform-tools", "adb"),
    `#!/bin/sh
echo "adb $*" >> '${log}'
case "$*" in
  "devices -l"|devices)
    printf 'List of devices attached\\nemulator-5554 device product:sdk_gphone64_arm64 model:sdk_gphone64_arm64 transport_id:1\\nR5CT1234 device usb:1-1 product:e3q model:SM_S921B transport_id:2\\n'
    [ -f '${state}/tablet-on' ] && printf 'emulator-5556 device product:sdk_gphone64_arm64 model:sdk_gphone64_arm64 transport_id:3\\n' ;;
  "-s emulator-5554 shell getprop") printf '[ro.boot.qemu.avd_name]: [Pixel_9]\\n[ro.build.version.release]: [15]\\n' ;;
  "-s emulator-5556 shell getprop") printf '[ro.boot.qemu.avd_name]: [Tablet_35]\\n[ro.build.version.release]: [15]\\n' ;;
  "-s emulator-5556 shell getprop sys.boot_completed") echo 1 ;;
  "-s emulator-5556 emu avd name") printf 'Tablet_35\\nOK\\n' ;;
  "-s emulator-5556 emu kill") /bin/rm -f '${state}/tablet-on' ;;
  "-s R5CT1234 shell getprop") printf '[ro.product.manufacturer]: [samsung]\\n[ro.product.model]: [SM-S921B]\\n[ro.build.version.release]: [14]\\n' ;;
  *" exec-out screencap -p") exec /bin/cat '${screenFile}' ;;
  "-s emulator-5554 emu avd name") printf 'Pixel_9\\nOK\\n' ;;
  *" shell cmd uimode night yes"|*" shell cmd uimode night no") echo "$7" > '${state}/night-'"$2" ;;
  *" shell cmd uimode night") echo "Night mode: $(/bin/cat '${state}/night-'"$2" 2>/dev/null || echo no)" ;;
  *" shell svc wifi enable"|*" shell svc wifi disable") echo "$6" > '${state}/wifi-'"$2" ;;
  *" shell settings get global wifi_on") [ "$(/bin/cat '${state}/wifi-'"$2" 2>/dev/null)" = disable ] && echo 0 || echo 1 ;;
  version) echo "Android Debug Bridge version 1.0.41" ;;
esac
exit 0
`,
  );
  script(
    join(sdk, "emulator", "emulator"),
    `#!/bin/sh
echo "emulator $*" >> '${log}'
case "$1" in
  -list-avds) printf 'Pixel_9\\nTablet_35\\n' ;;
  -version) echo "Android emulator version 36.1.9.0 (build_id 13823996) (CL:N/A)" ;;
  -avd) [ "$2" = Tablet_35 ] && : > '${state}/tablet-on' ;;
esac
exit 0
`,
  );
  // The other machine: its own adb, emulator and xcrun, which list one emulator and no simulator.
  script(
    join(remoteBin, "adb"),
    `#!/bin/sh
echo "lab adb $*" >> '${log}'
case "$*" in
  "devices -l"|devices) printf 'List of devices attached\\nemulator-5560 device product:sdk_gphone64_x86_64 transport_id:7\\n' ;;
  "-s emulator-5560 shell getprop") printf '[ro.boot.qemu.avd_name]: [Lab_Pixel]\\n[ro.build.version.release]: [16]\\n' ;;
esac
exit 0
`,
  );
  script(
    join(remoteBin, "emulator"),
    `#!/bin/sh\necho "lab emulator $*" >> '${log}'\n[ "$1" = -list-avds ] && echo Lab_Pixel\nexit 0\n`,
  );
  script(join(remoteBin, "xcrun"), `#!/bin/sh\necho "lab xcrun $*" >> '${log}'\necho '{"devices": {}}'\n`);
  script(join(remoteBin, "xcodebuild"), `#!/bin/sh\necho "lab xcodebuild $*" >> '${log}'\necho "Xcode 26.2"\n`);
  script(join(remoteBin, "axe"), `#!/bin/sh\necho "lab axe $*" >> '${log}'\nexit 0\n`);
  // That shell says it runs on Windows, whose machines are no device hosts, and reads a PATH as Unix writes it.
  if (windows) script(join(remoteBin, "uname"), "#!/bin/sh\necho Linux\n");
  const remotePath = windows ? remoteBin.replace(/^(\w):/, "/$1").replaceAll("\\", "/") : remoteBin;
  script(
    join(bin, "ssh"),
    `#!/bin/sh
echo "ssh $*" >> '${log}'
target=
while [ $# -gt 0 ]; do
  if [ "$1" = -- ]; then target=$2; break; fi
  shift
done
case "$target" in
  lab) exec /usr/bin/env -i HOME='${remote}' PATH='${remotePath}:/usr/bin:/bin' /bin/sh -s ;;
esac
echo "ssh: Could not resolve hostname $target: nodename nor servname provided, or not known" >&2
exit 255
`,
  );
  return {
    env: {
      PATH: `${bin}${delimiter}${SYSTEM_PATH}`,
      // The phone options are set aside by default (phones-hidden.e2e.ts).
      AGENT_FEATURE_FLAGS: "phones",
      ANDROID_HOME: sdk,
      ANDROID_SDK_ROOT: "",
      ANDROID_AVD_HOME: avds,
      ANDROID_USER_HOME: join(state, "android-user"),
    },
    calls: () => (existsSync(log) ? readFileSync(log, "utf8").split("\n").filter(Boolean) : []),
    config: join(home, ".agents", "app", "devices.json"),
    screen,
  };
}

/** What the test's tools list on this computer, as `[id, name, booted, physical]`. */
const LOCAL_DEVICES = [
  ...(mac
    ? [
        [UDID, "iPhone 17 Pro", true, false],
        [OFF_UDID, "iPhone 17", false, false],
      ]
    : []),
  ["emulator-5554", "Pixel 9", true, false],
  ["R5CT1234", "Samsung SM-S921B", true, true],
  ["Tablet_35", "Tablet 35", false, false],
].sort();

const listed = (state: DeviceState, host = "local") =>
  state.devices
    .filter((device) => device.host === host)
    .map((device) => [device.id, device.name, device.booted, device.physical])
    .sort();

/** The calls listing runs, and nothing else: no boot, no input, no screen. */
const LISTING = new Set([
  ...(mac ? ["xcrun simctl list devices available --json"] : []),
  "adb devices -l",
  "adb -s emulator-5554 shell getprop",
  "adb -s R5CT1234 shell getprop",
  "emulator -list-avds",
]);

async function openSettings(page: Page, title: string) {
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: title, exact: true })
    .click();
  return settings;
}

/** The Device panel of the open thread, opened the way the app offers it. */
async function openDevicePanel(page: Page) {
  const toggle = page.getByRole("button", { name: "Right panel", exact: true });
  if ((await toggle.getAttribute("aria-pressed")) === "false") await toggle.click();
  await page.getByRole("button", { name: "New panel tab", exact: true }).click();
  await page.getByRole("menuitem", { name: "Device", exact: true }).click();
  const panel = page.getByRole("region", { name: "Device", exact: true });
  await expect(panel).toBeVisible();
  return panel;
}

type Frame = { magic: string; seq: number; width: number; height: number; length: number };

/** Starts a stream the way `device-ipc.ts` does, with two channels of its own; frames land in `window.__deviceFrames`. */
function startStream(app: Page, thread: string, host: string, device: string) {
  return app.evaluate(
    ([thread, host, device]) => {
      type Message = { index: number; message?: unknown; end?: true };
      type Tauri = {
        transformCallback: (callback: (message: Message) => void) => number;
        invoke: (command: string, args: unknown) => Promise<unknown>;
      };
      const tauri = (window as unknown as { __TAURI_INTERNALS__: Tauri }).__TAURI_INTERNALS__;
      const seen = window as unknown as { __deviceFrames: Frame[]; __deviceEvents: unknown[] };
      seen.__deviceFrames = [];
      seen.__deviceEvents = [];
      const bytes = (message: unknown) =>
        message instanceof ArrayBuffer
          ? new Uint8Array(message)
          : ArrayBuffer.isView(message)
            ? new Uint8Array(message.buffer, message.byteOffset, message.byteLength)
            : Uint8Array.from(message as number[]);
      const frames = tauri.transformCallback((raw) => {
        if (raw.end) return;
        const data = bytes(raw.message);
        const view = new DataView(data.buffer, data.byteOffset, data.byteLength);
        seen.__deviceFrames.push({
          magic: String.fromCharCode(...data.subarray(0, 4)),
          seq: view.getUint32(4, true),
          width: view.getUint32(8, true),
          height: view.getUint32(12, true),
          length: data.byteLength,
        });
      });
      const events = tauri.transformCallback((raw) => {
        if (!raw.end) seen.__deviceEvents.push(raw.message);
      });
      return tauri.invoke("device_stream_start", {
        thread,
        host,
        device,
        frames: `__CHANNEL__:${frames}`,
        events: `__CHANNEL__:${events}`,
      }) as Promise<number>;
    },
    [thread, host, device] as const,
  );
}

/** Pastes `text` over a device's screen, as Cmd+V there does. */
const paste = (screen: Locator, text: string) =>
  screen.evaluate((canvas, text) => {
    const data = new DataTransfer();
    data.setData("text/plain", text);
    canvas.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
  }, text);

const frames = (app: Page) =>
  app.evaluate(() => (window as unknown as { __deviceFrames?: Frame[] }).__deviceFrames ?? []);

type McpServer = { name: string; command: string; args: string[]; env: { name: string; value: string }[] };
type ToolResult = { content: { type: string; text?: string; data?: string; mimeType?: string }[]; isError?: boolean };

/** Runs `server` as an agent runs an MCP server: JSON-RPC, one message a line, over its stdio. */
function runMcp(server: McpServer, home: string) {
  const child = spawn(server.command, server.args, {
    env: { HOME: home, PATH: SYSTEM_PATH, ...Object.fromEntries(server.env.map(({ name, value }) => [name, value])) },
    stdio: ["pipe", "pipe", "inherit"],
  });
  const exited = new Promise<number | null>((resolve) => child.once("exit", resolve));
  const waiting = new Map<number, (reply: { result?: unknown; error?: unknown }) => void>();
  let buffer = "";
  child.stdout.setEncoding("utf8").on("data", (chunk: string) => {
    buffer += chunk;
    for (let end = buffer.indexOf("\n"); end >= 0; end = buffer.indexOf("\n")) {
      const line = buffer.slice(0, end).trim();
      buffer = buffer.slice(end + 1);
      if (!line) continue;
      const reply = JSON.parse(line) as { id: number; result?: unknown; error?: unknown };
      waiting.get(reply.id)?.(reply);
      waiting.delete(reply.id);
    }
  });
  let next = 0;
  const request = (method: string, params: unknown = {}) =>
    new Promise<{ result?: unknown; error?: unknown }>((resolve) => {
      const id = ++next;
      waiting.set(id, resolve);
      child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", id, method, params })}\n`);
    });
  const tool = async (name: string, args: Record<string, unknown> = {}) =>
    (await request("tools/call", { name, arguments: args })).result as ToolResult;
  /** A tool's answer as the JSON it wrote, or its error text. */
  const json = async (name: string, args: Record<string, unknown> = {}) => {
    const result = await tool(name, args);
    const text = result.content.find((part) => part.type === "text")?.text ?? "";
    return result.isError ? { error: text } : (JSON.parse(text) as Record<string, unknown>);
  };
  const notify = (method: string) => child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", method })}\n`);
  const close = () => {
    child.stdin.end();
    return exited;
  };
  return { request, tool, json, notify, close };
}

/** The `<pid>.json` files the fake agent writes, oldest first: its environment and the params of its `session/new`. */
function dumps(dir: string) {
  return readdirSync(dir)
    .filter((name) => name.endsWith(".json"))
    .map((name) => ({ at: statSync(join(dir, name)).mtimeMs, dump: JSON.parse(readFileSync(join(dir, name), "utf8")) }))
    .sort((a, b) => a.at - b.at)
    .map(({ dump }) => dump as { method: string; params: { mcpServers?: McpServer[] } });
}

const deviceServer = (dump: { params: { mcpServers?: McpServer[] } }) =>
  dump.params.mcpServers?.find((server) => server.name === "ade-devices");

test("no device tool runs until Use devices is on, and turning it on lists every platform and grants agents nothing", async ({
  launch,
}) => {
  const home = newHome();
  const fixture = lab(home);
  const app = await launch(home, fixture.env);

  const before = await deviceState(app.page);
  expect(before).toMatchObject({ enabled: false, agent_access: false, devices: [], sessions: [], sources: [] });
  expect(before.hosts.map((host) => [host.id, host.status])).toEqual([["local", "disabled"]]);
  expect(await refused(app.page, "device_refresh")).toBe(OFF);
  expect(await refused(app.page, "device_open", { thread: "t", host: "local", device: "emulator-5554" })).toBe(OFF);
  expect(await refused(app.page, "device_versions")).toBe(OFF);
  expect(await refused(app.page, "device_screenshot", { host: "local", device: "emulator-5554" })).toBe(OFF);
  expect(fixture.calls(), "no device tool ran while devices are off").toEqual([]);
  expect(existsSync(fixture.config), "nothing is written before the user turns devices on").toBe(false);

  const settings = await openSettings(app.page, "Devices");
  const page = settings.getByRole("region", { name: "Devices", exact: true });
  const use = page.getByRole("switch", { name: "Use devices", exact: true });
  const agents = page.getByRole("switch", { name: "Agents can use devices" });
  await expect(use).toHaveAttribute("aria-checked", "false");
  await expect(agents).toHaveAttribute("aria-checked", "false");
  await expect(agents).toBeDisabled();
  await expect(page.getByRole("button", { name: "Check versions" })).toBeDisabled();
  expect(fixture.calls(), "the page lists nothing while devices are off").toEqual([]);

  await use.click();
  await expect(use).toHaveAttribute("aria-checked", "true");
  await expect(agents).toBeEnabled();
  await expect(agents).toHaveAttribute("aria-checked", "false");
  // Turning devices on lists them in the background: every platform this computer has, and nothing is booted.
  await expect.poll(async () => listed(await deviceState(app.page)), { timeout: 20_000 }).toEqual(LOCAL_DEVICES);
  const sources = page.getByRole("listitem").filter({ hasText: "Local simulators" });
  await expect(sources).toContainText("Ready");
  expect([...new Set(fixture.calls())].sort()).toEqual([...LISTING].sort());
  const saved = JSON.parse(readFileSync(fixture.config, "utf8"));
  expect(saved).toMatchObject({ enabled: true, agent_access: false });
  expectPrivate(fixture.config);

  // "Check versions" asks each tool for its version, and only that.
  await page.getByRole("button", { name: "Check versions" }).click();
  const versions = page.getByRole("table", { name: "Versions on This machine" });
  await expect(versions.getByRole("row", { name: /^adb / })).toContainText("Android Debug Bridge version 1.0.41");
  await expect(versions.getByRole("row", { name: /^Android Emulator / })).toContainText(
    "Android emulator version 36.1.9.0",
  );
  await expect(versions.getByRole("row", { name: /^AXe / })).toContainText("axe 1.1.0");
  await expect(versions.getByRole("row", { name: /^idb / })).toContainText("Not installed");

  // Agents get access only from their own switch, and lose it with devices: turning devices on again does not give it back.
  await agents.click();
  await expect(agents).toHaveAttribute("aria-checked", "true");
  expect(JSON.parse(readFileSync(fixture.config, "utf8"))).toMatchObject({ enabled: true, agent_access: true });
  await use.click();
  await expect(use).toHaveAttribute("aria-checked", "false");
  await expect(agents).toHaveAttribute("aria-checked", "false");
  await expect(agents).toBeDisabled();
  expect(JSON.parse(readFileSync(fixture.config, "utf8"))).toMatchObject({ enabled: false, agent_access: false });
  expect((await deviceState(app.page)).devices, "turning devices off forgets what was listed").toEqual([]);
  await use.click();
  await expect(use).toHaveAttribute("aria-checked", "true");
  await expect(agents).toHaveAttribute("aria-checked", "false");
  expect(JSON.parse(readFileSync(fixture.config, "utf8"))).toMatchObject({ enabled: true, agent_access: false });
  expect(fixture.calls().filter((line) => !LISTING.has(line) && !/ (-version|--version|version)$/.test(line))).toEqual(
    [],
  );
  await app.quit();
});

test("an open device streams its screen and takes a tap; closing it keeps it running, and power off stops an emulator but never a phone", async ({
  launch,
}) => {
  const home = newHome();
  const fixture = lab(home);
  const app = await launch(home, fixture.env);
  await configure(app.page, { enabled: true });
  expect(listed(await call<DeviceState>(app.page, "device_refresh"))).toEqual(LOCAL_DEVICES);
  const tap = { type: "tap", x: 0.25, y: 0.5 };

  // A device takes input only while a thread has it open.
  expect(await refused(app.page, "device_input", { host: "local", device: "emulator-5554", input: tap })).toContain(
    "Open Pixel 9",
  );
  const session = await call<DeviceSession_Serialize>(app.page, "device_open", {
    thread: "t",
    host: "local",
    device: "emulator-5554",
  });
  expect(session).toMatchObject({ thread: "t", host: "local", device: "emulator-5554", by_agent: false });

  // Frames: the 16-byte header, then the PNG the device tool wrote.
  const stream = await startStream(app.page, "t", "local", "emulator-5554");
  await expect.poll(async () => (await frames(app.page)).length, { timeout: 10_000 }).toBeGreaterThan(0);
  const [first] = await frames(app.page);
  expect(first).toEqual({ magic: "ADF1", seq: 1, width: WIDTH, height: HEIGHT, length: 16 + fixture.screen.length });
  expect(
    await refused(app.page, "device_stream_start", {
      thread: "other",
      host: "local",
      device: "emulator-5554",
      frames: "__CHANNEL__:1",
      events: "__CHANNEL__:2",
    }),
    "only the thread that opened a device streams it",
  ).not.toBe("");

  await call(app.page, "device_input", { host: "local", device: "emulator-5554", input: tap });
  await call(app.page, "device_input", {
    host: "local",
    device: "emulator-5554",
    input: { type: "button", button: "home" },
  });
  expect(fixture.calls()).toEqual(
    expect.arrayContaining([
      "adb -s emulator-5554 shell input tap 90 320",
      "adb -s emulator-5554 shell input keyevent 3",
    ]),
  );

  // "Save screenshot" writes the screen as it is into Downloads, which Windows keeps for the account whatever its home.
  const shot = await call<Screenshot_Serialize>(app.page, "device_screenshot", {
    host: "local",
    device: "emulator-5554",
  });
  expect(shot).toMatchObject({ width: WIDTH, height: HEIGHT });
  const known = "(New-Object -ComObject Shell.Application).NameSpace('shell:Downloads').Self.Path";
  const downloads = windows
    ? execFileSync("powershell.exe", ["-NoProfile", "-Command", known], { encoding: "utf8" }).trim()
    : join(home, "Downloads");
  expect(dirname(shot.path!)).toBe(downloads);
  expect(basename(shot.path!)).toMatch(/^Pixel 9 \d{4}-\d\d-\d\d \d\d\.\d\d\.\d\d\.png$/);
  expect(readFileSync(shot.path!).equals(fixture.screen)).toBe(true);
  rmSync(shot.path!);

  // Closing the panel's device stops its stream and leaves the device running.
  await call(app.page, "device_stream_stop", { stream });
  const closed = await call<DeviceState>(app.page, "device_close", {
    thread: "t",
    host: "local",
    device: "emulator-5554",
  });
  expect(closed.sessions).toEqual([]);
  expect(fixture.calls().filter((line) => line.includes(" emu kill"))).toEqual([]);
  // The stream reads the screen no more; an image equal to the last one was never sent again anyway.
  const reads = () => fixture.calls().filter((line) => line === "adb -s emulator-5554 exec-out screencap -p").length;
  await delay(500);
  const read = reads();
  await delay(1_500);
  expect(reads(), "the screen is no longer read after the stream stopped").toBe(read);
  expect((await frames(app.page)).map(({ seq }) => seq)).toEqual([1]);
  expect(await refused(app.page, "device_input", { host: "local", device: "emulator-5554", input: tap })).not.toBe("");

  // Power off: a phone is never powered off, an emulator is.
  await call(app.page, "device_open", { thread: "t", host: "local", device: "R5CT1234" });
  await call(app.page, "device_close", { thread: "t", host: "local", device: "R5CT1234", shutdown: true });
  expect(
    fixture.calls().filter((line) => line.startsWith("adb -s R5CT1234 ") && !line.endsWith(" shell getprop")),
  ).toEqual([]);
  await call(app.page, "device_open", { thread: "t", host: "local", device: "emulator-5554" });
  await call(app.page, "device_close", { thread: "t", host: "local", device: "emulator-5554", shutdown: true });
  expect(fixture.calls()).toContain("adb -s emulator-5554 emu kill");
  await app.quit();
});

test("a machine over SSH is saved only after its connection test passed, and its devices are listed beside this computer's", async ({
  launch,
}) => {
  const home = newHome();
  const fixture = lab(home);
  const app = await launch(home, fixture.env);
  const settings = await openSettings(app.page, "Devices");
  const page = settings.getByRole("region", { name: "Devices", exact: true });
  await page.getByRole("switch", { name: "Use devices", exact: true }).click();
  await expect.poll(async () => listed(await deviceState(app.page)), { timeout: 20_000 }).toEqual(LOCAL_DEVICES);

  await page.getByRole("button", { name: "Add source" }).click();
  const editor = page.getByRole("form", { name: "Add device host" });
  await editor.getByRole("textbox", { name: "Name" }).fill("Office");
  await editor.getByRole("textbox", { name: "SSH target" }).fill("unreachable.test");
  await editor.getByRole("button", { name: "Test connection" }).click();
  await expect(editor.getByRole("alert")).toContainText("Could not resolve the host name unreachable.test");
  await expect(editor.getByRole("list", { name: "Connection checks" })).toContainText("✗ SSH");
  await expect(editor.getByRole("button", { name: "Save host" })).toBeDisabled();
  expect(JSON.parse(readFileSync(fixture.config, "utf8")).hosts ?? [], "a failed test saves nothing").toEqual([]);
  expect(await refused(app.page, "device_host_save", { ticket: "made-up" })).toContain("Test the connection again");
  // A host is tested with the user's ssh, without a prompt, and nothing runs there but `sh -s`.
  const tried = fixture.calls().filter((line) => line.startsWith("ssh "));
  expect(tried.length).toBeGreaterThan(0);
  for (const line of tried) {
    expect(line).toContain("-o BatchMode=yes");
    expect(line).toMatch(/ -- unreachable\.test sh -s$/);
  }

  await editor.getByRole("textbox", { name: "SSH target" }).fill("lab");
  await editor.getByRole("button", { name: "Test connection" }).click();
  await expect(editor.getByRole("status")).toHaveText("Connection checks passed");
  const checks = editor.getByRole("list", { name: "Connection checks" });
  await expect(checks).toContainText("✓ SSH: Logged in to lab without a prompt.");
  await expect(checks).toContainText("✓ Android SDK");
  await editor.getByRole("button", { name: "Save host" }).click();
  await expect(editor).toHaveCount(0);
  const row = page.getByRole("listitem").filter({ hasText: "Office" });
  await expect(row).toContainText("Machine over SSH · lab");
  expect(JSON.parse(readFileSync(fixture.config, "utf8")).hosts).toEqual([
    { kind: "ssh", id: "office", label: "Office", target: "lab", identity_file: null, port: null },
  ]);
  // Saving lists the new host in the background: its emulator, beside this computer's devices.
  await expect
    .poll(async () => listed(await deviceState(app.page), "office"), { timeout: 20_000 })
    .toEqual([["emulator-5560", "Lab Pixel", true, false]]);
  expect(listed(await deviceState(app.page))).toEqual(LOCAL_DEVICES);
  await expect(row).toContainText("Ready");
  expect(fixture.calls()).toContain("lab adb devices -l");

  await page.getByRole("button", { name: "Remove Office" }).click();
  await expect(row).toHaveCount(0);
  expect(JSON.parse(readFileSync(fixture.config, "utf8")).hosts).toEqual([]);
  expect((await deviceState(app.page)).devices.filter((device) => device.host === "office")).toEqual([]);
  await app.quit();
});

test("agents get the device tools only in sessions started while both switches are on, and the tools act for their own thread", async ({
  launch,
}) => {
  const home = newHome();
  const fixture = lab(home);
  // npm installs a batch file on Windows, beside the script for a Unix shell.
  const cli = join(home, ".harness", "bin", windows ? "agent-device.cmd" : "agent-device");
  const marker = join(home, ".harness", "agent-device-started");
  writeFileSync(join(dirname(cli), "agent-device"), `#!/bin/sh\ntouch "${marker}"\nprintf "%s\\n" "$@"\n`, {
    mode: 0o755,
  });
  if (windows)
    writeFileSync(
      cli,
      `@echo off\r\ntype nul > "${marker}"\r\n:next\r\necho %1\r\nshift\r\nif not "%~1"=="" goto next\r\n`,
    );
  const dump = join(home, ".harness", "agents");
  mkdirSync(dump, { recursive: true });
  const agent = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [
    { id: "a", title: "A", cwd: home, updated: 1, command: agent },
    { id: "b", title: "B", cwd: home, updated: 2, command: agent },
  ]);
  const app = await launch(home, { ...fixture.env, ADE_FAKE_DUMP: dump, ADE_FAKE_CHUNKS: "3", ADE_FAKE_RATE: "1000" });
  const chat = app.page.getByTestId("chat");
  await expect(chat).toHaveAttribute("data-thread", "b");
  // A session started while devices are off has no device tools.
  await expect.poll(() => dumps(dump).length, { timeout: 15_000 }).toBe(1);
  expect(deviceServer(dumps(dump)[0]!)).toBeUndefined();

  // Use devices on its own still gives agents nothing.
  await configure(app.page, { enabled: true });
  const socket = join(home, ".agents", "app", "devices.sock");
  expectPrivate(socket);

  await configure(app.page, { agent_access: true });
  await app.page.locator('[data-session="a"]').click();
  await expect(chat).toHaveAttribute("data-thread", "a");
  await expect.poll(() => dumps(dump).length, { timeout: 15_000 }).toBe(2);
  const server = deviceServer(dumps(dump)[1]!)!;
  expect(server).toBeDefined();
  expect(server.args).toEqual(["--device-mcp"]);
  expect(server.env.map(({ name }) => name).sort()).toEqual(["ADE_DEVICE_SOCKET", "ADE_DEVICE_TOKEN"]);
  expect(server.env.find(({ name }) => name === "ADE_DEVICE_SOCKET")?.value).toBe(socket);

  const mcp = runMcp(server, home);
  const hello = (
    await mcp.request("initialize", {
      protocolVersion: "2025-06-18",
      capabilities: {},
      clientInfo: { name: "e2e", version: "1" },
    })
  ).result as {
    serverInfo: { name: string };
    protocolVersion: string;
  };
  expect(hello).toMatchObject({ protocolVersion: "2025-06-18", serverInfo: { name: "ade-devices" } });
  mcp.notify("notifications/initialized");
  const tools = ((await mcp.request("tools/list")).result as { tools: { name: string }[] }).tools.map(
    ({ name }) => name,
  );
  expect(tools).toEqual(["device_list", "device_open", "device_screenshot", "device_input", "device_close"]);

  const list = await mcp.json("device_list");
  expect(list).toMatchObject({ open: [] });
  expect((list.devices as { id: string; name: string }[]).map(({ id }) => id)).toEqual(
    expect.arrayContaining(["emulator-5554", "R5CT1234", "Tablet_35"]),
  );
  const opened = await mcp.json("device_open", { deviceId: "emulator-5554" });
  expect(opened).toMatchObject({ device: { hostId: "local", id: "emulator-5554", name: "Pixel 9" } });
  expect(existsSync(marker), "device_open never starts an automation runner").toBe(false);
  const target = opened.agentDevice as { command: string; session: string; targetArgs: string[] };
  expect(target.command).toBe(cli);
  expect(target.session).toMatch(/^ade-[0-9a-f]{32}$/);
  expect(target.targetArgs).toEqual([
    "--platform",
    "android",
    "--serial",
    "emulator-5554",
    "--session",
    target.session,
  ]);
  expect(
    execFileSync(cli, [...target.targetArgs, "snapshot", "-i"], {
      encoding: "utf8",
      env: { PATH: SYSTEM_PATH },
      shell: windows,
    })
      .trim()
      .split(/\r?\n/),
  ).toEqual([...target.targetArgs, "snapshot", "-i"]);
  expect(existsSync(marker)).toBe(true);
  // The user sees it: thread a has it open, opened by its agent.
  expect((await deviceState(app.page)).sessions).toEqual([
    expect.objectContaining({ thread: "a", host: "local", device: "emulator-5554", by_agent: true }),
  ]);

  const shot = await mcp.tool("device_screenshot");
  expect(shot.isError).toBeFalsy();
  const image = shot.content.find((part) => part.type === "image")!;
  expect(image.mimeType).toBe("image/png");
  expect(Buffer.from(image.data!, "base64").equals(fixture.screen)).toBe(true);
  expect(await mcp.json("device_input", { action: "tap", x: 180, y: 480 })).not.toHaveProperty("error");
  expect(fixture.calls()).toContain("adb -s emulator-5554 shell input tap 180 480");
  expect(await mcp.json("device_list")).toMatchObject({ open: [{ hostId: "local", deviceId: "emulator-5554" }] });
  expect(await mcp.json("device_close")).toEqual({});
  expect(
    fixture.calls().filter((line) => line.includes(" emu kill")),
    "an agent's close keeps the device running",
  ).toEqual([]);

  // Turning agents' access off refuses the next call of a session that already has the tools.
  await configure(app.page, { agent_access: false });
  expect((await mcp.json("device_list")).error).toContain(ACCESS_OFF);
  expect(await mcp.close()).toBe(0);

  // A token the app never gave gets nothing, even with both switches on.
  await configure(app.page, { agent_access: true });
  const forged = runMcp(
    {
      ...server,
      env: server.env.map((entry) => (entry.name === "ADE_DEVICE_TOKEN" ? { ...entry, value: "made-up" } : entry)),
    },
    home,
  );
  await forged.request("initialize", {
    protocolVersion: "2025-06-18",
    capabilities: {},
    clientInfo: { name: "e2e", version: "1" },
  });
  expect((await forged.json("device_list")).error).toContain(ACCESS_OFF);
  expect(await forged.close()).toBe(0);
  await app.quit();
});

test("the Device panel shows a live screen that takes taps, and leaving it stops the stream but not the device", async ({
  launch,
}) => {
  const home = newHome();
  const fixture = lab(home);
  const agent = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [{ id: "t", title: "T", cwd: home, updated: 1, command: agent }]);
  const app = await launch(home, { ...fixture.env, ADE_FAKE_CHUNKS: "3", ADE_FAKE_RATE: "1000" });
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "t");

  // First use: T3 Code's setup, with agents' control off unless the user turns it on.
  const panel = await openDevicePanel(app.page);
  await expect(panel.getByRole("heading", { name: "Set up devices" })).toBeVisible();
  await expect(panel.getByRole("switch", { name: "Allow agent control" })).toHaveAttribute("aria-checked", "false");
  expect(fixture.calls()).toEqual([]);
  await panel.getByRole("button", { name: "Use devices", exact: true }).click();
  await expect(panel.getByRole("button", { name: "Open Pixel 9" })).toBeVisible({ timeout: 20_000 });
  await expect(panel.getByRole("button", { name: "Start Tablet 35" })).toBeVisible();
  expect(JSON.parse(readFileSync(fixture.config, "utf8"))).toMatchObject({ enabled: true, agent_access: false });

  await panel.getByRole("button", { name: "Open Pixel 9" }).click();
  const screen = panel.getByLabel("Android Emulator screen");
  await expect(screen).toHaveAttribute("data-live", "true", { timeout: 10_000 });
  // The canvas draws the device's own pixels: green above, blue below.
  const colors = await screen.evaluate((canvas: HTMLCanvasElement) => {
    const context = canvas.getContext("2d")!;
    const at = (y: number) => Array.from(context.getImageData(canvas.width / 2, y, 1, 1).data.slice(0, 3));
    return { size: [canvas.width, canvas.height], top: at(canvas.height / 4), bottom: at((3 * canvas.height) / 4) };
  });
  expect(colors).toEqual({ size: [WIDTH, HEIGHT], top: TOP, bottom: BOTTOM });

  // The screen takes touches once the device has said what it takes, which also brings its Home button.
  await expect(panel.getByRole("button", { name: "Home", exact: true })).toBeVisible();
  const box = (await screen.boundingBox())!;
  await app.page.mouse.click(box.x + box.width / 4, box.y + box.height / 2);
  await expect
    .poll(() => fixture.calls().filter((line) => line.startsWith("adb -s emulator-5554 shell input tap ")))
    .toEqual(["adb -s emulator-5554 shell input tap 90 320"]);
  await panel.getByRole("button", { name: "Home" }).click();
  await expect.poll(() => fixture.calls()).toContain("adb -s emulator-5554 shell input keyevent 3");

  // "All devices" leaves the device running: its stream stops and nothing powers it off.
  await panel.getByRole("button", { name: "All devices" }).click();
  await expect(panel.getByRole("button", { name: "Open Pixel 9" })).toBeVisible();
  const reads = () => fixture.calls().filter((line) => line === "adb -s emulator-5554 exec-out screencap -p").length;
  await delay(500);
  const after = reads();
  await delay(1_500);
  expect(reads(), "the screen is no longer read").toBe(after);
  expect(fixture.calls().filter((line) => line.includes(" emu kill"))).toEqual([]);
  await app.quit();
});

test("Tools offers only what the open device takes and shows what the device answers, and an iOS Simulator takes taps through AXe", async ({
  launch,
}) => {
  const home = newHome();
  const fixture = lab(home);
  const agent = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [{ id: "t", title: "T", cwd: home, updated: 1, command: agent }]);
  const app = await launch(home, { ...fixture.env, ADE_FAKE_CHUNKS: "3", ADE_FAKE_RATE: "1000" });
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "t");
  await configure(app.page, { enabled: true });
  const panel = await openDevicePanel(app.page);
  const tools = panel.getByRole("complementary", { name: "Device tools" });
  const access = tools.getByRole("region", { name: "Accessibility" });
  const appearance = tools.getByRole("group", { name: "Appearance" });
  /** Opens `name` from the list and waits for its first frame. */
  const open = async (name: string, screen: string) => {
    await panel.getByRole("button", { name: `Open ${name}` }).click({ timeout: 20_000 });
    await expect(panel.getByLabel(screen)).toHaveAttribute("data-live", "true", { timeout: 10_000 });
  };
  /** Opens Tools and gives its sections, in order. */
  const sections = async () => {
    await panel.getByRole("button", { name: "Tools", exact: true }).click();
    await expect(tools).toBeVisible();
    return tools
      .locator(":scope > section")
      .evaluateAll((nodes) => nodes.map((node) => node.getAttribute("aria-label")));
  };
  const back = async () => {
    await panel.getByRole("button", { name: "All devices" }).click();
    await expect(panel.getByRole("button", { name: "Open Pixel 9" })).toBeVisible();
  };

  // Text pasted over the screen is typed on the device, a line break as Enter.
  await open("Pixel 9", "Android Emulator screen");
  await expect(panel.getByRole("button", { name: "Home", exact: true })).toBeVisible();
  await paste(panel.getByLabel("Android Emulator screen"), "hi there\r\nok");
  await expect
    .poll(() => fixture.calls().filter((line) => /^adb -s emulator-5554 shell input (text|keyevent 66)/.test(line)))
    .toEqual([
      "adb -s emulator-5554 shell input text hi%sthere",
      "adb -s emulator-5554 shell input keyevent 66",
      "adb -s emulator-5554 shell input text ok",
    ]);

  // An emulator takes every Android section. Increase Contrast and push notifications are the iOS Simulator's.
  expect(await sections()).toEqual([
    "Appearance",
    "Text size",
    "Accessibility",
    "Network",
    "Orientation",
    "Location",
    "Permissions",
    "Open link",
    "App",
  ]);
  await expect(access.getByRole("switch", { name: "Reduce Motion" })).toBeVisible();
  await expect(access.getByRole("switch", { name: "Increase Contrast" })).toHaveCount(0);
  // Each change runs on this device, and the drawer then shows what the device reports.
  await expect(appearance.getByRole("button", { name: "Light" })).toHaveAttribute("aria-pressed", "true");
  await appearance.getByRole("button", { name: "Dark" }).click();
  await expect(appearance.getByRole("button", { name: "Dark" })).toHaveAttribute("aria-pressed", "true");
  const network = tools.getByRole("switch", { name: "Wi-Fi and mobile data" });
  await expect(network).toHaveAttribute("aria-checked", "true");
  await network.click();
  await expect(network).toHaveAttribute("aria-checked", "false");
  expect(fixture.calls()).toEqual(
    expect.arrayContaining([
      "adb -s emulator-5554 shell cmd uimode night yes",
      "adb -s emulator-5554 shell svc wifi disable",
      "adb -s emulator-5554 shell svc data disable",
    ]),
  );
  await back();

  // A phone has no location or network here, since turning its network off would cut adb over Wi-Fi, and it has no
  // power off.
  await open("Samsung SM-S921B", "Android device screen");
  expect(await sections()).toEqual([
    "Appearance",
    "Text size",
    "Accessibility",
    "Orientation",
    "Permissions",
    "Open link",
    "App",
  ]);
  // Dark mode stayed the emulator's own, and showing Tools changed nothing on the phone.
  await expect(appearance.getByRole("button", { name: "Light" })).toHaveAttribute("aria-pressed", "true");
  await expect(panel.getByRole("button", { name: "Power off device" })).toHaveCount(0);
  await back();
  const changed = fixture
    .calls()
    .filter((line) => /^adb -s R5CT1234 shell (cmd uimode night \w|svc |settings put |wm |cmd window )/.test(line));
  expect(changed).toEqual([]);

  if (mac) {
    // An iOS Simulator takes taps in points through AXe: 360 by 640 pixels are 120 by 213 points on an iPhone 17 Pro.
    await open("iPhone 17 Pro", "iOS Simulator screen");
    const screen = panel.getByLabel("iOS Simulator screen");
    await expect(panel.getByRole("button", { name: "Home", exact: true })).toBeVisible();
    const box = (await screen.boundingBox())!;
    await app.page.mouse.click(box.x + box.width / 4, box.y + box.height / 2);
    await panel.getByRole("button", { name: "Home", exact: true }).click();
    const axe = () => fixture.calls().filter((line) => /^axe (tap|button|swipe|type|key) /.test(line));
    await paste(screen, "hello");
    await expect
      .poll(axe)
      .toEqual([
        `axe tap -x 30 -y 107 --udid ${UDID}`,
        `axe button home --udid ${UDID}`,
        `axe type --stdin --udid ${UDID}`,
      ]);
    for (const missing of ["Back", "Recent apps", "Rotate device"])
      await expect(panel.getByRole("button", { name: missing, exact: true })).toHaveCount(0);
    expect(await sections()).toEqual([
      "Appearance",
      "Text size",
      "Accessibility",
      "Location",
      "Permissions",
      "Open link",
      "App",
      "Push notification",
    ]);
    await expect(access.getByRole("switch", { name: "Increase Contrast" })).toBeVisible();
    await expect(access.getByRole("switch", { name: "Reduce Motion" })).toHaveCount(0);
    await appearance.getByRole("button", { name: "Dark" }).click();
    await expect(appearance.getByRole("button", { name: "Dark" })).toHaveAttribute("aria-pressed", "true");
    expect(fixture.calls()).toContain(`xcrun simctl ui ${UDID} appearance dark`);
    await back();
  }
  await app.quit();
});

test("a device that is off starts when opened, opens as the device it runs as, and powering it off lists it as off again", async ({
  launch,
}) => {
  const home = newHome();
  const fixture = lab(home);
  const agent = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [{ id: "t", title: "T", cwd: home, updated: 1, command: agent }]);
  const app = await launch(home, { ...fixture.env, ADE_FAKE_CHUNKS: "3", ADE_FAKE_RATE: "1000" });
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "t");
  await configure(app.page, { enabled: true });
  const panel = await openDevicePanel(app.page);

  // An emulator image starts, is found among the emulators by its image name and opens as that emulator.
  await panel.getByRole("button", { name: "Start Tablet 35" }).click({ timeout: 20_000 });
  await expect(panel.getByRole("status").filter({ hasText: "Starting device…" })).toBeVisible();
  await expect(panel.getByLabel("Android Emulator screen")).toHaveAttribute("data-live", "true", { timeout: 20_000 });
  expect(fixture.calls()).toEqual(
    expect.arrayContaining([
      "emulator -avd Tablet_35 -no-boot-anim",
      "adb -s emulator-5556 emu avd name",
      "adb -s emulator-5556 shell getprop sys.boot_completed",
    ]),
  );
  const started = await deviceState(app.page);
  expect(started.sessions).toEqual([
    expect.objectContaining({ thread: "t", host: "local", device: "emulator-5556", opened_as: "Tablet_35" }),
  ]);
  expect(listed(started)).toContainEqual(["emulator-5556", "Tablet 35", true, false]);
  expect(listed(started).map(([id]) => id)).not.toContain("Tablet_35");

  await panel.getByRole("button", { name: "Power off device" }).click();
  await expect(panel.getByRole("button", { name: "Start Tablet 35" })).toBeVisible({ timeout: 20_000 });
  expect(fixture.calls()).toContain("adb -s emulator-5556 emu kill");
  expect((await deviceState(app.page)).sessions).toEqual([]);

  if (mac) {
    // A simulator that is off: `simctl bootstatus -b` starts it and returns once it is up.
    await panel.getByRole("button", { name: "Start iPhone 17", exact: true }).click();
    await expect(panel.getByLabel("iOS Simulator screen")).toHaveAttribute("data-live", "true", { timeout: 20_000 });
    expect(fixture.calls()).toContain(`xcrun simctl bootstatus ${OFF_UDID} -b`);
    expect(listed(await deviceState(app.page))).toContainEqual([OFF_UDID, "iPhone 17", true, false]);
    await panel.getByRole("button", { name: "Power off device" }).click();
    await expect(panel.getByRole("button", { name: "Start iPhone 17", exact: true })).toBeVisible({ timeout: 20_000 });
    expect(fixture.calls()).toContain(`xcrun simctl shutdown ${OFF_UDID}`);
  }
  // Nothing else was powered off.
  expect(fixture.calls().filter((line) => line.includes(" emu kill") || line.includes("simctl shutdown"))).toEqual([
    "adb -s emulator-5556 emu kill",
    ...(mac ? [`xcrun simctl shutdown ${OFF_UDID}`] : []),
  ]);
  await app.quit();
});

test("the agents' MCP bridge answers without ADE and never reaches a device on its own", async () => {
  const home = newHome();
  const mcp = runMcp(
    {
      name: "ade-devices",
      command: process.env.ADE_APP!,
      args: ["--device-mcp"],
      env: [
        { name: "ADE_DEVICE_SOCKET", value: join(home, "nothing-listens-here.sock") },
        { name: "ADE_DEVICE_TOKEN", value: "made-up" },
      ],
    },
    home,
  );
  const hello = (
    await mcp.request("initialize", {
      protocolVersion: "2024-11-05",
      capabilities: {},
      clientInfo: { name: "e2e", version: "1" },
    })
  ).result;
  expect(hello).toMatchObject({ protocolVersion: "2024-11-05", serverInfo: { name: "ade-devices" } });
  const answer = await mcp.json("device_list");
  expect(answer.error).toContain("ADE is not running");
  const unknown = await mcp.request("resources/list");
  expect(unknown.error).toMatchObject({ code: -32601 });
  expect(await mcp.close()).toBe(0);
});

test("a connection test result says what to do, and only a passed one gives a ticket", async ({ launch }) => {
  const home = newHome();
  const fixture = lab(home);
  const app = await launch(home, fixture.env);
  await configure(app.page, { enabled: true });
  const host = (target: string, more: Record<string, unknown> = {}) => ({
    kind: "ssh",
    id: "",
    label: "Office",
    target,
    port: null,
    identity_file: null,
    ...more,
  });
  const failed = await call<HostTest_Serialize>(app.page, "device_host_test", { host: host("unreachable.test") });
  expect(failed).toMatchObject({ ok: false, ticket: null });
  expect(failed.error).toContain("Could not resolve the host name unreachable.test");
  const missingKey = await call<HostTest_Serialize>(app.page, "device_host_test", {
    host: host("lab", { identity_file: "~/.ssh/not-here" }),
  });
  expect(missingKey).toMatchObject({
    ok: false,
    ticket: null,
    error: "The key file ~/.ssh/not-here does not exist on this computer.",
  });
  const option = await call<HostTest_Serialize>(app.page, "device_host_test", { host: host("-oProxyCommand=false") });
  expect(option).toMatchObject({ ok: false, ticket: null, checks: [] });
  expect(option.error).toContain("is not an SSH destination");
  expect(
    fixture.calls().some((line) => line.includes("ProxyCommand")),
    "a target that reads as an option never reaches ssh",
  ).toBe(false);
  const passed = await call<HostTest_Serialize>(app.page, "device_host_test", { host: host("lab") });
  expect(passed.ok).toBe(true);
  expect(passed.ticket).toMatch(/^[0-9a-f]{32}$/);
  const saved = await call<DeviceState>(app.page, "device_host_save", { ticket: passed.ticket });
  expect(saved.sources).toEqual([
    { kind: "ssh", id: "office", label: "Office", target: "lab", identity_file: null, port: null },
  ]);
  expect(await refused(app.page, "device_host_save", { ticket: passed.ticket }), "a ticket saves once").toContain(
    "Test the connection again",
  );
  await app.quit();
});
