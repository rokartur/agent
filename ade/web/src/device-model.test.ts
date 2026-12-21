import { describe, expect, test } from "vitest";
import type { DeviceState, DeviceSummary, HostSummary } from "./device-ipc";
import {
  decodeFrame,
  gesture,
  hostStatus,
  incompleteNote,
  keyInput,
  MAX_TEXT,
  parseLocation,
  pastedText,
  permissions,
  rotated,
  screenPoint,
  sections,
  sshDraftError,
  threadSessions,
  validAppId,
  validUrl,
  versionRows,
} from "./device-model";

function frame(magic: string, image: number[], width = 6, height = 12) {
  const bytes = new Uint8Array(16 + image.length);
  bytes.set([...magic].map((char) => char.charCodeAt(0)));
  const view = new DataView(bytes.buffer);
  view.setUint32(4, 7, true);
  view.setUint32(8, width, true);
  view.setUint32(12, height, true);
  bytes.set(image, 16);
  return bytes.buffer;
}

const device = (id: string, platform: "ios" | "android", physical = false): DeviceSummary => ({
  host: "local",
  id,
  platform,
  name: id,
  version: "",
  booted: true,
  physical,
});

describe("frames", () => {
  test("a frame is its header and a PNG or JPEG", () => {
    expect(decodeFrame(frame("ADF1", [0x89, 0x50, 0x4e, 0x47]))).toMatchObject({
      seq: 7,
      width: 6,
      height: 12,
      type: "image/png",
    });
    expect(decodeFrame(frame("ADF1", [0xff, 0xd8, 0xff]))?.type).toBe("image/jpeg");
  });

  test("anything else is dropped", () => {
    expect(decodeFrame(frame("XXXX", [0x89, 0x50]))).toBeNull();
    expect(decodeFrame(frame("ADF1", [0x47, 0x49, 0x46]))).toBeNull();
    expect(decodeFrame(frame("ADF1", [0x89, 0x50], 0, 12))).toBeNull();
    expect(decodeFrame(new ArrayBuffer(4))).toBeNull();
  });
});

describe("touches", () => {
  const rect = { left: 100, top: 50, width: 200, height: 400 };

  test("a point is a fraction of the drawn screen, and off it is nothing", () => {
    expect(screenPoint(200, 250, rect)).toEqual({ x: 0.5, y: 0.5 });
    expect(screenPoint(99, 250, rect)).toBeNull();
    expect(screenPoint(200, 451, rect)).toBeNull();
    expect(screenPoint(1, 1, { ...rect, width: 0 })).toBeNull();
  });

  test("a short touch taps, a held one presses and a moving one swipes", () => {
    expect(gesture({ x: 0.5, y: 0.5, at: 0 }, { x: 0.505, y: 0.5, at: 120 })).toEqual({ type: "tap", x: 0.5, y: 0.5 });
    expect(gesture({ x: 0.5, y: 0.5, at: 0 }, { x: 0.5, y: 0.5, at: 900 })).toEqual({
      type: "press",
      x: 0.5,
      y: 0.5,
      ms: 900,
    });
    expect(gesture({ x: 0.5, y: 0.8, at: 0 }, { x: 0.5, y: 0.2, at: 20 })).toEqual({
      type: "swipe",
      from_x: 0.5,
      from_y: 0.8,
      to_x: 0.5,
      to_y: 0.2,
      ms: 50,
    });
    expect(gesture({ x: 0, y: 0, at: 0 }, { x: 0, y: 0, at: 60_000 })).toMatchObject({ type: "press", ms: 10_000 });
  });

  test("characters type, named keys press, and shortcuts and Shift+Tab stay with the app", () => {
    const key = (key: string, more: Partial<{ metaKey: boolean; ctrlKey: boolean; shiftKey: boolean }> = {}) =>
      keyInput({ key, metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, ...more });
    expect(key("a")).toEqual({ text: "a" });
    expect(key("ł")).toEqual({ text: "ł" });
    expect(key(" ")).toEqual({ text: " " });
    expect(key("Enter")).toEqual({ key: "enter" });
    expect(key("ArrowLeft")).toEqual({ key: "left" });
    expect(key("Tab")).toEqual({ key: "tab" });
    expect(key("Tab", { shiftKey: true })).toBeNull();
    expect(key("s", { metaKey: true })).toBeNull();
    expect(key("c", { ctrlKey: true })).toBeNull();
    expect(key("Shift")).toBeNull();
  });

  test("pasted text keeps its lines and tabs, drops other control characters and comes in pieces the app takes", () => {
    expect(pastedText("hi there\r\nok\tdone\r")).toEqual(["hi there\nok\tdone\n"]);
    expect(pastedText("a\u0000b\u001bc\u007fd\u0085e")).toEqual(["abcde"]);
    expect(pastedText("")).toEqual([]);
    expect(pastedText("\u0007")).toEqual([]);
    const long = pastedText(`${"ł".repeat(MAX_TEXT)}xy`);
    expect(long.map((piece) => [...piece].length)).toEqual([MAX_TEXT, 2]);
    expect(long[1]).toBe("xy");
  });
});

