import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import type { ConfigOption } from "./ipc";
import { isCustom, orderedModels } from "./model-preferences";

test("a custom model shows in the picker even when its id was hidden", () => {
  const choice = (value: string, description: string) => ({ value, name: value, description });
  const choices = [choice("gpt-5.5", ""), choice("gpt-5.4", ""), choice("mine", "Custom model")];
  const option = { current: "gpt-5.5", choices } as unknown as ConfigOption;
  const shown = orderedModels(option, { hidden: ["gpt-5.4", "mine"], order: [] }, new Set());
  expect(shown.map(({ value }) => value)).toEqual(["gpt-5.5", "mine"]);
  expect(option.choices.map(isCustom)).toEqual([false, false, true]);
  const host = readFileSync(join(import.meta.dirname, "../../host/src/providers/models.rs"), "utf8");
  expect(host).toContain('description: "Custom model".to_string()');
});
