// The group picker's choices (BAR-58): the groups there are, and a new one of the name typed.
import { expect, it } from "vitest";
import { groupChoices } from "./sidebar-group-dialogs";

const groups = [{ id: "g", name: "Launch", icon: null, color: null, collapsed: false }];
const choices = (query: string) =>
  groupChoices(groups, () => ["Fix login", "Write notes"], query).map((item) => [item.label, item.description]);

it("lists each group with its threads, and offers a new group only for a name none has", () => {
  const launch = ["Launch", "2 threads · Fix login"];
  expect(choices("  ")).toEqual([launch]);
  expect(choices("launch ")).toEqual([launch]);
  expect(choices(" Docs ")).toEqual([launch, ["Create group “Docs”", undefined]]);
});
