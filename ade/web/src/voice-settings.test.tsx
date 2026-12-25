// The Voice page of Settings: what it works out of the app's answer, and the page rendered to a string for the labels
// a screen reader and the e2e suite find. The status here is made up; no command is called.
import type { ComponentProps } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import type { VoiceEngine, VoiceModel, VoiceStatus } from "./media-ipc";
import {
  SPEED_CHOICES,
  VOICE_LANGUAGES,
  actionLabel,
  engineChoices,
  engineLine,
  filterChoices,
  hears,
  languageChoices,
  languageNote,
  meter,
  modelLanguages,
  modelRow,
  modelRows,
  modelSize,
  percent,
} from "./voice-settings-model";
import { VoiceSettingsView, type VoiceSettingsActions } from "./voice-settings.tsx";

const model = (name: string, change: Partial<VoiceModel> = {}): VoiceModel => ({
  name,
  bytes: 574_041_195,
  speed: 3,
  accuracy: 4,
  known: true,
  state: "missing",
  received: 0,
  problem: null,
  languages: name.includes(".en") ? ["en"] : [],
  detects: !name.includes(".en"),
  translates: !name.includes(".en") && !name.includes("turbo"),
  license: "MIT",
  ...change,
});

/** Two of the models this app runs itself: one tells the language, the other translates and does not. */
const PARAKEET = model("parakeet-tdt-0.6b-v3", { languages: ["en", "de", "sv", "pl"], translates: false });
const CANARY = model("canary-180m-flash", { languages: ["en", "de", "es", "fr"], detects: false, translates: true });
const MOONSHINE = model("moonshine-tiny", { languages: ["en"], detects: false, translates: false });

const STOPPED = "The download of base stopped: (18) transfer closed. Download it again to go on from where it stopped.";

const STATUS: VoiceStatus = {
  engines: [
    { id: "apple", kind: "local", label: "On-device (Apple)", available: true, live: true, reason: null },
    {
      id: "whisper",
      kind: "local",
      label: "Whisper (local model)",
      available: false,
      live: false,
      reason: "Transcription needs whisper-server. Install it: brew install whisper-cpp",
    },
  ],
  engine: "apple",
  recorder: null,
  model: "large-v3-turbo-q5_0",
  cli_model: "large-v3-turbo-q5_0",
  language: "pl",
  models: [
    model("large-v3-turbo-q5_0", { state: "installed" }),
    model("large-v3", { bytes: 3_095_033_483, speed: 1, accuracy: 5 }),
    model("small.en", { bytes: 487_614_201, speed: 4, accuracy: 3, state: "installed" }),
    model("base", {
      bytes: 147_951_465,
      speed: 5,
      accuracy: 2,
      state: "partial",
      received: 73_000_000,
      problem: STOPPED,
    }),
    model("tiny", { bytes: 77_691_713, speed: 5, accuracy: 1, state: "downloading", received: 31_000_000 }),
    model("my-own", { bytes: 1_234_567, speed: 0, accuracy: 0, known: false, state: "installed", license: "" }),
  ],
};

