import { expect, test } from "vitest";
import { attachmentActions, relativeMediaPath } from "./media";

test("a relative media path stays under its own workspace", () => {
  expect(relativeMediaPath("/work/project/a.png", "/work/project/")).toBe("a.png");
  expect(relativeMediaPath("C:\\work\\project\\a.png", "c:\\WORK")).toBe("project/a.png");
  for (const path of ["/work-other/a.png", "/work/../x.png", "/work//x.png", "/work/", "x.png"])
    expect(relativeMediaPath(path, "/work")).toBeUndefined();
  expect(attachmentActions("a.png", undefined, "a.png").map((item) => item.id)).toEqual([
    "copy-image",
    "copy-file",
    "copy-full-path",
    "copy-relative-path",
    "open-file",
    "save",
  ]);
});
