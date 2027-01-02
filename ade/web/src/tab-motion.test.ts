import { describe, expect, test } from "vitest";
import { tabsChanged } from "./tab-motion";

describe("tabsChanged", () => {
  test("names the tabs that came and went", () => {
    expect(tabsChanged(["diff", "files"], ["diff", "files", "terminal"])).toEqual({ gone: [], come: ["terminal"] });
    expect(tabsChanged(["diff", "files", "terminal"], ["diff", "terminal"])).toEqual({ gone: ["files"], come: [] });
  });

  test("leaves the tabs of another thread still, and an empty strip that fills", () => {
    expect(tabsChanged(["diff", "files"], ["terminal"])).toBeUndefined();
    expect(tabsChanged([], ["diff", "files"])).toBeUndefined();
  });

  test("leaves a new order still, and a file shown in place of the last one", () => {
    expect(tabsChanged(["diff", "files"], ["files", "diff"])).toBeUndefined();
    expect(tabsChanged(["diff", "file:a", "files"], ["diff", "file:b", "files"])).toBeUndefined();
  });
});
