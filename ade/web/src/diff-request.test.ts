import { describe, expect, it } from "vitest";
import { pathInFolder, reviewPath } from "./diff-request";

it("reads a file of a diff from the thread's folder inside the repository, and none outside it", () => {
  expect(pathInFolder("packages/app/src/a.ts", "packages/app/")).toBe("src/a.ts");
  expect(pathInFolder("src/a.ts", "")).toBe("src/a.ts");
  expect(pathInFolder("packages/apple/a.ts", "packages/app/")).toBeUndefined();
});

describe("Open diff from a tool call", () => {
  const files = ["a/readme.md", "b/readme.md", "src/a #1%?.ts", "src/readme.md"];
  it("uses the repository root even when the agent works under a subdirectory", () => {
    expect(reviewPath("readme.md", "/repo/src", "/repo", files)).toBe("src/readme.md");
    expect(reviewPath("../b/readme.md", "/repo/src", "/repo", files)).toBe("b/readme.md");
    expect(reviewPath("/repo/src/a #1%?.ts", "/repo/src", "/repo", files)).toBe("src/a #1%?.ts");
    expect(reviewPath("file:///repo/a/readme.md", "/repo/src", "/repo", files)).toBe("a/readme.md");
    expect(reviewPath("src/readme.md", "/repo/src", "/repo", files)).toBe("src/readme.md");
  });
});
