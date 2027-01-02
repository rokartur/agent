import type { ProjectThreadDefaults, ProviderRouting } from "./bindings";
import type { Choice } from "./composer-models";

type Catalog = Pick<ProviderRouting, "models" | "model_names">;

const LEVELS = ["off", "minimal", "low", "medium", "high", "xhigh", "max", "ultra", "persistent"];

/** The level a model runs at when `asked` is more than it has, as the CLI picks it. */
export const inEffect = (levels: readonly string[], asked: string) =>
  levels.findLast((level) => LEVELS.indexOf(level) <= LEVELS.indexOf(asked)) ?? levels[0] ?? asked;

/** What a new thread starts with: `own` of its project over this device's. `inherited` is the level without `own`'s. */
export function startsWith(
  device: Pick<ProviderRouting, "model" | "default_model" | "thinking" | "default_thinking" | "efforts" | "built_in">,
  own: ProjectThreadDefaults | undefined,
) {
  const levels = own?.model ? own.efforts : device.efforts;
  const ofDevice = device.default_thinking || device.thinking;
  return {
    model: own?.model || device.default_model || device.model,
    levels,
    thinking: inEffect(levels, own?.thinking || ofDevice),
    inherited: inEffect(levels, own ? ofDevice : device.built_in[1]),
  };
}

/** The catalog as the choices of the model list, with `current` in it; without the models of `besides`' provider. */
export function modelChoices({ models, model_names }: Catalog, current: string, besides?: string): Choice[] {
  const split = (key: string) => [key.slice(0, key.indexOf("/")), key.slice(key.indexOf("/") + 1)] as const;
  const known = models.map(split);
  const left = besides === undefined ? undefined : known.find(([, id]) => id === besides)?.[0];
  const choices = new Map<string, Choice>();
  for (const [provider, id] of known)
    if (provider !== left) choices.set(id, { value: id, name: model_names[id] ?? id, description: provider });
  if (current && !choices.has(current)) choices.set(current, { value: current, name: current, description: "" });
  return [...choices.values()];
}
