// What the Voice page of Settings shows, worked out from the app's answer: the CLI's `/voice settings` as choices and
// rows. No DOM and no IPC here, so every line runs in a test.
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

/** The languages to choose from: the CLI's, and the one in settings.json when it is another whisper code. */
export function languageChoices(current: string, model = ""): Choice[] {
  const listed = VOICE_LANGUAGES.map((language) => ({ ...language }));
  if (current && !listed.some((language) => language.value === current))
    listed.push({ value: current, label: current });
  if (!englishOnly(model)) return listed;
  return listed.map((item) => (item.value === "auto" || item.value === "en" ? item : { ...item, disabled: true }));
}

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

/** whisper.cpp writes English on these models whatever was said. */
export const englishOnly = (name: string) => name.includes(".en");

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

/** A model as its row: what it says and what can be done with it. The model in use is never deleted, as in the CLI. */
export function modelRow(model: VoiceModel, chosen: string): ModelRow {
  const inUse = model.name === chosen;
  const progress = `${percent(model)}% · ${Math.floor(model.received / 1_000_000)} of ${modelSize(model.bytes)}`;
  switch (model.state) {
    case "installed":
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

/** The rows the page lists, in the CLI's order: the models whose name has every word of `query`. */
export function modelRows(status: Pick<VoiceStatus, "models" | "model">, query: string, filter = "auto"): ModelRow[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return status.models
    .filter((model) => filter === "auto" || filter === "en" || !englishOnly(model.name))
    .filter((model) => words.every((word) => model.name.toLowerCase().includes(word)))
    .map((model) => modelRow(model, status.model));
}

/** The CLI's warning for an English-only model with another language chosen. */
export function languageNote(status: Pick<VoiceStatus, "model" | "language">) {
  if (!englishOnly(status.model) || status.language === "en" || status.language === "auto") return null;
  return `${status.model} hears English only, so Voice language ${status.language} does not apply.`;
}

/** What a button of a model's row says, and its name for a screen reader, which carries the model. */
export function actionLabel(action: ModelAction, confirming: boolean) {
  if (action === "delete") return confirming ? "Delete for good?" : "Delete";
  return { use: "Use", download: "Download", resume: "Resume", cancel: "Cancel" }[action];
}

/** T3 Code's read-aloud speeds as a list's choices. */
export const SPEED_CHOICES: Choice[] = READ_ALOUD_SPEEDS.map((rate) => ({ value: String(rate), label: `${rate}×` }));