describe("the choices of the Voice page (SET-14, SET-15)", () => {
  test("the languages are the CLI's, with the one in settings.json when it is another code", () => {
    expect(VOICE_LANGUAGES.map((language) => language.value)).toEqual([
      "auto",
      "en",
      "pl",
      "de",
      "es",
      "fr",
      "it",
      "pt",
      "uk",
      "ru",
      "ja",
      "zh",
    ]);
    expect(languageChoices("pl")).toHaveLength(12);
    expect(
      languageChoices("pt-BR", { languages: ["en"] })
        .filter((x) => !x.disabled)
        .map((x) => x.value),
    ).toEqual(["auto", "en"]);
    expect(languageChoices("pl")[2]).toEqual({ value: "pl", label: "Polish" });
    expect(languageChoices("")).toHaveLength(12);
    expect(languageChoices("pt-BR").at(-1)).toEqual({ value: "pt-BR", label: "pt-BR" });
    // The list handed out is a copy: a caller that changes it does not change the next one.
    languageChoices("pl").pop();
    expect(languageChoices("pl")).toHaveLength(12);
    expect(
      languageChoices("pt-BR", { languages: ["en"] })
        .filter((x) => !x.disabled)
        .map((x) => x.value),
    ).toEqual(["auto", "en"]);
  });

  test("the languages of the model in use join the CLI's, and one it does not hear cannot be chosen", () => {
    const choices = languageChoices("pt-BR", PARAKEET);
    expect(choices.filter((x) => !x.disabled).map((x) => x.label)).toEqual([
      "Detect automatically",
      "English",
      "Polish",
      "German",
      "Swedish",
    ]);
    // The one in settings.json stays in the list, though not to be chosen again.
    expect(choices.at(-1)).toEqual({ value: "pt-BR", label: "pt-BR", disabled: true });
    expect([
      hears(PARAKEET, "de-AT"),
      hears(PARAKEET, "ja"),
      hears(PARAKEET, "auto"),
      hears(model("tiny"), "sw"),
    ]).toEqual([true, false, true, true]);
  });

  test("the engines start with the app's own pick and keep the ones that cannot run, marked", () => {
    expect(engineChoices(STATUS, "auto")).toEqual([
      { value: "auto", label: "Automatic (On-device (Apple))" },
      { value: "apple", label: "On-device (Apple)" },
      { value: "whisper", label: "Whisper (local model) (not available)" },
    ]);
    expect(engineChoices({ engines: [], engine: null }, "auto")).toEqual([{ value: "auto", label: "Automatic" }]);
    expect(engineChoices(STATUS, "cloud").at(-1)).toEqual({ value: "cloud", label: "cloud (not on this device)" });
    expect(engineChoices(STATUS, "whisper")).toHaveLength(3);
    const away: VoiceEngine[] = [
      { id: "environment:up", kind: "environment", label: "Studio", available: true, live: false, reason: null },
      { id: "xai", kind: "cloud", label: "Grok", available: false, live: false, reason: "Add your xAI API key." },
    ];
    // Named with this device's own: chosen by the user alone, never by "Automatic".
    expect(engineChoices({ engines: away, engine: null }, "environment:gone")).toEqual([
      { value: "auto", label: "Automatic" },
      { value: "environment:up", label: "Studio" },
      { value: "xai", label: "Grok (not set up)" },
      { value: "environment:gone", label: "Environment no longer linked" },
    ]);
  });

  test("an engine's line says how it hears, or why it cannot", () => {
    expect(engineLine({ available: true, live: true, reason: null })).toBe("Ready. Shows the words while you speak.");
    expect(engineLine({ available: true, live: false, reason: null })).toBe(
      "Ready. Writes the words when the recording ends.",
    );
    expect(engineLine({ available: false, live: false, reason: " Recording needs ffmpeg. " })).toBe(
      "Recording needs ffmpeg.",
    );
    expect(engineLine({ available: false, live: true, reason: null })).toBe("Not available on this device.");
  });

  test("the read-aloud speeds are T3 Code's four", () => {
    expect(SPEED_CHOICES).toEqual([
      { value: "0.75", label: "0.75×" },
      { value: "1", label: "1×" },
      { value: "1.25", label: "1.25×" },
      { value: "1.5", label: "1.5×" },
    ]);
  });
});

