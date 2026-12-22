import { expect, test } from "vitest";
import { commandMenu, skillMenu } from "./composer-menu-items";

const commands = ["Check", "check"].map((name) => ({
  name: "skill:" + name,
  description: "Review changes",
  hint: "fx-skill",
}));

test("fx shows a single dollar suggestion and preserves an exact spelling", () => {
  for (const query of ["", "ch", "CHECK"]) expect(skillMenu({ commands, query })).toHaveLength(1);
  for (const query of ["Check", "check"]) {
    expect(skillMenu({ commands, query })).toMatchObject([{ insert: "$" + query + " " }]);
  }
});

test("fx skills are neither slash commands nor expandable local templates", () => {
  expect(commandMenu({ commands, query: "", atStart: true })).toEqual([]);
  expect(skillMenu({ commands, query: "", expand: true })).toEqual([]);
  expect(skillMenu({ commands: [{ ...commands[0]!, hint: "" }], query: "" })).toMatchObject([
    { insert: "/skill:Check " },
  ]);
});
