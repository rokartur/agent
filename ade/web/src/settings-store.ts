// What Settings keeps on this device alone, as T3 Code's ClientSettings does: the language, the time format,
// Labs preferences and warning, whether closing a terminal asks first, and how a thread reads (how a reply shows
// while its turn runs, whether code wraps, whether math is typeset, where a thread opens). One versioned document in
// localStorage, read tolerantly so a newer build's
// fields and values survive an older one, and shared by every window of the app. A key goes here when only a window
// reads it (ADR 0010); what the computer itself reads, or a project can override, stays in settings.json and the
// project's own settings, written through `ipc.ts`; the sidebar's device preferences, its
// optional links among them, are the sidebar's own (`sidebar-prefs.ts`).
import { useSyncExternalStore } from "react";
import type { FollowUp, SendShortcut } from "./composer-send";

export type TimestampFormat = "locale" | "12-hour" | "24-hour";
export const TIMESTAMP_FORMATS: readonly TimestampFormat[] = ["locale", "12-hour", "24-hour"];

/**
 * How a reply shows while its turn runs. `turn` and `paragraph` are T3 Code's `responseStreamingMode`; `live` is
 * ADE's own, every chunk as it arrives.
 */
export type ResponseStreamingMode = "turn" | "paragraph" | "live";
/** In the order the row lists them: T3 Code's two, then ADE's own. */
export const RESPONSE_STREAMING_MODES: readonly ResponseStreamingMode[] = ["turn", "paragraph", "live"];

export interface DevicePreferences {
  readonly screenReaderAnnouncements: "status" | "messages" | "everything";
  readonly screenReaderWindowTitle: boolean;
  /** Null follows the active project's enter_sends until a device shortcut is chosen. */
  readonly sendShortcut: SendShortcut | null;
  readonly effortDisplay: "label" | "bars";
  readonly showSkillsInSlashMenu: boolean;
  readonly composerRichTextEnabled: boolean;
  readonly resizeImageAttachments: boolean;
  readonly followUpBehavior: FollowUp;
  /** Without an explicit device preference Enter follows the CLI session's mid_turn. */
  readonly followUpOverride: boolean;
  /** "system", a locale code, or null while this device has not chosen and `Settings.language` decides. */
  readonly language: string | null;
  /** Whether the thread details card shows beside a chat, or null while this device has not chosen. */
  readonly threadDetails: boolean | null;
  readonly timestampFormat: TimestampFormat;
  readonly proactivePanelsEnabled: boolean;
  readonly broadcastMode: boolean;
  readonly threadPopoutWindowsEnabled: boolean;
  readonly foldBackgroundUpdates: boolean;
  readonly labsWarningAccepted: boolean;
  /** Whether closing a terminal asks first: closing stops its running process and clears its history. */
  readonly confirmQuit: "direct" | "hold" | "double-click";
  readonly confirmTerminalClose: boolean;
  readonly diffLayout: "stacked" | "split";
  readonly diffColorScheme: "red-green" | "blue-orange";
  readonly diffIgnoreWhitespace: boolean;
  readonly diffFilesCollapsed: boolean;
  /** Whether a finished edit shows its diff in the chat. The CLI's `inline_diffs` can still turn it off. */
  readonly diffsInChat: boolean;
  readonly usageLimitsShowUsed: boolean;
  readonly adeNavigationKeys: boolean;
  /** How a reply shows while its turn runs. The transcript pins it when a turn starts. */
  readonly responseStreamingMode: ResponseStreamingMode;
  /** Whether code blocks open wrapped (T3 Code's `wordWrap`); each block's own toggle overrides it. */
  readonly wordWrap: boolean;
  /** Whether TeX in a message draws as a formula (T3 Code's `mathRenderingEnabled`). */
  readonly math: boolean;
  /** Whether a thread opens with its last prompt at the top (T3 Code's `openThreadsAtLastUserMessage`). */
  readonly openAtLastPrompt: boolean;
  /** Where a click on a file in the chat opens it. */
  readonly fileLinkOpenTarget: "dialog" | "panel";
  /**
   * Whether the sidebar shows the bots' panel over the sessions. The bots work on either way. While bots were in Labs
   * this was `bots`, off until turned on; that field stays unread, since its false was mostly nobody's choice.
   */
  readonly showBots: boolean;
}