describe("the whisper models of the Voice page (CMD-20, SET-15)", () => {
  test("a size reads as in the CLI", () => {
    expect(modelSize(574_041_195)).toBe("574 MB");
    expect(modelSize(999_999_999)).toBe("999 MB");
    expect(modelSize(1_000_000_000)).toBe("1.0 GB");
    expect(modelSize(3_095_033_483)).toBe("3.1 GB");
    expect(modelSize(0)).toBe("");
    expect(modelSize(Number.NaN)).toBe("");
  });

  test("a mark is five dots", () => {
    expect(meter(3)).toBe("●●●○○");
    expect(meter(0)).toBe("○○○○○");
    expect(meter(9)).toBe("●●●●●");
    expect(meter(Number.NaN)).toBe("○○○○○");
  });

  test("the percent on disk never reads 100 before the app says the model is whole", () => {
    expect(percent({ bytes: 200, received: 50 })).toBe(25);
    expect(percent({ bytes: 200, received: 199 })).toBe(99);
    expect(percent({ bytes: 200, received: 200 })).toBe(99);
    expect(percent({ bytes: 200, received: 900 })).toBe(99);
    expect(percent({ bytes: 0, received: 5 })).toBe(0);
    expect(percent({ bytes: 200, received: -1 })).toBe(0);
  });

  test("a row says its state and offers what can be done with it", () => {
    const rows = Object.fromEntries(modelRows(STATUS, "").map((row) => [row.model.name, row]));
    expect(rows["large-v3-turbo-q5_0"]).toMatchObject({ inUse: true, status: "In use", actions: [] });
    expect(rows["large-v3"]).toMatchObject({ inUse: false, status: "", actions: ["download"] });
    expect(rows["small.en"]).toMatchObject({ status: "Installed", actions: ["use", "delete"] });
    expect(rows.base).toMatchObject({ status: "Paused at 49% · 73 of 147 MB", actions: ["resume", "delete"] });
    expect(rows.tiny).toMatchObject({ status: "Downloading 39% · 31 of 77 MB", actions: ["cancel"] });
    expect(rows["my-own"]).toMatchObject({ status: "Installed", actions: ["use", "delete"] });
  });

  test("the model in use is never offered for deleting, and one that is not here says so", () => {
    expect(modelRow(model("base", { state: "partial", received: 5 }), "base").actions).toEqual(["resume"]);
    expect(modelRow(model("base"), "base")).toMatchObject({
      inUse: true,
      status: "In use, but not on this device",
      actions: ["download"],
    });
    // A name from settings.json the list does not know cannot be fetched.
    expect(modelRow(model("distil", { known: false, bytes: 0, speed: 0, accuracy: 0 }), "distil")).toMatchObject({
      status: "In use, but not on this device",
      actions: [],
    });
  });

  test("the search keeps the models whose name has every word, in the CLI's order", () => {
    const names = (query: string) => modelRows(STATUS, query).map((row) => row.model.name);
    expect(names("")).toEqual(STATUS.models.map((entry) => entry.name));
    expect(names("  LARGE   q5 ")).toEqual(["large-v3-turbo-q5_0"]);
    expect(names("large")).toEqual(["large-v3-turbo-q5_0", "large-v3"]);
    expect(names(".en")).toEqual(["small.en"]);
    expect(modelRows(STATUS, ".en", "pl")).toEqual([]);
    expect(modelRows(STATUS, ".en", "en")).toHaveLength(1);
    expect(modelRows(STATUS, "tiny", "pl")).toHaveLength(1);
    expect(names("zzz")).toEqual([]);
  });

  test("a language leaves the models that hear it (VOX-03)", () => {
    const status = { ...STATUS, models: [model("tiny"), model("tiny.en"), PARAKEET, CANARY, MOONSHINE] };
    const names = (filter: string) => modelRows(status, "", filter).map((row) => row.model.name);
    expect(names("auto")).toHaveLength(5);
    expect(names("en")).toHaveLength(5);
    expect(names("pl")).toEqual(["tiny", "parakeet-tdt-0.6b-v3"]);
    expect(names("sv")).toEqual(["tiny", "parakeet-tdt-0.6b-v3"]);
    expect(names("fr")).toEqual(["tiny", "canary-180m-flash"]);
    // Every language a model names can be asked for, and automatic detection is none.
    const filters = filterChoices(status.models);
    expect(filters.slice(0, 2)).toEqual([
      { value: "en", label: "English" },
      { value: "pl", label: "Polish" },
    ]);
    expect(filters.at(-1)).toEqual({ value: "sv", label: "Swedish" });
  });

  test("a model tells its languages in a few words", () => {
    expect(modelLanguages(model("tiny"))).toBeNull();
    expect(modelLanguages(MOONSHINE)).toEqual({ short: ["English only", { count: 1 }], all: "English" });
    expect(modelLanguages(model("german", { languages: ["de"] }))?.short[0]).toBe("German");
    expect(modelLanguages(PARAKEET)).toEqual({
      short: ["{count} languages", { count: 4 }],
      all: "English, German, Swedish, Polish",
    });
  });

  test("the model of /voice in the CLI is not offered for deleting while the app uses another (VOX-03)", () => {
    const status = {
      ...STATUS,
      model: "moonshine-tiny",
      models: [...STATUS.models, { ...MOONSHINE, state: "installed" as const }],
    };
    const rows = Object.fromEntries(modelRows(status, "").map((row) => [row.model.name, row]));
    expect(rows["large-v3-turbo-q5_0"]).toMatchObject({
      inUse: false,
      status: "Installed, used by /voice in Agent CLI",
      actions: ["use"],
    });
    expect(rows["moonshine-tiny"]).toMatchObject({ inUse: true, status: "In use", actions: [] });
  });

  test("a model that does not hear the language chosen says what it does instead", () => {
    const note = (about: VoiceModel, language: string) =>
      languageNote(about, language)?.[0].replace("{model}", about.name).replace("{language}", language) ?? null;
    expect(note(model("small.en"), "pl")).toBe("small.en hears English only, so Voice language pl does not apply.");
    expect(note(model("small.en"), "en")).toBeNull();
    expect(note(model("small.en"), "auto")).toBeNull();
    expect(note(model("small"), "pl")).toBeNull();
    expect(note(MOONSHINE, "pl")).toContain("hears English only");
    expect([note(PARAKEET, "pl"), note(PARAKEET, "auto")]).toEqual([null, null]);
    expect(note(PARAKEET, "ja")).toBe(
      "parakeet-tdt-0.6b-v3 does not hear Voice language ja, so it detects the language.",
    );
    expect(note(CANARY, "de")).toBeNull();
    expect(note(CANARY, "pl")).toBe("canary-180m-flash does not hear Voice language pl, so it listens for English.");
    expect(note(CANARY, "auto")).toBe("canary-180m-flash cannot detect the language, so it listens for English.");
  });

  test("deleting asks twice", () => {
    expect(actionLabel("delete", false)).toBe("Delete");
    expect(actionLabel("delete", true)).toBe("Delete for good?");
    expect(actionLabel("use", true)).toBe("Use");
    expect((["download", "resume", "cancel"] as const).map((action) => actionLabel(action, false))).toEqual([
      "Download",
      "Resume",
      "Cancel",
    ]);
  });
});

