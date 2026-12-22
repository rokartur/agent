import { expect, test } from "vitest";
import { children, phrase, sessionItem } from "./palette-model";

const base = {
  id: "42",
  title: "Inventory",
  folder: "~/store",
  branch: "cherry-preview",
  project: "/tmp/peach",
  pull_requests: ["123"],
};
test("NAV-12 matches a linked PR, branch, project and quoted contiguous phrase but not private content", () => {
  for (const term of ["PR #123", "#123", "CHERRY", "peach", "inventory", '"cherry-preview"'])
    expect(sessionItem(base, term, "Store")).toMatchObject({ label: "Inventory" });
  expect(sessionItem(base, '"Store cherry-preview"', "Store")).toBeNull();
  expect(phrase('  "pear tree" ')).toBe("pear tree");
  expect(sessionItem({ ...base, private: true }, "inventory", "Store", "message")).toBeNull();
  expect(sessionItem({ ...base, side_parent: "1" }, "inventory", "Store")).toBeNull();
  const peer = sessionItem(base, "inventory", "Store", undefined, { id: "remote", label: "Mac" });
  expect(peer?.linked).toEqual({ environment: "remote", session: "42" });
  expect(peer?.id).not.toBe(sessionItem(base, "inventory", "Store")?.id);
});

test("NAV-14 all children inherit an unavailable parent's reason and recover their own when enabled", () => {
  const submenu = [
    { id: "one", label: "One" },
    { id: "two", label: "Two", reason: "Not connected" },
  ];
  const parent = { id: "parent", label: "Action", submenu, reason: "Open a project first." };
  expect(children(parent).map((item) => item.reason)).toEqual([parent.reason, parent.reason]);
  expect(children({ ...parent, reason: undefined }).map((item) => item.reason)).toEqual([undefined, "Not connected"]);
});