export const DEVICE_PREFERENCES_KEY = "agent.settings.device.v1";
export const DEVICE_PREFERENCES_VERSION = 1;

export const DEFAULT_DEVICE_PREFERENCES: DevicePreferences = Object.freeze({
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
  proactivePanelsEnabled: false,
  broadcastMode: false,
  threadPopoutWindowsEnabled: false,
  foldBackgroundUpdates: false,
  labsWarningAccepted: false,
  confirmQuit: "hold",
  confirmTerminalClose: true,
  diffLayout: "stacked",
  diffColorScheme: "red-green",
  diffIgnoreWhitespace: true,
  diffFilesCollapsed: true,
  diffsInChat: true,
  usageLimitsShowUsed: false,
  adeNavigationKeys: false,
  // T3 Code's defaults, as TRANSCRIPT_DEFAULTS of transcript-model.ts.
  responseStreamingMode: "paragraph",
  wordWrap: true,
  math: false,
  openAtLastPrompt: false,
  fileLinkOpenTarget: "dialog",
  showBots: true,
});

type Stored = Record<string, unknown>;

const isRecord = (value: unknown): value is Stored =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** The stored document as preferences. A field of the wrong type takes its default; fields this build does not know stay in `rest`. */
export function parseDevicePreferences(text: string | null | undefined): {
  preferences: DevicePreferences;
  rest: Stored;
} {
  let stored: unknown;
  try {
    stored = text ? JSON.parse(text) : undefined;
  } catch {
    stored = undefined;
  }
  if (!isRecord(stored)) return { preferences: DEFAULT_DEVICE_PREFERENCES, rest: {} };
  const {
    sendShortcut,
    effortDisplay,
    showSkillsInSlashMenu,
    composerRichTextEnabled,
    resizeImageAttachments,
    followUpBehavior,
    followUpOverride,
    language,
    threadDetails,
    timestampFormat,
    proactivePanelsEnabled,
    broadcastMode,
    threadPopoutWindowsEnabled,
    foldBackgroundUpdates,
    labsWarningAccepted,
    confirmQuit,
    confirmTerminalClose,
    diffLayout,
    diffColorScheme,
    diffIgnoreWhitespace,
    diffFilesCollapsed,
    diffsInChat,
    usageLimitsShowUsed,
    adeNavigationKeys,
    screenReaderAnnouncements,
    screenReaderWindowTitle,
    responseStreamingMode,
    wordWrap,
    math,
    openAtLastPrompt,
    fileLinkOpenTarget,
    showBots,
    version,
    ...rest
  } = stored;
  void version;
  return {
    preferences: {
      // An unknown code is kept as written: the locale resolver falls back, and the build that wrote it reads it again.
      language: typeof language === "string" && language.trim() ? language.trim() : null,
      threadDetails: typeof threadDetails === "boolean" ? threadDetails : null,
      timestampFormat: TIMESTAMP_FORMATS.includes(timestampFormat as TimestampFormat)
        ? (timestampFormat as TimestampFormat)
        : DEFAULT_DEVICE_PREFERENCES.timestampFormat,
      sendShortcut:
        sendShortcut === "mod-enter" || sendShortcut === "mod-enter-multiline" || sendShortcut === "enter"
          ? sendShortcut
          : null,
      effortDisplay: effortDisplay === "bars" ? "bars" : "label",
      showSkillsInSlashMenu: showSkillsInSlashMenu !== false,
      composerRichTextEnabled: composerRichTextEnabled !== false,
      resizeImageAttachments: resizeImageAttachments !== false,
      followUpBehavior: followUpBehavior === "queue" ? "queue" : "steer",
      followUpOverride: followUpBehavior === "queue" || (followUpBehavior === "steer" && followUpOverride === true),
      proactivePanelsEnabled: proactivePanelsEnabled === true,
      broadcastMode: broadcastMode === true,
      threadPopoutWindowsEnabled: threadPopoutWindowsEnabled === true,
      foldBackgroundUpdates: foldBackgroundUpdates === true,
      labsWarningAccepted: labsWarningAccepted === true,
      // Asking is the safe side: only a stored false turns it off.
      confirmQuit: confirmQuit === "direct" || confirmQuit === "double-click" ? confirmQuit : "hold",
      confirmTerminalClose: confirmTerminalClose !== false,
      diffLayout: diffLayout === "split" ? "split" : "stacked",
      diffColorScheme: diffColorScheme === "blue-orange" ? "blue-orange" : "red-green",
      diffIgnoreWhitespace: diffIgnoreWhitespace !== false,
      diffFilesCollapsed: diffFilesCollapsed !== false,
      diffsInChat: diffsInChat !== false,
      usageLimitsShowUsed: usageLimitsShowUsed === true,
      adeNavigationKeys: adeNavigationKeys === true,
      screenReaderAnnouncements:
        screenReaderAnnouncements === "messages" || screenReaderAnnouncements === "everything"
          ? screenReaderAnnouncements
          : "status",
      screenReaderWindowTitle: screenReaderWindowTitle === true,
      responseStreamingMode: RESPONSE_STREAMING_MODES.includes(responseStreamingMode as ResponseStreamingMode)
        ? (responseStreamingMode as ResponseStreamingMode)
        : DEFAULT_DEVICE_PREFERENCES.responseStreamingMode,
      // Wrapping is on until this device turns it off; the other two are on once it turns them on.
      wordWrap: wordWrap !== false,
      math: math === true,
      openAtLastPrompt: openAtLastPrompt === true,
      fileLinkOpenTarget: fileLinkOpenTarget === "panel" ? "panel" : "dialog",
      showBots: showBots !== false,
    },
    rest,
  };
}