describe("the Voice page as it renders (CMD-20, SET-14, SET-15)", () => {
  const actions: VoiceSettingsActions = {
    engine: () => {},
    shortcut: () => {},
    look: () => {},
    runtime: () => {},
    importing: false,
    importModel: () => {},
    unload: () => {},
    rawAudio: () => {},
    translate: () => {},
    language: () => {},
    model: () => {},
    rate: () => {},
    skipCode: () => {},
    privacy: () => {},
  };
  const page = (change: Partial<ComponentProps<typeof VoiceSettingsView>> = {}) =>
    renderToStaticMarkup(
      <VoiceSettingsView
        status={STATUS}
        prefs={{
          speechAcceleration: "auto",
          speechModelUnloadTimeout: "min_15",
          speechStreaming: true,
          rawAudio: false,
          speechTranslateToEnglish: false,
          voiceShortcutMode: "auto",
          voiceLook: "characters",
          voiceEngine: "auto",
          readAloudRate: 1.25,
          skipCodeBlocks: true,
        }}
        problem=""
        privacy
        actions={actions}
        {...change}
      />,
    );
  const text = (markup: string) => markup.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ");
  /** The names of the buttons of the model rows, in the order they are read. */
  const modelButtons = (markup: string) =>
    [...markup.matchAll(/aria-label="((?:Use|Download|Resume|Cancel|Delete)[^"]*)"/g)].map((found) => found[1]);

  test("it has the four parts with their choices as they stand", () => {
    const html = page();
    const read = text(html);
    for (const heading of ["Voice input", "Advanced", "Local models", "Read aloud"]) {
      expect(html).toMatch(new RegExp(`<section (id="[a-z-]+" )?aria-label="${heading}"`));
      expect(read).toContain(heading);
    }
    for (const label of [
      "Transcribe with",
      "Dictation shortcut",
      "Recording effect",
      "Language",
      "Speed",
      "Find a model",
      "Skip code blocks",
    ]) {
      expect(read).toContain(label);
    }
    expect(read).toContain("Automatic (On-device (Apple))");
    expect(read).toContain("Polish");
    expect(read).toContain("1.25×");
    expect(read).toContain("Model in use: large-v3-turbo-q5_0");
  });

  test("each engine says that it is ready or what it needs", () => {
    const read = text(page());
    expect(read).toContain("On-device (Apple) — Ready. Shows the words while you speak.");
    expect(read).toContain(
      "Whisper (local model) — Transcription needs whisper-server. Install it: brew install whisper-cpp",
    );
    expect(read).not.toContain("Audio recordings:");
    expect(text(page({ status: { ...STATUS, recorder: "Recording needs ffmpeg." } }))).toContain(
      "Audio recordings: Recording needs ffmpeg.",
    );
  });

  test("the privacy pages are offered only where the system has them", () => {
    expect(text(page())).toContain("Open Microphone settings");
    expect(text(page())).toContain("Open Speech Recognition settings");
    expect(text(page({ privacy: false }))).not.toContain("Open Microphone settings");
  });

  test("each model is a named row with its marks, size, state and buttons", () => {
    const html = page();
    for (const entry of STATUS.models) expect(html).toContain(`<li aria-label="${entry.name}"`);
    expect(modelButtons(html)).toEqual([
      "Download large-v3",
      "Use small.en",
      "Delete small.en",
      "Resume base",
      "Delete base",
      "Cancel tiny",
      "Use my-own",
      "Delete my-own",
    ]);
    expect(html).toContain('aria-label="Speed 1 of 5, accuracy 5 of 5"');
    const read = text(html);
    expect(read).toContain("speed ●○○○○ accuracy ●●●●●");
    expect(read).toContain("3.1 GB");
    expect(read).toContain("In use");
    expect(read).toContain("Downloading 39% · 31 of 77 MB");
    expect(read).toContain("Paused at 49% · 73 of 147 MB");
    expect(read.match(/English only/g)).toHaveLength(1);
    // A model the list does not know has no marks.
    expect(html.match(/aria-label="Speed \d of 5, accuracy \d of 5"/g)).toHaveLength(STATUS.models.length - 1);
  });

  test("a model of another family has its languages and license (VOX-03)", () => {
    const models = [model("tiny.en"), PARAKEET, { ...CANARY, license: "CC BY 4.0" }];
    const html = page({ status: { ...STATUS, models, model: CANARY.name, language: "auto" } });
    expect(html).toContain('title="English, German, Spanish, French"');
    expect(text(html)).toContain("canary-180m-flash 4 languages CC BY 4.0");
    expect(html).toMatch(
      /<p role="status"[^>]*>canary-180m-flash cannot detect the language, so it listens for English/,
    );
  });

  test("a download that stopped says why in its row, and a refused change at the top", () => {
    const html = page({ problem: "small is not on this device yet. Download it first." });
    const alerts = [...html.matchAll(/<p role="alert"[^>]*>([^<]*)<\/p>/g)].map((found) => found[1]);
    expect(alerts).toEqual(["small is not on this device yet. Download it first.", STOPPED]);
    expect(page()).not.toContain("small is not on this device yet.");
  });

  test("an English-only model in use with another language shows the CLI's warning", () => {
    const status = { ...STATUS, model: "small.en", cli_model: "small.en" };
    const html = page({ status });
    expect(html).toMatch(
      /<p role="status"[^>]*>small\.en hears English only, so Voice language pl does not apply\.<\/p>/,
    );
    expect(text(html)).toContain("Model in use: small.en");
    // The model in use has no Delete; the one it replaced has it back.
    expect(modelButtons(html).slice(0, 3)).toEqual([
      "Use large-v3-turbo-q5_0",
      "Delete large-v3-turbo-q5_0",
      "Download large-v3",
    ]);
    expect(page()).not.toContain("hears English only");
  });
});
