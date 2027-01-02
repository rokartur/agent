import type { IconName } from "../icons";
import { msg, translate } from "./internationalization";
import type { ConfigOption } from "./ipc";

export type Choice = ConfigOption["choices"][number];

/** The provider an agent names with a model: the CLI puts it before the account and the context, others may give only a namespaced id. */
export function ownerOf({ description, value }: Choice) {
  const owner = description.split(" · ")[0]!.trim();
  if (/^[\w.-]+$/u.test(owner)) return owner;
  return value.includes("/") ? value.slice(0, value.indexOf("/")) : null;
}

const FAMILIES = [
  ["claude", "anthropic"],
  ["gpt", "openai"],
  ["codex", "openai"],
  ["gemini", "google"],
  ["grok", "xai"],
  ["deepseek", "deepseek"],
  ["qwen", "qwen"],
  ["kimi", "kimi"],
  ["mistral", "mistral"],
  ["devstral", "mistral"],
  ["codestral", "mistral"],
] as const;

/** Who made a model, by its name. */
export function makerOf({ value, name }: Choice) {
  const words = `${value} ${name}`.toLowerCase();
  return FAMILIES.find(([family]) => words.includes(family))?.[1];
}

/** Whose model a choice is: as the agent says, else by the model's name. */
export const modelProvider = (choice: Choice) => ownerOf(choice) ?? makerOf(choice) ?? "Models";

// Agents give the levels of effort and the modes as they are in their settings.
const LABELS: Record<string, string> = {
  off: msg("Off"),
  none: msg("None"),
  minimal: msg("Minimal"),
  low: msg("Low"),
  medium: msg("Medium"),
  high: msg("High"),
  xhigh: msg("Extra High"),
  max: msg("Max"),
  ultra: msg("Ultra"),
  persistent: msg("Persistent"),
  ask: msg("Ask"),
  "accept edits": msg("Accept edits"),
  auto: msg("Auto"),
  plan: msg("Plan"),
  "full access": msg("Full access"),
};

export function choiceLabel({ name, value }: Pick<Choice, "name" | "value">) {
  const own = name || value;
  return translate(Object.hasOwn(LABELS, own) ? LABELS[own]! : own);
}

// Agent's modes and Claude's names for the same ones.
const MODE_ICONS: Record<string, IconName> = {
  ask: "mode-supervised",
  default: "mode-supervised",
  "accept-edits": "mode-accept-edits",
  acceptEdits: "mode-accept-edits",
  "full-access": "mode-full-access",
  bypassPermissions: "mode-full-access",
  plan: "mode-plan",
};
export const modeIcon = (mode: string): IconName => MODE_ICONS[mode] ?? "mode-auto";

/** How many of the five bars stand for `value`; null for one the picker does not offer. */
export function effortLevel(choices: readonly Choice[], value: string) {
  const off = /^(off|none|disabled)$/iu;
  const at = choices.findIndex((choice) => choice.value === value);
  if (at < 0) return null;
  if (off.test(value)) return 0;
  const first = off.test(choices[0]!.value) ? 1 : 0;
  return Math.min(5, Math.max(1, Math.round(((at + 1 - first) * 5) / Math.max(1, choices.length - first))));
}

/** How the options of an agent go into the pickers: the speed under the models, what else it has under the reasoning. */
export function sortedOptions(config: readonly ConfigOption[]) {
  const find = (category: string) => config.find((option) => option.category === category);
  const model = find("model");
  const effort = find("thought_level");
  const mode = find("mode");
  const speed = model && config.find((option) => option.category === "speed" || option.id === "serviceTier");
  const others = config.filter((option) => ![model, effort, mode, speed].includes(option));
  return { model, effort, mode, speed, others };
}

/** The place a model takes on Move up or Move down; null at the end of its half, the favorites or the rest. */
export function neighbour(rows: readonly Choice[], starred: ReadonlySet<string>, value: string, step: 1 | -1) {
  const at = rows.findIndex((row) => row.value === value);
  const other = rows[at + step];
  return at >= 0 && other && starred.has(other.value) === starred.has(value) ? at + step : null;
}

/** The names more than one row has. */
export function twinNames(rows: readonly Choice[]) {
  const names = rows.map(choiceLabel);
  return new Set(names.filter((name, at) => names.indexOf(name) !== at));
}
