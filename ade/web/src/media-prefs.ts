// The few choices voice input and read-aloud remember on this device. They sit in the webview's storage until the
// settings page takes them over: `loadPrefs` and `savePrefs` are the only two places that know where they are kept.
import { useSyncExternalStore } from "react";

export const unloadTimes = ["immediately", "min_2", "min_5", "min_10", "min_15", "hour_1", "never"] as const;
/** What reads aloud: nothing, the system's voices in the page, a local voice, or a cloud provider. */
export const readingEngines = ["off", "system", "local", "xai", "openrouter", "elevenlabs"] as const;
export type ReadingEngine = (typeof readingEngines)[number];
/** The model and voice chosen for one of them; without one it is the first the app lists. */
export type ReadingChoice = { model?: string; voice?: string };
export type MediaPrefs = {
  speechAcceleration: "auto" | "cpu" | "gpu:default";
  speechModelUnloadTimeout: (typeof unloadTimes)[number];
  speechStreaming: boolean;
  speechSilenceFiltering?: boolean;
  speechRemoveFillerWords?: boolean;
  speechPostProcessingModelSelection?: string;
  speechPostProcessingPrompt?: string;
  speechCorrectionWord?: string;
  voiceMicrophones?: string[];
  /** A dictation engine of `voiceStatus`, or "auto" for the app's choice. */
  voiceEngine: string;
  /** The OpenRouter model that transcribes, when it is not the default. */
  voiceOpenRouterModel?: string;
  rawAudio: boolean;
  speechTranslateToEnglish: boolean;
  voiceShortcutMode: "auto" | "hold" | "toggle";
  /** What the voice is drawn with while the composer records. */
  voiceLook: "characters" | "dots";
  /** One of T3 Code's read-aloud speeds: 0.75, 1, 1.25, 1.5. */
  readAloudRate: number;
  /** The system voice, by its URI. */
  readAloudVoice?: string;
  /** What reads aloud when it is not the system's voices. */
  readAloudEngine?: ReadingEngine;
  readAloudChoices?: Partial<Record<ReadingEngine, ReadingChoice>>;
  skipCodeBlocks: boolean;
};

export type PrefsStorage = Pick<Storage, "getItem" | "setItem">;

/** T3 Code's first choice of an OpenRouter model. */
export const DEFAULT_OPENROUTER_MODEL = "openai/whisper-large-v3-turbo";
export const PREFS_KEY = "agent.media.prefs.v1";
export const DEFAULT_PREFS: MediaPrefs = {
  speechAcceleration: "auto",
  speechModelUnloadTimeout: "min_15",
  speechStreaming: true,
  voiceMicrophones: [],
  speechTranslateToEnglish: false,
  voiceShortcutMode: "auto",
  voiceLook: "characters",
  voiceEngine: "auto",
  rawAudio: false,
  readAloudRate: 1,
  skipCodeBlocks: true,
};

const RATES = [0.75, 1, 1.25, 1.5];
const listeners = new Set<() => void>();
let cached: MediaPrefs | null = null;

function deviceStorage(): PrefsStorage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

function readingChoices(saved: unknown) {
  const choices: Partial<Record<ReadingEngine, ReadingChoice>> = {};
  if (!saved || typeof saved !== "object") return choices;
  for (const engine of readingEngines) {
    const own = (saved as Record<string, unknown>)[engine];
    if (!own || typeof own !== "object") continue;
    const text = (key: "model" | "voice") => {
      const value = (own as Record<string, unknown>)[key];
      return typeof value === "string" && value && value.length <= 160 ? { [key]: value } : {};
    };
    choices[engine] = { ...text("model"), ...text("voice") };
  }
  return choices;
}

