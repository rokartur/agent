import { describe, expect, it, vi } from "vitest";
import { watchStatus } from "./plugin-status";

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
});
