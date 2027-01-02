import { expect, test } from "vitest";
import { letterItem, nextChoice, offItems, type PanelItem } from "./panel-items";
import type { SessionInfo } from "./ipc";

const session = { project: "/work/app", pristine: true } as SessionInfo;
const item = (key: string, off?: PanelItem["off"]): PanelItem => ({ label: key, key, off, onSelect: () => {} });

test("a letter opens its surface unless that is off", () => {
  const off = offItems(session, true);
  const items = [item("B"), item("S", off.S)];
  expect(letterItem(items, "b")?.key).toBe("B");
  expect(letterItem(items, "s")).toBeUndefined();
  expect(letterItem([item("S", offItems({ ...session, pristine: false }, true).S)], "s")?.key).toBe("S");
});

test("a scratch thread has no diff and a remote project no pull requests", () => {
  const scratch = offItems({ ...session, project: "/home/me/.agents/app/scratch" }, false);
  expect(scratch.D?.menu).toContain("Git repositories");
  expect(scratch.P).toBeDefined();
  expect(offItems(session, true)).toMatchObject({ D: undefined, P: undefined, L: undefined });
});

test("arrows go around the surfaces", () => {
  expect(["ArrowDown", "ArrowUp"].map((key) => nextChoice(key, -1, 3))).toEqual([0, 2]);
  expect(nextChoice("ArrowDown", 2, 3)).toBe(0);
  expect(nextChoice("ArrowLeft", 0, 3)).toBe(2);
  expect(["Home", "End"].map((key) => nextChoice(key, 1, 3))).toEqual([0, 2]);
  expect(nextChoice("Tab", 0, 3)).toBeUndefined();
});