/** The saved choices; anything missing, damaged or of the wrong type is its default. */
export function loadPrefs(storage: PrefsStorage | null = deviceStorage()): MediaPrefs {
  let saved: unknown = null;
  try {
    saved = JSON.parse(storage?.getItem(PREFS_KEY) ?? "null");
  } catch {
    saved = null;
  }
  const own = saved && typeof saved === "object" && !Array.isArray(saved) ? (saved as Record<string, unknown>) : {};
  const cleanup: Partial<MediaPrefs> = {};
  if (typeof own.speechSilenceFiltering === "boolean") cleanup.speechSilenceFiltering = own.speechSilenceFiltering;
  if (typeof own.speechRemoveFillerWords === "boolean") cleanup.speechRemoveFillerWords = own.speechRemoveFillerWords;
  if (typeof own.speechPostProcessingModelSelection === "string")
    cleanup.speechPostProcessingModelSelection = own.speechPostProcessingModelSelection.slice(0, 180);
  if (typeof own.speechPostProcessingPrompt === "string")
    cleanup.speechPostProcessingPrompt = own.speechPostProcessingPrompt.slice(0, 2048);
  if (typeof own.speechCorrectionWord === "string")
    cleanup.speechCorrectionWord = own.speechCorrectionWord.slice(0, 64);
  return {
    ...cleanup,
    ...(typeof own.voiceOpenRouterModel === "string" &&
    own.voiceOpenRouterModel &&
    own.voiceOpenRouterModel.length <= 160
      ? { voiceOpenRouterModel: own.voiceOpenRouterModel }
      : {}),
    ...(typeof own.readAloudVoice === "string" && own.readAloudVoice && own.readAloudVoice.length <= 2048
      ? { readAloudVoice: own.readAloudVoice }
      : {}),
    ...(readingEngines.some((engine) => engine === own.readAloudEngine)
      ? { readAloudEngine: own.readAloudEngine as ReadingEngine }
      : {}),
    ...(own.readAloudChoices ? { readAloudChoices: readingChoices(own.readAloudChoices) } : {}),
    speechAcceleration:
      own.speechAcceleration === "cpu" || own.speechAcceleration === "gpu:default" ? own.speechAcceleration : "auto",
    speechModelUnloadTimeout: unloadTimes.find((t) => t === own.speechModelUnloadTimeout) ?? "min_15",
    speechStreaming: own.speechStreaming !== false,
    voiceMicrophones: Array.isArray(own.voiceMicrophones)
      ? [
          ...new Set(
            own.voiceMicrophones.filter((x): x is string => typeof x === "string" && x.length > 0 && x.length <= 512),
          ),
        ].slice(0, 128)
      : [],
    voiceShortcutMode:
      own.voiceShortcutMode === "hold" || own.voiceShortcutMode === "toggle" ? own.voiceShortcutMode : "auto",
    voiceLook: own.voiceLook === "dots" ? "dots" : "characters",
    speechTranslateToEnglish: own.speechTranslateToEnglish === true,
    rawAudio: own.rawAudio === true,
    voiceEngine: typeof own.voiceEngine === "string" && own.voiceEngine ? own.voiceEngine : DEFAULT_PREFS.voiceEngine,
    readAloudRate:
      typeof own.readAloudRate === "number" && RATES.includes(own.readAloudRate)
        ? own.readAloudRate
        : DEFAULT_PREFS.readAloudRate,
    skipCodeBlocks: typeof own.skipCodeBlocks === "boolean" ? own.skipCodeBlocks : DEFAULT_PREFS.skipCodeBlocks,
  };
}

/** Saves a change and returns all choices as they now stand, also when the storage refuses the write. */
export function savePrefs(change: Partial<MediaPrefs>, storage: PrefsStorage | null = deviceStorage()): MediaPrefs {
  const next = { ...loadPrefs(storage), ...change };
  try {
    storage?.setItem(PREFS_KEY, JSON.stringify(next));
  } catch {
    // A full or forbidden storage keeps the choice for this page only.
  }
  cached = next;
  for (const listener of listeners) listener();
  return next;
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};
const snapshot = () => (cached ??= loadPrefs());

/** The choices, re-rendered when one changes. */
export function useMediaPrefs() {
  return useSyncExternalStore(subscribe, snapshot, snapshot);
}
