import { it, expect } from "vitest";
import { chipsOf, withoutChip } from "./composer-mentions";
import { promptParts } from "./composer-tokens";
import { modelMentions } from "./composer-sources";
it("a project path may contain spaces and match only a whole token outside code", () => {
  const value = "/work/New Orchard",
    known = {
      projects: new Map([
        ["/work/New", "New"],
        [value, "Orchard"],
      ]),
    };
  const text = "Compare " + value + " to " + value + "/file.ts and `" + value + "`";
  const parts = promptParts(text, known.projects);
  expect(parts.map((part) => part.text).join("")).toBe(text);
  const chips = chipsOf(parts, known);
  expect(chips).toEqual([{ kind: "project", value, title: value, label: "Orchard" }]);
  expect(withoutChip(text, chips[0]!, known)).toBe("Compare to " + value + "/file.ts and `" + value + "`");
});
it("provider-qualified models stay distinct and leave settings unchanged", () => {
  const choices = ["opencode/opus", "second/opus"].map((value) => ({ value, name: "Opus", description: "" }));
  const result = modelMentions(
    [
      {
        category: "model",
        id: "model",
        current: "opencode/opus",
        name: "Model",
        choices,
        via_mode: false,
      },
    ],
    "agent",
  );
  expect(result.map((item) => item.id)).toEqual(["opus:opencode", "opus:second"]);
});
