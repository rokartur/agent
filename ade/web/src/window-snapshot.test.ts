import { describe, expect, test } from "vitest";
import type { MediaSources } from "./media-ipc";
import {
  clipFile,
  missingCommand,
  noteOnlyNotice,
  permissionHint,
  sourceKey,
  sourceOptions,
  windowsFromLegacy,
} from "./window-snapshot-model";

const sources: MediaSources = {
  windows: [
    { id: 41, app: "Fixture Editor", title: "notes.txt", label: "Fixture Editor — notes.txt" },
    { id: 42, app: "Fixture Terminal", title: "", label: "Fixture Terminal" },
  ],
  devices: [
    { id: "0A1B2C3D-0000-4000-8000-000000000001", kind: "simulator", name: "iPhone 17", detail: "iOS 27.0" },
    { id: "emulator-5554", kind: "android", name: "Pixel 9", detail: "emulator-5554" },
  ],
  notes: ["adb is not installed, so Android devices are not listed."],
};

describe("capture sources (CP-01, CP-02)", () => {
  test("windows and devices become options with a stable key and a readable label", () => {
    expect(sourceOptions(sources, "all")).toEqual([
      { key: "window:41", group: "Windows", label: "Fixture Editor — notes.txt", source: { kind: "window", id: 41 } },
      { key: "window:42", group: "Windows", label: "Fixture Terminal", source: { kind: "window", id: 42 } },
      {
        key: "simulator:0A1B2C3D-0000-4000-8000-000000000001",
        group: "Devices",
        label: "iPhone 17 — iOS 27.0",
        source: { kind: "simulator", id: "0A1B2C3D-0000-4000-8000-000000000001" },
      },
      {
        key: "android:emulator-5554",
        group: "Devices",
        label: "Pixel 9 — emulator-5554",
        source: { kind: "android", id: "emulator-5554" },
      },
    ]);
    expect(sourceOptions(sources, "windows").map((option) => option.key)).toEqual(["window:41", "window:42"]);
    expect(sourceOptions(sources, "devices")).toHaveLength(2);
    expect(sourceKey({ kind: "android", id: "x" })).toBe("android:x");
  });

  test("the earlier window list still feeds the picker until the new command is registered", () => {
    expect(
      windowsFromLegacy([
        [7, "Fixture — one"],
        [8, "Fixture"],
      ]),
    ).toEqual({
      windows: [
        { id: 7, app: "Fixture — one", title: "", label: "Fixture — one" },
        { id: 8, app: "Fixture", title: "", label: "Fixture" },
      ],
      devices: [],
      notes: [],
    });
  });

  test("a command the app does not have yet is told apart from a command that failed", () => {
    expect(missingCommand("Command media_sources not found")).toBe(true);
    expect(missingCommand(new Error("media_sources not allowed. Permissions associated with this command: …"))).toBe(
      true,
    );
    expect(missingCommand("Command media_capture not allowed by ACL")).toBe(true);
    expect(missingCommand("The window has closed.")).toBe(false);
    expect(missingCommand("xcrun was not found on this Mac")).toBe(false);
  });
});

describe("what a capture gives back (CP-01, CP-05, CP-07)", () => {
  test("a snapshot without its picture says why and how to fix it", () => {
    expect(noteOnlyNotice([{ name: "snapshot-1.md" }, { name: "snapshot-1.png" }])).toBe("");
    expect(noteOnlyNotice([{ name: "snapshot-1.md" }])).toBe(
      "Attached the window note only. Check Screen Recording permission in System Settings, Privacy & Security.",
    );
    expect(noteOnlyNotice([])).toBe("");
  });

  test("a finished recording becomes a file with its name and type", () => {
    const clip = { id: "r1", name: "recording-20261220-141500.mov", mime: "video/quicktime", bytes: 3, seconds: 2 };
    const file = clipFile(clip, new Uint8Array([1, 2, 3]).buffer);
    expect([file.name, file.type, file.size]).toEqual(["recording-20261220-141500.mov", "video/quicktime", 3]);
  });

  test("a denied permission names the pane to open", () => {
    expect(permissionHint({ screen_recording: "denied", accessibility: "granted" })).toEqual({
      pane: "screen_recording",
      text: "Allow Screen Recording for Agent to capture pictures and recordings of windows.",
    });
    expect(permissionHint({ screen_recording: "granted", accessibility: "denied" })).toEqual({
      pane: "accessibility",
      text: "Allow Accessibility for Agent to include the text of a window in its snapshot.",
    });
    expect(permissionHint({ screen_recording: "granted", accessibility: "granted" })).toBeNull();
    expect(permissionHint({ screen_recording: "unknown", accessibility: "unknown" })).toBeNull();
  });
});