export function serializeDevicePreferences(preferences: DevicePreferences, rest: Stored = {}): string {
  return JSON.stringify({ ...rest, version: DEVICE_PREFERENCES_VERSION, ...preferences });
}

type KeyValueStorage = Pick<Storage, "getItem" | "setItem" | "removeItem">;

export interface DevicePreferencesStore {
  get(): DevicePreferences;
  /** Writes the changed fields; other windows hear it through the `storage` event. */
  set(patch: Partial<DevicePreferences>): void;
  /** Back to the defaults for `keys`, or for every preference. */
  reset(keys?: readonly (keyof DevicePreferences)[]): void;
  subscribe(listener: () => void): () => void;
  /** Reads storage again, after another window wrote it. */
  refresh(): void;
}

export function createDevicePreferencesStore(storage: KeyValueStorage | null): DevicePreferencesStore {
  const read = () => {
    try {
      return parseDevicePreferences(storage?.getItem(DEVICE_PREFERENCES_KEY));
    } catch {
      // Storage can refuse access; the page then keeps its choices for this run only.
      return { preferences: DEFAULT_DEVICE_PREFERENCES, rest: {} };
    }
  };
  let state = read();
  const listeners = new Set<() => void>();
  const publish = (next: typeof state) => {
    state = next;
    for (const listener of listeners) listener();
  };
  const write = (preferences: DevicePreferences) => {
    // Another window may have written since this one read: its unknown fields are kept.
    const latest = read();
    const next = { preferences, rest: latest.rest };
    try {
      storage?.setItem(DEVICE_PREFERENCES_KEY, serializeDevicePreferences(next.preferences, next.rest));
    } catch {
      // A full or refused storage keeps the choice for this run.
    }
    publish(next);
  };
  return {
    get: () => state.preferences,
    set(patch) {
      const next = { ...state.preferences, ...patch };
      if (patch.followUpBehavior !== undefined) next.followUpOverride = true;
      if (samePreferences(next, state.preferences)) return;
      write(next);
    },
    reset(keys) {
      if (!keys) return write(DEFAULT_DEVICE_PREFERENCES);
      const next: Record<string, unknown> = { ...state.preferences };
      for (const key of keys) next[key] = DEFAULT_DEVICE_PREFERENCES[key];
      if (keys.includes("followUpBehavior")) next.followUpOverride = false;
      write(next as unknown as DevicePreferences);
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    refresh() {
      const next = read();
      if (!samePreferences(next.preferences, state.preferences)) publish(next);
      else state = { preferences: state.preferences, rest: next.rest };
    },
  };
}

const PREFERENCE_KEYS = Object.keys(DEFAULT_DEVICE_PREFERENCES) as readonly (keyof DevicePreferences)[];

/** Every preference is a plain value, so two documents are the same when each of their fields is. */
function samePreferences(left: DevicePreferences, right: DevicePreferences) {
  return PREFERENCE_KEYS.every((key) => left[key] === right[key]);
}

function browserStorage(): KeyValueStorage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

/** This window's preferences. */
export const devicePreferences = createDevicePreferencesStore(browserStorage());

if (typeof window !== "undefined") {
  window.addEventListener("storage", (event) => {
    if (event.key === null || event.key === DEVICE_PREFERENCES_KEY) devicePreferences.refresh();
  });
}

export function useDevicePreferences(): DevicePreferences {
  return useSyncExternalStore(devicePreferences.subscribe, devicePreferences.get, devicePreferences.get);
}

/** What the transcript reads of the device's preferences, under the names `TranscriptSettings` has. */
export interface TranscriptPreferences {
  readonly streaming: ResponseStreamingMode;
  readonly wordWrap: boolean;
  readonly math: boolean;
  readonly openAtLastPrompt: boolean;
}

/**
 * The device's part of a thread's `TranscriptSettings` (transcript-model.ts); the tool calls are the project's to
 * say. `{ toolCalls, ...transcriptPreferences(useDevicePreferences()) }` is the whole of a thread's settings.
 */
export function transcriptPreferences(preferences: DevicePreferences): TranscriptPreferences {
  return {
    streaming: preferences.responseStreamingMode,
    wordWrap: preferences.wordWrap,
    math: preferences.math,
    openAtLastPrompt: preferences.openAtLastPrompt,
  };
}

/**
 * What "Restore device defaults" puts back, each by the name its row has, in the order the dialog lists them. The
 * Labs consent is not a setting and stays.
 */
const RESTORED: readonly (readonly [keyof DevicePreferences, string])[] = [
  ["screenReaderAnnouncements", "Screen reader announcements"],
  ["screenReaderWindowTitle", "Turn status in window title"],
  ["language", "Language"],
  ["threadDetails", "Thread details"],
  ["timestampFormat", "Time format"],
  ["proactivePanelsEnabled", "Open the Subagents panel automatically"],
  ["broadcastMode", "Broadcast mode"],
  ["threadPopoutWindowsEnabled", "Thread pop-out windows"],
  ["foldBackgroundUpdates", "Fold background updates"],
  ["confirmQuit", "Quit shortcut"],
  ["showBots", "Bots"],
  ["confirmTerminalClose", "Terminal close confirmation"],
  ["diffLayout", "Diff layout"],
  ["diffColorScheme", "Diff colors"],
  ["diffIgnoreWhitespace", "Hide whitespace changes"],
  ["diffFilesCollapsed", "Collapse files by default"],
  ["diffsInChat", "Diffs in chat"],
  ["usageLimitsShowUsed", "Show usage consumed"],
  ["adeNavigationKeys", "Use ADE navigation shortcuts"],
  ["effortDisplay", "Effort display"],
  ["math", "Render math"],
  ["wordWrap", "Word wrap"],
  ["showSkillsInSlashMenu", "Show skills in the slash menu"],
  ["composerRichTextEnabled", "Rich text composer"],
  ["resizeImageAttachments", "Resize image attachments"],
  ["sendShortcut", "Send shortcut"],
  ["followUpBehavior", "Follow-up behavior"],
  ["fileLinkOpenTarget", "Open file links in"],
  ["openAtLastPrompt", "Open threads at your last message"],
  ["responseStreamingMode", "Response streaming"],
];

/** The preferences "Restore device defaults" resets. */
export const RESTORED_DEVICE_PREFERENCES: readonly (keyof DevicePreferences)[] = RESTORED.map(([key]) => key);

/** The names of the preferences that differ from their defaults, for "Restore device defaults". */
export function changedDevicePreferences(preferences: DevicePreferences): string[] {
  return RESTORED.filter(([key]) =>
    key === "followUpBehavior" ? preferences.followUpOverride : preferences[key] !== DEFAULT_DEVICE_PREFERENCES[key],
  ).map(([, name]) => name);
}
