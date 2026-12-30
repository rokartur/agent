// The parts of the capture dialogs rendered to a string: the list of sources, what stands in the way of a capture, and
// a running recording. No window, screen or device is touched: the sources are made up here.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import type { MediaSources } from "./media-ipc";
import { SourceList } from "./window-snapshot-dialogs.tsx";
import { sourceOptions } from "./window-snapshot-model";

const noop = () => {};

describe("the list of sources (CP-01, CP-02)", () => {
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
