// The parts of the capture dialogs rendered to a string: the list of sources, what stands in the way of a capture, and
// a running recording. No window, screen or device is touched: the sources are made up here.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import type { MediaSources } from "./media-ipc";
import { RecordingFace, SourceList, SourceNotes } from "./window-snapshot-dialogs.tsx";
import { permissionHint, sourceOptions } from "./window-snapshot-model";
import { annotatable } from "./window-snapshot.tsx";

const noop = () => {};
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

/** The buttons of a rendered string: their attributes and their visible text, as the ui kit nests spans inside. */
function buttons(markup: string) {
  return [...markup.matchAll(/<button\b([^>]*)>([\s\S]*?)<\/button>/g)].map((found) => ({
    label: (found[2] ?? "").replace(/<[^>]+>/g, ""),
    disabled: /\sdisabled=""/.test(found[1] ?? ""),
    busy: /\saria-busy="true"/.test(found[1] ?? ""),
  }));
}

describe("the list of sources (CP-01, CP-02)", () => {
  test("every source is a button with its label", () => {
    const html = renderToStaticMarkup(
      <SourceList options={sourceOptions(sources, "all")} empty="Nothing." busy="" onPick={noop} />,
    );
    expect(buttons(html)).toEqual([
      { label: "Fixture Editor — notes.txt", disabled: false, busy: false },
      { label: "Fixture Terminal", disabled: false, busy: false },
      { label: "iPhone 17 — iOS 27.0", disabled: false, busy: false },
      { label: "Pixel 9 — emulator-5554", disabled: false, busy: false },
    ]);
  });

  test("while one is captured it is the busy one and none can be pressed", () => {
    const html = renderToStaticMarkup(
      <SourceList options={sourceOptions(sources, "windows")} empty="Nothing." busy="window:42" onPick={noop} />,
    );
    expect(buttons(html)).toEqual([
      { label: "Fixture Editor — notes.txt", disabled: true, busy: false },
      { label: "Fixture Terminal", disabled: true, busy: true },
    ]);
  });

  test("no source is a sentence, not an empty list", () => {
    const html = renderToStaticMarkup(
      <SourceList options={[]} empty="No other windows are available." busy="" onPick={noop} />,
    );
    expect(html).toBe("<p>No other windows are available.</p>");
  });

  test("a window's title is text, never markup", () => {
    const hostile: MediaSources = {
      windows: [{ id: 7, app: "Fixture", title: "<script>", label: "Fixture — <script>alert(1)</script>" }],
      devices: [],
      notes: [],
    };
    const html = renderToStaticMarkup(
      <SourceList options={sourceOptions(hostile, "windows")} empty="Nothing." busy="" onPick={noop} />,
    );
    expect(html).not.toContain("<script>");
    expect(html).toContain("Fixture — &lt;script&gt;alert(1)&lt;/script&gt;");
  });
});

describe("what stands in the way of a capture (CP-06)", () => {
  test("a denied permission is explained, with the way to the setting", () => {
    const hint = permissionHint({ screen_recording: "denied", accessibility: "granted" });
    const html = renderToStaticMarkup(<SourceNotes hint={hint} notes={[]} onSettings={noop} />);
    expect(html).toContain("Allow Screen Recording for Agent");
    expect(buttons(html)).toEqual([{ label: "Open settings", disabled: false, busy: false }]);
  });

  test("a tool that is not installed is a note without a button", () => {
    const html = renderToStaticMarkup(<SourceNotes hint={null} notes={sources.notes} onSettings={noop} />);
    expect(html).toContain("<p>adb is not installed, so Android devices are not listed.</p>");
    expect(buttons(html)).toEqual([]);
  });

  test("nothing in the way shows nothing", () => {
    const hint = permissionHint({ screen_recording: "granted", accessibility: "granted" });
    expect(hint).toBeNull();
    expect(renderToStaticMarkup(<SourceNotes hint={hint} notes={[]} onSettings={noop} />)).toBe("");
  });
});

describe("a running recording (CP-04, CP-05)", () => {
  test("shows what is recorded, the time against the limit, and the two ways to end", () => {
    const html = renderToStaticMarkup(
      <RecordingFace
        name="Fixture Editor — notes.txt"
        elapsed={65}
        limit={180}
        saving={false}
        onStop={noop}
        onDiscard={noop}
      />,
    );
    expect(html).toContain('role="group" aria-label="Screen recording"');
    expect(html).toContain('<span role="status">Recording…</span>');
    expect(html).toContain('title="Fixture Editor — notes.txt"');
    expect(html).toContain("1:05 / 3:00");
    expect(buttons(html)).toEqual([
      { label: "Discard", disabled: false, busy: false },
      { label: "Stop and attach", disabled: false, busy: false },
    ]);
  });

  test("the time never passes the limit", () => {
    const html = renderToStaticMarkup(
      <RecordingFace name="Fixture" elapsed={400} limit={180} saving={false} onStop={noop} onDiscard={noop} />,
    );
    expect(html).toContain("3:00 / 3:00");
  });

  test("while the file is collected it says so and cannot be discarded", () => {
    const html = renderToStaticMarkup(
      <RecordingFace name="Fixture" elapsed={12} limit={180} saving onStop={noop} onDiscard={noop} />,
    );
    expect(html).toContain('<span role="status">Saving the recording…</span>');
    expect(buttons(html)).toEqual([
      { label: "Discard", disabled: true, busy: false },
      { label: "Stop and attach", disabled: false, busy: true },
    ]);
  });
});

describe("the pictures of a draft that can be drawn on (AN-01)", () => {
  test("only pictures the webview draws, and none that failed to attach", () => {
    const files = [
      { name: "shot.png", type: "image/png", state: "done" },
      { name: "photo.heic", type: "image/heic", state: "done" },
      { name: "notes.txt", type: "text/plain", state: "done" },
      { name: "broken.png", type: "image/png", state: "error" },
      { name: "pasted", type: "image/jpeg", state: "uploading" },
      { name: "scan.webp", type: "", state: "done" },
    ] as const;
    expect(annotatable([...files]).map((file) => file.name)).toEqual(["shot.png", "pasted", "scan.webp"]);
  });
});
