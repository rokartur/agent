import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { PluginIndicator, accountLabels, watchStatus } from "./plugin-status";

const status = [
  {
    plugin: "team",
    parts: [
      { text: "OK", tone: "ok" },
      { text: "Slow", tone: "warn" },
      { text: "<busy>", tone: "error" },
    ],
    labels: [{ provider: "anthropic", account: "Work", label: "Design" }],
  },
];

describe("the active local CLI’s plugin display", () => {
  it("only labels the exact provider and account picked in /account", () => {
    expect(accountLabels(status, "anthropic", "Work")).toEqual(["Design"]);
    expect(accountLabels(status, "anthropic", "work")).toEqual([]);
    expect(accountLabels(status, "openai", "Work")).toEqual([]);
    expect(accountLabels([], "anthropic", "Work")).toEqual([]);
  });

  it("leaves no space when unset and treats a plugin’s text as text", () => {
    expect(renderToStaticMarkup(<PluginIndicator plugins={[]} />)).toBe("");
    expect(renderToStaticMarkup(<PluginIndicator plugins={[{ ...status[0]!, parts: [] }]} />)).toBe("");
    const html = renderToStaticMarkup(<PluginIndicator plugins={status} />);
    expect(html).toContain("&lt;busy&gt;");
    expect(html).not.toContain("<busy>");
    for (const tone of ["ok", "warn", "error"]) expect(html).toContain('data-tone="' + tone + '"');
    expect(html).not.toContain("Design");
  });

  it("discards a late replacement after a clear or a detach", async () => {
    let finish!: (value: typeof status) => void;
    const slow = () =>
      new Promise<typeof status>((resolve) => {
        finish = resolve;
      });
    const read = vi.fn(slow).mockImplementationOnce(slow).mockResolvedValueOnce([]);
    const display = vi.fn();
    const watch = watchStatus(read, display);
    const first = watch.refresh();
    await watch.refresh();
    finish(status);
    await first;
    expect(display.mock.calls).toEqual([[[]]]);
    const later = watch.refresh();
    watch.dispose();
    finish(status);
    await later;
    expect(display.mock.calls).toEqual([[[]]]);
  });

  it("removes stale labels when the active server no longer answers", async () => {
    const read = vi.fn().mockResolvedValueOnce(status).mockRejectedValueOnce(new Error("closed"));
    const display = vi.fn();
    const watch = watchStatus(read, display);
    await watch.refresh();
    await watch.refresh();
    expect(display.mock.calls).toEqual([[status], [[]]]);
  });
});
