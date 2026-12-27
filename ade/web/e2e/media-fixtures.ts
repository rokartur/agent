// What the voice, media and capture specs share. Everything here is made up: the windows are two names in a JSON
// file, the capture tools are shell scripts that write fixed bytes, the pictures and sounds are generated. The app
// reads them through ADE_MEDIA_TOOLS and ADE_FAKE_DICTATION (ade/tauri/src/{media,speech}.rs), so no spec looks at
// the real screen, a real device or a microphone, opens another app, or asks the system for a permission.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { deflateSync } from "node:zlib";
import type { Page } from "@playwright/test";
import { expect } from "./app";

export const UDID = "0A1B2C3D-0000-4000-8000-000000000001";
export const WINDOWS = [
  { id: 41, app: "Fixture Editor", title: "notes.txt" },
  { id: 42, app: "Fixture Terminal" },
];
/** What a fake recorder leaves as its file. */
export const FAKE_VIDEO = "fake-video";
export const NEEDS_INTERRUPTS =
  "SIGINT is ignored in this process, so the fake recorders cannot be told to stop: run the suite in the foreground, not with `&` from a script";

const SIMULATORS = {
  devices: {
    "com.apple.CoreSimulator.SimRuntime.iOS-27-0": [{ udid: UDID, name: "iPhone 17", state: "Booted" }],
    "com.apple.CoreSimulator.SimRuntime.iOS-26-4": [{ udid: `${UDID}-off`, name: "iPhone 16", state: "Shutdown" }],
  },
};

// A recorder waits in `wait`, where a shell runs a trap at once, and marks `ready` once it listens for its
// interrupt: one sent earlier would end it without a file. It mirrors the fixtures of ade/tauri/src/media/record.rs.
const RECORD = `echo $$ > "$here/recorder.pid"
trap 'printf ${FAKE_VIDEO} > "$last"; : > "$here/ended"; exit 0' INT
: > "$here/ready"
while :; do sleep 1 & wait $!; done`;

/** `screencapture`: a picture of a window is the folder's `window.png`; with `-v` it records until interrupted. */
export const SCREENCAPTURE = `here="$(dirname "$0")"
for last; do :; done
echo "$*" >> "$here/asked"
if [ "$1" != -v ]; then
  cp "$here/window.png" "$last"
  exit 0
fi
${RECORD}
`;

/** `xcrun simctl`: one booted simulator, whose screenshot is the folder's `device.png`. Listing is not written down. */
export const XCRUN = `here="$(dirname "$0")"
for last; do :; done
if [ "$2" = list ]; then
  cat "$here/simulators.json"
  exit 0
fi
echo "$*" >> "$here/asked"
if [ "$4" = screenshot ]; then
  cp "$here/device.png" "$last"
  exit 0
fi
${RECORD}
`;

/** `adb`: one ready device and one that is not authorized. Its recording stays on the "device" until it is pulled. */
export const ADB = `here="$(dirname "$0")"
echo "$*" >> "$here/asked"
case "$*" in
  'devices -l') cat "$here/devices.txt" ;;
  '-s emulator-5554 exec-out screencap -p') cat "$here/device.png" ;;
  *'shell screenrecord'*)
    echo $$ > "$here/recorder.pid"
    trap ': > "$here/ended"; exit 0' INT
    : > "$here/ready"
    while :; do sleep 1 & wait $!; done ;;
  *'pkill -INT'*) kill -INT "$(cat "$here/recorder.pid")" ;;
  *' pull '*)
    if [ -e "$here/ended" ]; then
      printf ${FAKE_VIDEO} > "$5"
    else
      echo 'adb: error: remote object does not exist' >&2
      exit 1
    fi ;;
  *'pkill -KILL'*) ;;
  *) echo "unexpected: $*" >&2; exit 2 ;;
esac
`;

export const DEVICES = "List of devices attached\nemulator-5554 device model:Pixel_9\nR58M unauthorized\n";

const made: string[] = [];

/** A folder for ADE_MEDIA_TOOLS with two windows, one simulator, one Android device and the three fake tools. */
export function fakeTools() {
  // The name carries the milestone: parallel sessions share the machine's /tmp (AGENTS.md).
  const dir = mkdtempSync(join(process.platform === "win32" ? tmpdir() : "/tmp", "ade-t3-6517-media-e2e-"));
  made.push(dir);
  const lines = (name: string) =>
    existsSync(join(dir, name)) ? readFileSync(join(dir, name), "utf8").split("\n").filter(Boolean) : [];
  const tools = {
    dir,
    /** Writes the executable `name`, replacing the one before it. */
    tool(name: string, body: string) {
      // Removed first: a script that still runs keeps its own text, and the new one is a new file.
      rmSync(join(dir, name), { force: true });
      writeFileSync(join(dir, name), `#!/bin/sh\n${body}`, { mode: 0o755 });
    },
    file(name: string, content: string | Buffer) {
      writeFileSync(join(dir, name), content);
    },
    /** The arguments each tool was run with, in order. Listing simulators is not among them. */
    asked: () => lines("asked"),
    /** What the app would have opened: a path, `reveal <path>`, or a page of System Settings. */
    opened: () => lines("opened.log"),
    /** What a capture gave the user, in place of a loudspeaker: `sound <ms> <loudest sample>` and `flight`. */
    cues: () => lines("cues"),
    /** The names in the fake's Downloads folder. */
    downloads: () => (existsSync(join(dir, "Downloads")) ? readdirSync(join(dir, "Downloads")).sort() : []),
    /** Whether the last recorder was interrupted and ended its file, rather than being ended without one. Asking
     * forgets the answer, so the next recording is told apart from this one. */
    wasInterrupted() {
      const ended = existsSync(join(dir, "ended"));
      rmSync(join(dir, "ended"), { force: true });
      return ended;
    },
    /** Whether the process of the last recorder still runs. */
    recorderRuns() {
      try {
        process.kill(Number(readFileSync(join(dir, "recorder.pid"), "utf8")), 0);
        return true;
      } catch {
        return false;
      }
    },
    /** Resolves once the fake recorder that was just started listens for its interrupt. */
    async recorderReady() {
      await expect
        .poll(() => existsSync(join(dir, "ready")), { message: "the fake recorder started", timeout: 30_000 })
        .toBe(true);
      rmSync(join(dir, "ready"));
    },
  };
  tools.file("windows.json", JSON.stringify(WINDOWS));
  tools.file("simulators.json", JSON.stringify(SIMULATORS));
  tools.file("devices.txt", DEVICES);
  tools.file("window.png", png(96, 64, [32, 96, 160]));
  tools.file("device.png", png(48, 96, [160, 64, 32]));
  tools.tool("screencapture", SCREENCAPTURE);
  tools.tool("xcrun", XCRUN);
  tools.tool("adb", ADB);
  return tools;
}

