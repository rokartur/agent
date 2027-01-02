import { expect, test } from "vitest";
import {
  approvalLabel,
  optionName,
  permissionAct,
  REJECT_WITH_NOTE,
  splitOptions,
  type PermissionPress,
} from "./approval-options";

const options = [
  { id: "once", kind: "allow_once", name: "Allow once" },
  { id: "always", kind: "allow_always", name: "Allow for this session" },
  { id: "no", kind: "reject_once", name: "Reject" },
];
const noted = [...options, { id: REJECT_WITH_NOTE, kind: "reject_once", name: "Reject and say why" }];
const press = (key: string, more: Partial<PermissionPress> = {}) =>
  permissionAct(noted, { key, repeat: false, settling: false, on: "card", ...more });

test("the two buttons are the first refusal and the answer for this once; the rest is behind the ellipsis", () => {
  const split = splitOptions(noted);
  expect([split.decline?.id, split.approve?.id]).toEqual(["no", "once"]);
  expect(split.more.map((option) => option.id)).toEqual(["always", REJECT_WITH_NOTE]);
  expect(splitOptions([options[1]])).toEqual({ decline: undefined, approve: undefined, more: [options[1]] });
});

test("a plain name reads as T3 Code's, any other stays the agent's", () => {
  expect(options.map(optionName)).toEqual(["Approve", "Allow for this session", "Decline"]);
  expect(optionName({ id: "a", kind: "allow_once", name: "Allow writes to /etc" })).toBe("Allow writes to /etc");
  expect(optionName({ id: "a", kind: "allow_always", name: "Allow" })).toBe("Allow");
  expect(optionName({ id: "bare", kind: "reject_once", name: "" })).toBe("bare");
});

test("a request is named by its tool call", () => {
  expect(approvalLabel({ kind: "execute" })).toBe("Command approval");
  expect(approvalLabel({ rawInput: { command: "ls" } })).toBe("Command approval");
  expect(approvalLabel({ kind: "delete" })).toBe("File change approval");
  expect(approvalLabel({ kind: "read" })).toBe("File read approval");
  expect(approvalLabel({ kind: "fetch" })).toBe("App permission approval");
  expect(approvalLabel(null)).toBe("App permission approval");
});

test("the CLI's letters and digits answer, in either case", () => {
  for (const key of ["y", "Y", "1", "Enter"]) expect(press(key)).toEqual({ choose: "once" });
  for (const key of ["a", "2"]) expect(press(key)).toEqual({ choose: "always" });
  for (const key of ["n", "3", "Escape"]) expect(press(key)).toEqual({ choose: "no" });
  expect(press("4")).toEqual({ note: REJECT_WITH_NOTE });
  expect(press("x")).toBeNull();
});

test("a key pressed as the request opens never approves; a refusal goes out at once", () => {
  for (const key of ["y", "1", "a", "2", "Enter"]) expect(press(key, { settling: true })).toBe("nothing");
  expect(press("Enter", { settling: true, on: { option: "once" } })).toBe("nothing");
  for (const key of ["n", "3", "Escape"]) expect(press(key, { settling: true })).toEqual({ choose: "no" });
});

test("a held key answers nothing", () => {
  for (const key of ["y", "2", "n", "Escape", "Enter", "4", "Tab"])
    expect(press(key, { repeat: true })).toBe("nothing");
});

test("Enter gives the focused answer, opens the menu on the ellipsis, and approves once on the card", () => {
  expect(press("Enter", { on: { option: "no" } })).toEqual({ choose: "no" });
  expect(press("Enter", { on: "more" })).toBeNull();
  expect(press("ArrowDown", { on: "more" })).toBeNull();
  expect(press("ArrowUp", { on: "more" })).toEqual({ step: -1 });
});

test("Tab adds a note to the focused answer only where the agent reads one", () => {
  expect(press("Tab", { on: { option: "always" } })).toEqual({ note: "always" });
  expect(press("Tab")).toEqual({ note: "once" });
  expect(press("Tab", { on: "more" })).toBeNull();
  expect(permissionAct(options, { key: "Tab", repeat: false, settling: false, on: "card" })).toBeNull();
  expect(permissionAct(options, { key: "4", repeat: false, settling: false, on: "card" })).toBeNull();
});

test("with the focus on the thread only letters and digits are the request's", () => {
  expect(press("y", { on: "thread" })).toEqual({ choose: "once" });
  for (const key of ["Enter", "Escape", "Tab", "ArrowDown", "PageDown"])
    expect(press(key, { on: "thread" })).toBeNull();
  expect(press("y", { on: "thread", settling: true })).toBe("nothing");
});