describe("lists", () => {
  test("devices are grouped as T3 Code groups them, empty groups left out", () => {
    const grouped = sections([device("a", "android", true), device("b", "ios"), device("c", "android")]);
    expect(grouped.map((section) => [section.title, section.devices.map((entry) => entry.id)])).toEqual([
      ["iOS Simulators", ["b"]],
      ["Android Emulators", ["c"]],
      ["Android Devices", ["a"]],
    ]);
    expect(sections([device("c", "android")]).map((section) => section.title)).toEqual(["Android Emulators"]);
  });

  test("a thread's devices come in the order it opened them", () => {
    const session = (device: string, thread: string, opened_at: number) => ({
      thread,
      host: "local",
      device,
      opened_as: null,
      platform: "ios" as const,
      opened_at,
      by_agent: false,
    });
    const state = {
      sessions: [session("b", "t1", 20), session("x", "t2", 5), session("a", "t1", 10)],
    } as unknown as DeviceState;
    expect(threadSessions(state, "t1").map((entry) => entry.device)).toEqual(["a", "b"]);
  });

  test("a host's state and incomplete lists read as T3 Code says them", () => {
    const host = { label: "Mac mini", status: "starting", incomplete: [] } as unknown as HostSummary;
    expect(hostStatus(host)).toBe("Finding devices…");
    expect(incompleteNote(host)).toBeNull();
    expect(incompleteNote({ ...host, incomplete: ["android"] })).toBe("Android list on Mac mini may be incomplete.");
    expect(incompleteNote({ ...host, incomplete: ["ios", "android"] })).toBe(
      "iOS and Android lists on Mac mini may be incomplete.",
    );
  });
});

describe("tools", () => {
  test("a rotation turns a quarter at a time", () => {
    expect(rotated(null)).toBe("landscape_left");
    expect(rotated("landscape_right")).toBe("portrait");
  });

  test("iOS offers no notification permission, which simulators take only from the app", () => {
    expect(permissions("ios").map((entry) => entry.value)).not.toContain("notifications");
    expect(permissions("android").map((entry) => entry.value)).toContain("notifications");
  });

  test("locations, app ids and links are checked before they are sent", () => {
    expect(parseLocation("37.77", "-122.41")).toEqual({ latitude: 37.77, longitude: -122.41 });
    expect(parseLocation("91", "0")).toBeNull();
    expect(parseLocation("", "1")).toBeNull();
    expect(parseLocation("north", "1")).toBeNull();
    expect(validAppId("com.example.app")).toBe(true);
    expect(validAppId("-rf")).toBe(false);
    expect(validAppId("a b")).toBe(false);
    expect(validUrl("https://example.com/a?b=c")).toBe(true);
    expect(validUrl("myapp://open/item")).toBe(true);
    expect(validUrl("javascript:alert(1)")).toBe(false);
    expect(validUrl("not a link")).toBe(false);
  });

  test("a new SSH source says what is wrong before it is tested", () => {
    const draft = { label: "Mac mini", target: "me@mini", port: "", identity: "" };
    expect(sshDraftError(draft)).toBeNull();
    expect(sshDraftError({ ...draft, target: "-oProxyCommand=x" })).toMatch(/SSH alias/);
    expect(sshDraftError({ ...draft, target: "mini; rm" })).toMatch(/SSH alias/);
    expect(sshDraftError({ ...draft, port: "70000" })).toMatch(/port/);
    expect(sshDraftError({ ...draft, identity: "id_ed25519" })).toMatch(/key file/);
    expect(sshDraftError({ ...draft, label: " " })).toMatch(/name/);
  });

  test("versions are shown by tool name for one host", () => {
    const rows = versionRows(
      [
        { host: "local", tool: "adb", version: "Android Debug Bridge version 1.0.41", path: "/sdk/adb" },
        { host: "mini", tool: "xcode", version: "Xcode 26.2", path: "/usr/bin/xcodebuild" },
      ],
      "local",
    );
    expect(rows.map((row) => row.name)).toEqual(["adb"]);
  });
});
