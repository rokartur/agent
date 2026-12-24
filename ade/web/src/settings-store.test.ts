import { describe, expect, test } from "vitest";
import {
  changedDevicePreferences,
  createDevicePreferencesStore,
  DEFAULT_DEVICE_PREFERENCES,
  DEVICE_PREFERENCES_KEY,
  parseDevicePreferences,
  RESPONSE_STREAMING_MODES,
  serializeDevicePreferences,
  transcriptPreferences,
} from "./settings-store";
import { TRANSCRIPT_DEFAULTS, type TranscriptSettings } from "./transcript-model";

function memory(initial: Record<string, string> = {}) {
  const values = new Map(Object.entries(initial));
  return {
    values,
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => void values.set(key, value),
    removeItem: (key: string) => void values.delete(key),
  };
}

describe("device preferences", () => {
  test("a device that never chose starts on the defaults: no language of its own, the system clock, nothing hidden", () => {
    const store = createDevicePreferencesStore(memory());
    expect(store.get()).toEqual({
      screenReaderAnnouncements: "status",
      screenReaderWindowTitle: false,
      language: null,
      threadDetails: null,
      sendShortcut: null,
      effortDisplay: "label",
      showSkillsInSlashMenu: true,
      composerRichTextEnabled: true,
      resizeImageAttachments: true,
      followUpBehavior: "steer",
      followUpOverride: false,
      timestampFormat: "locale",
      broadcastMode: false,
      threadPopoutWindowsEnabled: false,
      labsWarningAccepted: false,
      proactivePanelsEnabled: false,
      // As T3 Code: closing a terminal asks first.
      confirmQuit: "hold",
      confirmTerminalClose: true,
      diffLayout: "stacked",
      diffColorScheme: "red-green",
      diffIgnoreWhitespace: false,
      diffFilesCollapsed: false,
      usageLimitsShowUsed: false,
      adeNavigationKeys: false,
      // A thread reads as it did before this device chose: every chunk as it arrives, code wrapped, TeX as text,
      // opened at its end.
      responseStreamingMode: "live",
      wordWrap: true,
      math: false,
      openAtLastPrompt: false,
      showBots: true,
    });
  });

  test("composer choices persist, reset to the project and ignore unknown modes", () => {
    const storage = memory();
    const here = createDevicePreferencesStore(storage);
    here.set({ sendShortcut: "mod-enter-multiline", followUpBehavior: "queue" });
    const reopened = createDevicePreferencesStore(storage);
    expect(reopened.get()).toMatchObject({ sendShortcut: "mod-enter-multiline", followUpBehavior: "queue" });
    expect(changedDevicePreferences(reopened.get())).toEqual(["Send shortcut", "Follow-up behavior"]);
    reopened.reset(["sendShortcut", "followUpBehavior"]);
    expect(createDevicePreferencesStore(storage).get()).toEqual(DEFAULT_DEVICE_PREFERENCES);
    expect(parseDevicePreferences('{"sendShortcut":"bad","followUpBehavior":true}').preferences).toEqual(
      DEFAULT_DEVICE_PREFERENCES,
    );
  });

  test("explicit steer overrides the host until reset and legacy queue remains explicit", () => {
    const storage = memory();
    const store = createDevicePreferencesStore(storage);
    store.set({ followUpBehavior: "steer" });
    expect(createDevicePreferencesStore(storage).get().followUpOverride).toBe(true);
    expect(changedDevicePreferences(store.get())).toEqual(["Follow-up behavior"]);
    store.reset(["followUpBehavior"]);
    expect(createDevicePreferencesStore(storage).get().followUpOverride).toBe(false);
    expect(parseDevicePreferences('{"followUpBehavior":"queue"}').preferences.followUpOverride).toBe(true);
  });

  test("the quit shortcut falls back to hold for unknown settings", () => {
    const read = (confirmQuit: unknown) =>
      parseDevicePreferences(JSON.stringify({ confirmQuit })).preferences.confirmQuit;
    for (const mode of ["direct", "double-click", "hold"]) expect(read(mode)).toBe(mode);
    for (const invalid of ["quit", null, 0, true, ["direct"]]) expect(read(invalid)).toBe("hold");
  });

  test("a reply streams in one of three modes, T3 Code's two and ADE's own; anything else reads as the default", () => {
    // In the order the row lists them.
    expect(RESPONSE_STREAMING_MODES).toEqual(["turn", "paragraph", "live"]);
    const read = (value: unknown) =>
      parseDevicePreferences(JSON.stringify({ responseStreamingMode: value })).preferences.responseStreamingMode;
    for (const mode of RESPONSE_STREAMING_MODES) expect(read(mode)).toBe(mode);
    for (const value of ["token", "Turn", "", 1, null, true, ["turn"]])
      expect(read(value), JSON.stringify(value)).toBe("live");
  });

  test("bots show unless this device hid them; the switch they had in Labs, off by default, hides nothing", () => {
    const read = (stored: Record<string, unknown>) => parseDevicePreferences(JSON.stringify(stored)).preferences;
    expect(read({ bots: false }).showBots).toBe(true);
    expect(read({ bots: true }).showBots).toBe(true);
    expect(read({ showBots: false }).showBots).toBe(false);
  });

  test("code wraps unless this device turned that off; math and opening at the last message are on once chosen", () => {
    const read = (stored: Record<string, unknown>) => parseDevicePreferences(JSON.stringify(stored)).preferences;
    expect(read({ wordWrap: false }).wordWrap).toBe(false);
    for (const value of [true, "false", 0, null])
      expect(read({ wordWrap: value }).wordWrap, JSON.stringify(value)).toBe(true);
    expect(read({ math: true }).math).toBe(true);
    expect(read({ proactivePanelsEnabled: true }).proactivePanelsEnabled).toBe(true);
    expect(read({ proactivePanelsEnabled: "true" }).proactivePanelsEnabled).toBe(false);
    expect(read({ openAtLastPrompt: true }).openAtLastPrompt).toBe(true);
    for (const value of [false, "true", 1, null, {}]) {
      expect(read({ math: value }).math, JSON.stringify(value)).toBe(false);
      expect(read({ openAtLastPrompt: value }).openAtLastPrompt, JSON.stringify(value)).toBe(false);
    }
  });

  test("how a thread reads is written at once, and a thread in another window hears it without a reload", () => {
    const storage = memory();
    const here = createDevicePreferencesStore(storage);
    const there = createDevicePreferencesStore(storage);
    let heard = 0;
    there.subscribe(() => heard++);
    here.set({ responseStreamingMode: "paragraph", wordWrap: false, math: true, openAtLastPrompt: true });
    expect(JSON.parse(storage.values.get(DEVICE_PREFERENCES_KEY)!)).toMatchObject({
      responseStreamingMode: "paragraph",
      wordWrap: false,
      math: true,
      openAtLastPrompt: true,
    });
    there.refresh();
    expect(heard).toBe(1);
    expect(transcriptPreferences(there.get())).toEqual({
      streaming: "paragraph",
      wordWrap: false,
      math: true,
      openAtLastPrompt: true,
    });
    // Choosing what is already chosen writes nothing and tells no one.
    there.set({ math: true, responseStreamingMode: "paragraph" });
    expect(heard).toBe(1);
    here.reset(["responseStreamingMode", "wordWrap", "math", "openAtLastPrompt"]);
    expect(transcriptPreferences(here.get())).toEqual(transcriptPreferences(DEFAULT_DEVICE_PREFERENCES));
    expect(createDevicePreferencesStore(storage).get()).toEqual(DEFAULT_DEVICE_PREFERENCES);
  });

  test("the transcript reads them under the names its settings have, and a device that never chose reads the transcript's own defaults", () => {
    // The annotation is the contract with transcript-model.ts: what the store hands over fits its settings as it is.
    const mapped: Pick<TranscriptSettings, "streaming" | "wordWrap" | "math" | "openAtLastPrompt"> =
      transcriptPreferences(DEFAULT_DEVICE_PREFERENCES);
    expect(mapped).toEqual({
      streaming: TRANSCRIPT_DEFAULTS.streaming,
      wordWrap: TRANSCRIPT_DEFAULTS.wordWrap,
      math: TRANSCRIPT_DEFAULTS.math,
      openAtLastPrompt: TRANSCRIPT_DEFAULTS.openAtLastPrompt,
    });
    // The tool calls are the project's to say: the device hands nothing over for them, and they sit beside it.
    expect(mapped).not.toHaveProperty("toolCalls");
    const settings: TranscriptSettings = { toolCalls: "failed", ...mapped };
    expect(settings).toEqual({
      toolCalls: "failed",
      streaming: "live",
      wordWrap: true,
      math: false,
      openAtLastPrompt: false,
    });
    // Every mode the row offers is one the transcript knows.
    for (const mode of RESPONSE_STREAMING_MODES) {
      const streaming: TranscriptSettings["streaming"] = mode;
      expect(transcriptPreferences({ ...DEFAULT_DEVICE_PREFERENCES, responseStreamingMode: mode }).streaming).toBe(
        streaming,
      );
    }
  });

  test("closing a terminal asks first unless this device turned that off: only a stored false is off", () => {
    const read = (value: unknown) =>
      parseDevicePreferences(JSON.stringify({ confirmTerminalClose: value })).preferences.confirmTerminalClose;
    expect(read(false)).toBe(false);
    for (const value of [true, "false", 0, null, [], {}]) expect(read(value), JSON.stringify(value)).toBe(true);
    expect(parseDevicePreferences(JSON.stringify({})).preferences.confirmTerminalClose).toBe(true);

    const storage = memory();
    const here = createDevicePreferencesStore(storage);
    const there = createDevicePreferencesStore(storage);
    let heard = 0;
    there.subscribe(() => heard++);
    here.set({ confirmTerminalClose: false });
    expect(JSON.parse(storage.values.get(DEVICE_PREFERENCES_KEY)!).confirmTerminalClose).toBe(false);
    // A second window, such as a popped-out terminal, reads it when storage tells it.
    there.refresh();
    expect(there.get().confirmTerminalClose).toBe(false);
    expect(heard).toBe(1);
    expect(createDevicePreferencesStore(storage).get().confirmTerminalClose).toBe(false);
    here.reset(["confirmTerminalClose"]);
    expect(here.get().confirmTerminalClose).toBe(true);
    expect(createDevicePreferencesStore(storage).get().confirmTerminalClose).toBe(true);
  });

  test("only an explicit opt-in enables thread pop-outs across windows", () => {
    const storage = memory({ [DEVICE_PREFERENCES_KEY]: JSON.stringify({ threadPopoutWindowsEnabled: "true" }) });
    const first = createDevicePreferencesStore(storage);
    expect(first.get().threadPopoutWindowsEnabled).toBe(false);
    first.set({ threadPopoutWindowsEnabled: true });
    const second = createDevicePreferencesStore(storage);
    expect(second.get().threadPopoutWindowsEnabled).toBe(true);
    first.reset(["threadPopoutWindowsEnabled"]);
    second.refresh();
    expect(second.get().threadPopoutWindowsEnabled).toBe(false);
  });

  test("a choice is written at once and read by a store opened later, as a second window does", () => {
    const storage = memory();
    const first = createDevicePreferencesStore(storage);
    first.set({ language: "pl", timestampFormat: "24-hour", broadcastMode: true });
    expect(createDevicePreferencesStore(storage).get()).toMatchObject({
      language: "pl",
      timestampFormat: "24-hour",
      broadcastMode: true,
    });
  });

  test("another window's write reaches this one on refresh, and its listeners hear it once", () => {
    const storage = memory();
    const here = createDevicePreferencesStore(storage);
    const there = createDevicePreferencesStore(storage);
    let heard = 0;
    here.subscribe(() => heard++);
    there.set({ broadcastMode: true });
    here.refresh();
    here.refresh();
    expect(here.get().broadcastMode).toBe(true);
    expect(heard).toBe(1);
  });

  test("a document from a newer build keeps its unknown fields and its unknown language code through a write", () => {
    const storage = memory({
      [DEVICE_PREFERENCES_KEY]: JSON.stringify({ version: 7, language: "tlh", from_a_newer_build: { kept: true } }),
    });
    const store = createDevicePreferencesStore(storage);
    expect(store.get().language).toBe("tlh");
    store.set({ timestampFormat: "12-hour" });
    const written = JSON.parse(storage.values.get(DEVICE_PREFERENCES_KEY)!);
    expect(written.from_a_newer_build).toEqual({ kept: true });
    expect(written.language).toBe("tlh");
    expect(written.timestampFormat).toBe("12-hour");
  });

  test("a damaged document or a field of the wrong type loads as the defaults instead of failing", () => {
    for (const text of ["{", "[]", "null", "7", JSON.stringify({ timestampFormat: "13-hour", broadcastMode: "yes" })])
      expect(parseDevicePreferences(text).preferences, text).toEqual(DEFAULT_DEVICE_PREFERENCES);
    // The sidebar's links are the sidebar's own preference (sidebar-prefs.ts): a key of that name here is not read.
    const foreign = parseDevicePreferences(JSON.stringify({ hiddenNavigationEntries: ["usage"], language: "de" }));
    expect(foreign.preferences).toEqual({ ...DEFAULT_DEVICE_PREFERENCES, language: "de" });
    expect(foreign.rest).toEqual({ hiddenNavigationEntries: ["usage"] });
  });

  test("storage that refuses to read or write leaves the page working for this run", () => {
    const refusing = {
      getItem: () => {
        throw new Error("denied");
      },
      setItem: () => {
        throw new Error("full");
      },
      removeItem: () => undefined,
    };
    const store = createDevicePreferencesStore(refusing);
    store.set({ labsWarningAccepted: true });
    expect(store.get().labsWarningAccepted).toBe(true);
    expect(createDevicePreferencesStore(null).get()).toEqual(DEFAULT_DEVICE_PREFERENCES);
  });

  test("reset puts the named preferences back and leaves the others", () => {
    const store = createDevicePreferencesStore(memory());
    store.set({ language: "de", timestampFormat: "12-hour", labsWarningAccepted: true });
    store.reset(["language"]);
    expect(store.get()).toMatchObject({ language: null, timestampFormat: "12-hour", labsWarningAccepted: true });
    store.reset();
    expect(store.get()).toEqual(DEFAULT_DEVICE_PREFERENCES);
  });

  test("Restore device defaults names what would change, and the Labs consent is not among it", () => {
    expect(changedDevicePreferences(DEFAULT_DEVICE_PREFERENCES)).toEqual([]);
    expect(
      changedDevicePreferences({
        ...DEFAULT_DEVICE_PREFERENCES,
        language: "pl",
        timestampFormat: "24-hour",
        broadcastMode: true,
        threadPopoutWindowsEnabled: true,
        labsWarningAccepted: true,
        confirmQuit: "direct",
        confirmTerminalClose: false,
        usageLimitsShowUsed: true,
        responseStreamingMode: "turn",
        wordWrap: false,
        math: true,
        openAtLastPrompt: true,
        showBots: false,
      }),
      // The four of the transcript under the names T3 Code restores them by, in its order.
    ).toEqual([
      "Language",
      "Time format",
      "Broadcast mode",
      "Thread pop-out windows",
      "Quit shortcut",
      "Bots",
      "Terminal close confirmation",
      "Show usage consumed",
      "Render math",
      "Word wrap",
      "Open threads at your last message",
      "Response streaming",
    ]);
    expect(changedDevicePreferences({ ...DEFAULT_DEVICE_PREFERENCES, responseStreamingMode: "paragraph" })).toEqual([
      "Response streaming",
    ]);
  });

  test("the written document carries its version", () => {
    expect(JSON.parse(serializeDevicePreferences(DEFAULT_DEVICE_PREFERENCES)).version).toBe(1);
  });
});

test("Diff preferences survive reload, restore defaults and reject malformed stored options", () => {
  const storage = memory();
  const here = createDevicePreferencesStore(storage);
  const chosen = {
    diffLayout: "split",
    diffColorScheme: "blue-orange",
    diffFilesCollapsed: true,
    diffIgnoreWhitespace: true,
  } as const;
  here.set(chosen);
  const other = createDevicePreferencesStore(storage);
  expect(other.get()).toMatchObject(chosen);
  other.reset(["diffLayout", "diffColorScheme", "diffFilesCollapsed", "diffIgnoreWhitespace"]);
  expect(other.get()).toEqual(DEFAULT_DEVICE_PREFERENCES);
  expect(
    parseDevicePreferences(
      JSON.stringify({
        version: 1,
        diffLayout: "wide",
        diffColorScheme: "green",
        diffFilesCollapsed: "true",
        diffIgnoreWhitespace: 1,
      }),
    ).preferences,
  ).toEqual(DEFAULT_DEVICE_PREFERENCES);
});
