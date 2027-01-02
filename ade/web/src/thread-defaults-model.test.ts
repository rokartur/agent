import { expect, test } from "vitest";
import { modelChoices, startsWith } from "./thread-defaults-model";

const device = {
  model: "claude-opus-5-6",
  default_model: "",
  thinking: "max",
  default_thinking: "",
  efforts: ["low", "medium", "high", "max"],
  built_in: ["claude-opus-5-6", "high", "ask"] as [string, string, string],
};

test("a project's own model and level win over this device's, and only the levels the model has are offered", () => {
  expect(startsWith(device, undefined)).toMatchObject({ model: "claude-opus-5-6", thinking: "max", inherited: "high" });
  const own = { project: "/app", model: "gpt-6-luna", thinking: "", permission_mode: "", efforts: ["low", "high"] };
  expect(startsWith(device, own)).toEqual({
    model: "gpt-6-luna",
    levels: ["low", "high"],
    thinking: "high",
    inherited: "high",
  });
  expect(startsWith(device, { ...own, thinking: "low" }).thinking).toBe("low");
});

test("the model that stands in is another provider's", () => {
  const catalog = {
    models: ["anthropic/claude-opus-5-6", "anthropic/claude-haiku-5", "usagefleet/usagefleet/codex/gpt-6-luna"],
    model_names: { "usagefleet/codex/gpt-6-luna": "GPT-6 Luna" },
  };
  expect(modelChoices(catalog, "", "claude-opus-5-6")).toEqual([
    { value: "usagefleet/codex/gpt-6-luna", name: "GPT-6 Luna", description: "usagefleet" },
  ]);
  expect(modelChoices(catalog, "gone-1").at(-1)?.value).toBe("gone-1");
});
