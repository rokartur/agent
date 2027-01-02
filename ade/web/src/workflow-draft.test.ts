import { expect, it } from "vitest";
import { afterSave, onDiskChange, sameText } from "./workflow-draft";

const base = { text: "a\n", hash: "1" };
const disk = { text: "b\n", hash: "2" };

it("takes a change on disk while nothing is unsaved", () => {
  expect(onDiskChange({ disk, base, text: "a\n", saving: null })).toBe("follow");
});

it("asks when the change is under unsaved text, and not when both say the same", () => {
  expect(onDiskChange({ disk, base, text: "c\n", saving: null })).toBe("stale");
  expect(onDiskChange({ disk, base: null, text: "c\n", saving: null })).toBe("stale");
  expect(onDiskChange({ disk, base, text: "b\n", saving: null })).toBe("follow");
});

it("knows the echo of its own save from a change by another program", () => {
  expect(onDiskChange({ disk, base, text: "b more\n", saving: "b\n" })).toBe("none");
  expect(onDiskChange({ disk, base, text: "c\n", saving: "c\n" })).toBe("stale");
  expect(onDiskChange({ disk: base, base, text: "c\n", saving: null })).toBe("none");
});

it("says that a plain save turned the file's triggers off, until they are enabled again", () => {
  const off = afterSave({ enabled: false, hadTriggers: true, before: null });
  expect(off).toBe("triggers-off");
  expect(afterSave({ enabled: false, hadTriggers: false, before: off })).toBe("triggers-off");
  expect(afterSave({ enabled: true, hadTriggers: true, before: off })).toBe("running");
  expect(afterSave({ enabled: false, hadTriggers: false, before: null })).toBe("running");
});

it("does not call a file with Windows line ends changed", () => {
  expect(sameText("a\r\nb", "a\nb")).toBe(true);
});