/** Removes the folders `fakeTools` made; for `test.afterEach`. */
export function removeFakeTools() {
  for (const dir of made.splice(0)) rmSync(dir, { recursive: true, force: true, maxRetries: 5 });
}

/** Whether an interrupt reaches a child of this process. A process started with `&` from a script ignores SIGINT,
 * and so do its children: a shell cannot trap a signal that was ignored when it started. */
export function interruptsArrive() {
  return spawnSync("/bin/sh", ["-c", "trap 'exit 7' INT; kill -INT $$; exit 0"]).status === 7;
}

function crc32(bytes: Buffer) {
  let crc = 0xffffffff;
  for (const byte of bytes) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit++) crc = crc & 1 ? (crc >>> 1) ^ 0xedb88320 : crc >>> 1;
  }
  return (crc ^ 0xffffffff) >>> 0;
}

/** A PNG of one colour: small, valid, and made here rather than taken from anywhere. */
export function png(width: number, height: number, [red, green, blue]: [number, number, number]) {
  const chunk = (type: string, data: Buffer) => {
    const body = Buffer.concat([Buffer.from(type, "latin1"), data]);
    const frame = Buffer.alloc(8 + body.length);
    frame.writeUInt32BE(data.length, 0);
    body.copy(frame, 4);
    frame.writeUInt32BE(crc32(body), 4 + body.length);
    return frame;
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  // Eight bits a channel, RGB, deflate, no filter method, not interlaced.
  header.set([8, 2, 0, 0, 0], 8);
  // Each row starts with its filter, none.
  const row = Buffer.alloc(1 + width * 3);
  for (let x = 0; x < width; x++) row.set([red, green, blue], 1 + x * 3);
  const rows = Buffer.concat(Array.from({ length: height }, () => row));
  return Buffer.concat([
    Buffer.from("\x89PNG\r\n\x1a\n", "latin1"),
    chunk("IHDR", header),
    chunk("IDAT", deflateSync(rows)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

/** The width and height a PNG says it has. */
export function pngSize(bytes: Buffer) {
  return { width: bytes.readUInt32BE(16), height: bytes.readUInt32BE(20) };
}

/** `seconds` of silence as a mono 16-bit WAV at 8 kHz: a spec that plays it makes no sound. */
export function silentWav(seconds: number) {
  const rate = 8000;
  const samples = Math.round(rate * seconds);
  const bytes = Buffer.alloc(44 + samples * 2);
  bytes.write("RIFF", 0, "latin1");
  bytes.writeUInt32LE(36 + samples * 2, 4);
  bytes.write("WAVEfmt ", 8, "latin1");
  bytes.writeUInt32LE(16, 16);
  bytes.writeUInt16LE(1, 20);
  bytes.writeUInt16LE(1, 22);
  bytes.writeUInt32LE(rate, 24);
  bytes.writeUInt32LE(rate * 2, 28);
  bytes.writeUInt16LE(2, 32);
  bytes.writeUInt16LE(16, 34);
  bytes.write("data", 36, "latin1");
  bytes.writeUInt32LE(samples * 2, 40);
  return bytes;
}

/** The folder the app keeps a session's attachments in. */
export const blobsOf = (home: string) => join(home, ".agents", "app", "blobs");

/** Stores `content` as an attachment of the app under `home` and returns its path, as a sent prompt names it. */
export function storeBlob(home: string, name: string, content: string | Buffer) {
  const dir = join(blobsOf(home), "fixture");
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, name), content);
  return join(dir, name);
}

/** The stored attachments under `home` whose names end in `suffix`, as paths. */
export function storedBlobs(home: string, suffix: string) {
  const blobs = blobsOf(home);
  if (!existsSync(blobs)) return [];
  return readdirSync(blobs, { recursive: true, encoding: "utf8" })
    .filter((path) => path.endsWith(suffix))
    .map((path) => join(blobs, path))
    .sort();
}

/** Opens the composer's add menu and chooses `item`. */
export async function addMenu(page: Page, item: string) {
  await page.getByRole("button", { name: "Add files and more" }).click();
  await page.getByRole("menuitem", { name: item, exact: true }).click();
}

/** The composer's attachments whose names match `name`, by their remove buttons. */
export function attached(page: Page, name: RegExp) {
  return page.getByRole("button", { name: new RegExp(`^Remove ${name.source}$`) });
}
