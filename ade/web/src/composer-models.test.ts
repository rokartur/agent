import { expect, test } from "vitest";
import {
  choiceLabel,
  effortLevel,
  makerOf,
  modeIcon,
  modelProvider,
  neighbour,
  sortedOptions,
  twinNames,
  type Choice,
} from "./composer-models";
import type { ConfigOption } from "./ipc";

const choice = (value: string, name = value, description = ""): Choice => ({ value, name, description });
const option = (id: string, category = ""): ConfigOption => ({
  id,
  name: id,
  category,
  current: "",
  choices: [],
  via_mode: false,
});

test("each permission mode has its own icon, Claude's names included", () => {
  expect(["ask", "accept-edits", "full-access", "plan", "auto"].map(modeIcon)).toEqual([
    "mode-supervised",
    "mode-accept-edits",
    "mode-full-access",
    "mode-plan",
    "mode-auto",
  ]);
  expect(["default", "acceptEdits", "bypassPermissions"].map(modeIcon)).toEqual([
    "mode-supervised",
    "mode-accept-edits",
    "mode-full-access",
  ]);
});

test("a model belongs to the provider its agent names, else to the one its name tells", () => {
  expect(modelProvider(choice("opus", "Opus", "anthropic · work · 200k context"))).toBe("anthropic");
  expect(modelProvider(choice("openai/gpt-5", "GPT-5", "The largest model"))).toBe("openai");
  expect(modelProvider(choice("claude-opus-5", "Opus 5", "The largest model"))).toBe("anthropic");
  expect(modelProvider(choice("auto", "Auto"))).toBe("Models");
  expect(makerOf(choice("devstral-2"))).toBe("mistral");
});

test("levels and modes read as words", () => {
  expect(choiceLabel({ name: "xhigh", value: "xhigh" })).toBe("Extra High");
  expect(choiceLabel({ name: "", value: "full access" })).toBe("Full access");
  expect(choiceLabel({ name: "constructor", value: "x" })).toBe("constructor");
});

test("five bars stand for the levels, none for off", () => {
  const levels = ["off", "low", "medium", "high"].map((value) => choice(value));
  expect(levels.map(({ value }) => effortLevel(levels, value))).toEqual([0, 2, 3, 5]);
  expect(effortLevel(levels, "max")).toBeNull();
});

test("the speed goes under the models, and stands by itself for an agent without any", () => {
  const speed = option("serviceTier");
  const config = [option("model", "model"), option("effort", "thought_level"), speed, option("cyber")];
  const sorted = sortedOptions(config);
  expect(sorted.speed).toBe(speed);
  expect(sorted.others.map(({ id }) => id)).toEqual(["cyber"]);
  expect(sortedOptions([speed]).others).toEqual([speed]);
});

test("a model moves within its half of the list only", () => {
  const rows = ["a", "b", "c"].map((value) => choice(value));
  const starred = new Set(["a"]);
  expect(neighbour(rows, starred, "b", -1)).toBeNull();
  expect(neighbour(rows, starred, "b", 1)).toBe(2);
  expect(neighbour(rows, starred, "c", 1)).toBeNull();
});

test("two rows of one name are twins", () => {
  expect(twinNames([choice("a", "Opus"), choice("b", "Opus"), choice("c", "Sonnet")])).toEqual(new Set(["Opus"]));
});
