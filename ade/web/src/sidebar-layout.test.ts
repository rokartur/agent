import { expect, test } from "vitest";
import { resolveLayout, moveLayoutItem } from "./sidebar-layout";

test("a device edit preserves future items, forms and lines, even after another read", () => {
  const layout = resolveLayout({
    top: ["title:wrap", "future:short"],
    middle: ["branch:next"],
    bottom: [],
    hidden: ["title"],
    later: ["next"],
  });
  const moved = moveLayoutItem(layout, "top", 0, "bottom");
  expect(resolveLayout(moved)).toEqual(moved);
  expect(moved.later).toEqual(["next"]);
  expect(moved.middle).toContain("branch:next");
  expect(moved.top).toContain("future:short");
  expect(moved.bottom).toContain("title:wrap");
  expect(moved.hidden).not.toContain("title");
  expect(moveLayoutItem(layout, "top", 0, "hidden")).toBe(layout);
  expect(resolveLayout({ projectName: "bottom", title: "top", unrecognized: "future" })).toMatchObject({
    unrecognized: "future",
    bottom: expect.arrayContaining(["projectName"]),
    top: expect.arrayContaining(["title"]),
  });
});
