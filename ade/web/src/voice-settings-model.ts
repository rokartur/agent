// What the Voice page of Settings shows, worked out from the app's answer: the CLI's `/voice settings` as choices and
// rows. No DOM and no IPC here, so every line runs in a test.
import { msg } from "./internationalization";
import type { VoiceEngine, VoiceModel, VoiceStatus } from "./media-ipc";
import { READ_ALOUD_SPEEDS } from "./read-aloud";

export type Choice = { value: string; label: string; disabled?: boolean };

/** The CLI's `VOICE_LANGUAGES`, in its order, with the names a list shows. */
export const VOICE_LANGUAGES: readonly Choice[] = [
  { value: "auto", label: "Detect automatically" },
  { value: "en", label: "English" },
  { value: "pl", label: "Polish" },
  { value: "de", label: "German" },
  { value: "es", label: "Spanish" },
  { value: "fr", label: "French" },
  { value: "it", label: "Italian" },
  { value: "pt", label: "Portuguese" },
  { value: "uk", label: "Ukrainian" },
  { value: "ru", label: "Russian" },
  { value: "ja", label: "Japanese" },
  { value: "zh", label: "Chinese" },
];

type Hearing = Pick<VoiceModel, "languages">;

/** Whether a model hears a language; `auto` is one every model takes. */
export const hears = (model: Hearing, code: string) =>
  code === "auto" || model.languages.length === 0 || model.languages.includes(code.split("-")[0]!);

const names = new Intl.DisplayNames(["en"], { type: "language" });

/** The CLI's languages, then the others `models` hear, by name. */
function languagesOf(models: Hearing[]): Choice[] {
  const others = new Set(models.flatMap((model) => model.languages));
  for (const { value } of VOICE_LANGUAGES) others.delete(value);
  const named = [...others].map((value) => ({ value, label: names.of(value) ?? value }));
  return [
    ...VOICE_LANGUAGES.map((language) => ({ ...language })),
    ...named.sort((one, other) => one.label.localeCompare(other.label, "en")),
  ];
}

/** The languages to choose from: the CLI's, the others the model in use hears, and the one in settings.json when it is
 * neither. One the model does not hear cannot be chosen. */
export function languageChoices(current: string, model: Hearing = { languages: [] }): Choice[] {
  const listed = languagesOf([model]);
  if (current && !listed.some((language) => language.value === current))
    listed.push({ value: current, label: current });
  return listed.map((item) => (hears(model, item.value) ? item : { ...item, disabled: true }));
}

/** The languages the list of models can be cut down to: each that a model names. */
export const filterChoices = (models: Hearing[]): Choice[] => languagesOf(models).slice(1);

/** The engines to choose from: the app's own choice first, named by what it would pick now. An engine that cannot
 * run stays in the list, marked, so choosing it says why. */
export function engineChoices(status: Pick<VoiceStatus, "engines" | "engine">, chosen: string): Choice[] {
  const pick = status.engines.find((engine) => engine.id === status.engine);
  const choices = [
    { value: "auto", label: pick ? `Automatic (${pick.label})` : "Automatic" },
    ...status.engines.map((engine) => ({
      value: engine.id,
      label: engine.available
        ? engine.label
        : `${engine.label} (${engine.kind === "cloud" ? "not set up" : "not available"})`,
    })),
  ];
  // One chosen in another build of the app stays visible: it is why voice input does not start here.
  if (choices.some((choice) => choice.value === chosen)) return choices;
  const label = chosen.startsWith("environment:") ? "Environment no longer linked" : `${chosen} (not on this device)`;
  return [...choices, { value: chosen, label }];
}

/** One line per engine: that it is ready and how it hears, or why it cannot run. */
export function engineLine(engine: Pick<VoiceEngine, "available" | "live" | "reason">) {
  if (!engine.available) return engine.reason?.trim() || "Not available on this device.";
  return engine.live ? "Ready. Shows the words while you speak." : "Ready. Writes the words when the recording ends.";
}

/** `574 MB`, `3.1 GB`: the CLI's own rounding. Nothing for a size that is not known. */
export function modelSize(bytes: number) {
  if (!(bytes > 0)) return "";
  return bytes < 1_000_000_000 ? `${Math.floor(bytes / 1_000_000)} MB` : `${(bytes / 1e9).toFixed(1)} GB`;
}

