import { expect, test } from "vitest";
import { effortToApply, harnessChoices } from "./composer-controls";
import type { ConfigOption } from "./ipc";

const option = (category: string, current: string, values: string[]): ConfigOption => ({
  id: category,
  category,
  name: category,
  via_mode: false,
  current,
  choices: values.map((value) => ({ value, name: value, description: "" })),
});
const config = (model: string, effort: string, levels: string[]) => [
  option("model", model, ["a", "b"]),
  option("thought_level", effort, levels),
];

test("the effort waits for the agent to change model, then follows it once", () => {
  const wanted = { model: "b", effort: "high" };
  expect(effortToApply(config("a", "low", ["low", "high"]), wanted)).toBeNull();
  expect(effortToApply(config("b", "low", ["low", "high"]), wanted)?.id).toBe("thought_level");
  expect(effortToApply(config("b", "high", ["low", "high"]), wanted)).toBeNull();
});

test("a model that does not offer the effort, or any, keeps its own", () => {
  const wanted = { model: "b", effort: "max" };
  expect(effortToApply(config("b", "low", ["low", "high"]), wanted)).toBeNull();
  expect(effortToApply([option("model", "b", ["b"])], wanted)).toBeNull();
});

test("a thread on Agent has no agent to pick; one another agent began offers only that agent and Agent", () => {
  const agents = [
    { name: "agent serve", command: ["agent", "serve"] },
    { name: "Codex", command: ["codex", "app-server"] },
    { name: "OpenCode", command: ["opencode", "acp"] },
  ];
  for (const command of [[], ["agent", "serve"], ["/opt/bin/agent", "acp"], ["agent", "serve", "--on", "studio"]])
    expect(harnessChoices(agents, command)).toEqual([]);
  expect(harnessChoices(agents, ["opencode", "acp"]).map((choice) => choice.name)).toEqual(["OpenCode", "Agent"]);
  expect(harnessChoices([], ["/x/other.exe", "acp"]).map((choice) => choice.name)).toEqual(["other", "Agent"]);
});
