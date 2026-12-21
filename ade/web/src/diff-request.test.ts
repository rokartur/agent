import { describe, expect, it, vi } from "vitest";
import { reviewPath, coalesceRefresh } from "./diff-request";

describe("Open diff from a tool call", () => {
  const files = ["a/readme.md", "b/readme.md", "src/a #1%?.ts", "src/readme.md"];
  it("uses the repository root even when the agent works under a subdirectory", () => {
    expect(reviewPath("readme.md", "/repo/src", "/repo", files)).toBe("src/readme.md");
    expect(reviewPath("../b/readme.md", "/repo/src", "/repo", files)).toBe("b/readme.md");
    expect(reviewPath("/repo/src/a #1%?.ts", "/repo/src", "/repo", files)).toBe("src/a #1%?.ts");
    expect(reviewPath("file:///repo/a/readme.md", "/repo/src", "/repo", files)).toBe("a/readme.md");
    expect(reviewPath("src/readme.md", "/repo/src", "/repo", files)).toBe("src/readme.md");
  });

  it("keeps the recorded change visible until an exact, unambiguous path appears", () => {
    expect(reviewPath("readme.md", "/repo", "/repo", files)).toBeUndefined();
    expect(reviewPath("/repo-other/a/readme.md", "/repo", "/repo", files)).toBeUndefined();
    expect(reviewPath("../../a/readme.md", "/repo/src", "/repo", files)).toBeUndefined();
    expect(reviewPath("/repo/a/readme.md", "/repo", "/repo", [])).toBeUndefined();
    expect(reviewPath("a/Readme.md", "/repo", "/repo", files)).toBeUndefined();
    expect(reviewPath("D:\\REPO\\A\\Readme.md", "d:\\repo", "d:/repo", files)).toBe("a/readme.md");
    expect(reviewPath("D:\\REPO\\A\\Readme.md", "d:\\repo", "d:/repo", [...files, "A/readme.md"])).toBeUndefined();
  });

  it("combines updates during a read into one follow-up, and drops it when the session closes", async () => {
    let finish!: () => void;
    const read = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          finish = resolve;
        }),
    );
    const refresh = coalesceRefresh(read);
    refresh.request();
    refresh.request();
    refresh.request();
    expect(read).toHaveBeenCalledTimes(1);
    finish();
    await Promise.resolve();
    expect(read).toHaveBeenCalledTimes(2);
    refresh.request();
    refresh.dispose();
    finish();
    await Promise.resolve();
    expect(read).toHaveBeenCalledTimes(2);
  });
});