/** The CLI's five dots for a mark of 1 to 5. */
export function meter(mark: number) {
  const filled = Math.min(5, Math.max(0, Math.round(Number.isFinite(mark) ? mark : 0)));
  return "●".repeat(filled) + "○".repeat(5 - filled);
}

/** The languages of a model in a few words, and all of them; nothing for one that hears every language of whisper. */
export function modelLanguages({ languages }: Hearing): { short: [string, { count: number }]; all: string } | null {
  if (languages.length === 0) return null;
  const all = languages.map((code) => names.of(code) ?? code).join(", ");
  const some = languages.length === 1 ? all : msg("{count} languages");
  const short = languages.join() === "en" ? msg("English only") : some;
  return { short: [short, { count: languages.length }], all };
}

/** How much of a model is on disk, in percent; never 100 before the app says it is whole. */
export function percent(model: Pick<VoiceModel, "bytes" | "received">) {
  if (!(model.bytes > 0)) return 0;
  return Math.min(99, Math.max(0, Math.floor((model.received * 100) / model.bytes)));
}

export type ModelAction = "use" | "download" | "resume" | "cancel" | "delete";

export type ModelRow = {
  model: VoiceModel;
  inUse: boolean;
  /** What the row says of its state; empty for a model that is simply not here. */
  status: string;
  actions: ModelAction[];
};

/** A model as its row: what it says and what can be done with it. The model in use is never deleted, as in the CLI, and
 * neither is the one of `/voice` there. */
export function modelRow(model: VoiceModel, chosen: string, cli = chosen): ModelRow {
  const inUse = model.name === chosen;
  const progress = `${percent(model)}% · ${Math.floor(model.received / 1_000_000)} of ${modelSize(model.bytes)}`;
  switch (model.state) {
    case "installed":
      if (!inUse && model.name === cli)
        return { model, inUse, status: msg("Installed, used by /voice in Agent CLI"), actions: ["use"] };
      return { model, inUse, status: inUse ? "In use" : "Installed", actions: inUse ? [] : ["use", "delete"] };
    case "downloading":
      return { model, inUse, status: `Downloading ${progress}`, actions: ["cancel"] };
    case "partial":
      return { model, inUse, status: `Paused at ${progress}`, actions: inUse ? ["resume"] : ["resume", "delete"] };
    case "missing":
      return {
        model,
        inUse,
        status: inUse ? "In use, but not on this device" : "",
        actions: model.known ? ["download"] : [],
      };
  }
}

/** The rows the page lists, in the app's order: the models that hear the language `filter` and whose name has every
 * word of `query`. */
export function modelRows(
  status: Pick<VoiceStatus, "models" | "model" | "cli_model">,
  query: string,
  filter = "auto",
): ModelRow[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return status.models
    .filter((model) => hears(model, filter))
    .filter((model) => words.every((word) => model.name.toLowerCase().includes(word)))
    .map((model) => modelRow(model, status.model, status.cli_model));
}

/** What a model does when it does not hear the language chosen, with the CLI's warning for an English-only one: a
 * message and its values. */
export function languageNote(
  model: Pick<VoiceModel, "name" | "languages" | "detects">,
  language: string,
): [string, { model: string; language: string }] | null {
  const about = { model: model.name, language };
  if (model.languages.length === 1) {
    if (language === "auto" || hears(model, language)) return null;
    return [msg("{model} hears English only, so Voice language {language} does not apply."), about];
  }
  if (language === "auto")
    return model.detects ? null : [msg("{model} cannot detect the language, so it listens for English."), about];
  if (hears(model, language)) return null;
  return [
    model.detects
      ? msg("{model} does not hear Voice language {language}, so it detects the language.")
      : msg("{model} does not hear Voice language {language}, so it listens for English."),
    about,
  ];
}

/** What a button of a model's row says, and its name for a screen reader, which carries the model. */
export function actionLabel(action: ModelAction, confirming: boolean) {
  if (action === "delete") return confirming ? "Delete for good?" : "Delete";
  return { use: "Use", download: "Download", resume: "Resume", cancel: "Cancel" }[action];
}

/** T3 Code's read-aloud speeds as a list's choices. */
export const SPEED_CHOICES: Choice[] = READ_ALOUD_SPEEDS.map((rate) => ({ value: String(rate), label: `${rate}×` }));
