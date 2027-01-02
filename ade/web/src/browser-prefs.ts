// What the browser keeps on this device alone, as T3 Code's ClientSettings keeps its `browser*` fields: what the address
// bar searches with, how a new tab starts (its size, zoom and colours) and the profiles tabs keep their logins in. One
// versioned document in localStorage, read tolerantly so a newer build's fields survive an older one, and shared by
// every window of the app. Nothing here is a project's to override, and nothing a page can read: the document is the
// window's, which no tab's page shares an origin with.
// The fields, their limits and their defaults are T3 Code's, packages/contracts/src/settings.ts (`browserSearchEngine`,
// `browserCustomSearchUrl`, `browserDefaultViewport`, `browserDefaultZoomFactor`, `browserDefaultAppearance`,
// `browserProfiles`, `browserDefaultProfileId`) and browserProfile.ts at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { useSyncExternalStore } from "react";
import { searchTemplate, type SearchEngine } from "./browser-address";
import type { BrowserAppearance } from "./browser-ipc";
import { ZOOM_LEVELS } from "./browser-keys";
import { FILL_VIEWPORT, parseViewport, viewportKey, type ViewportSetting } from "./browser-viewport";
import { msg } from "./internationalization";

/** The engines in the order Settings lists them. */
export const SEARCH_ENGINE_IDS: readonly SearchEngine[] = [
  "duckduckgo",
  "google",
  "bing",
  "brave",
  "kagi",
  "ecosia",
  "custom",
];
export const DEFAULT_SEARCH_ENGINE: SearchEngine = "duckduckgo";
export const CUSTOM_SEARCH_URL_MAX_LENGTH = 2048;

/** A profile: where a tab keeps its cookies, storage and cache, apart from every other profile's. */
export interface BrowserProfile {
  /** What the native side names the profile's directory by: made here, never typed. */
  readonly id: string;
  readonly name: string;
}

export const DEFAULT_PROFILE_ID = "default";
export const INCOGNITO_PROFILE_ID = "incognito";
export const PROFILE_NAME_MAX_LENGTH = 48;
export const PROFILE_MAX_COUNT = 24;

/** The two every device has. Incognito keeps nothing: each of its tabs forgets what it stored when it closes. */
export const BUILT_IN_PROFILES: readonly BrowserProfile[] = [
  { id: DEFAULT_PROFILE_ID, name: msg("Default") },
  { id: INCOGNITO_PROFILE_ID, name: msg("Incognito") },
];

export const isBuiltInProfile = (id: string) => BUILT_IN_PROFILES.some((profile) => profile.id === id);

/** An id as `newProfileId` makes them, which is all the native side takes for a directory's name. */
const PROFILE_ID = /^[a-z0-9][a-z0-9-]{0,63}$/;

export const newProfileId = () => `profile-${crypto.randomUUID()}`;

export const APPEARANCE_IDS: readonly BrowserAppearance[] = ["system", "light", "dark"];

export interface BrowserPreferences {
  readonly browserRecordingFrameRate: 30 | 60;
  readonly browserRecordingShowCursor: boolean;
  readonly browserRecordingShowMousePresses: boolean;
  readonly browserRecordingShowKeyPresses: boolean;
  readonly browserAutoShowFloatingPreview: boolean;
  readonly openLinksIn: "system" | "builtin";
  /** What the address bar searches with when the input is not an address. */
  readonly searchEngine: SearchEngine;
  /** The "custom" engine's URL, with `%s` for the query. Kept while another engine is chosen, so switching back restores it. */
  readonly customSearchUrl: string;
  /** The size a new tab's page starts at: the tab's own, or one under the device toolbar. */
  readonly defaultViewport: ViewportSetting;
  /** The zoom a new tab starts at. */
  readonly defaultZoom: number;
  /** The colour scheme a new tab's pages see. */
  readonly defaultAppearance: BrowserAppearance;
  /** The profiles the user made, in the order they were made. The built-in two are not among them. */
  readonly profiles: readonly BrowserProfile[];
  /** The profile a new tab opens in when none is asked for: the default one, or one of `profiles`. */
  readonly defaultProfileId: string;
}

export const BROWSER_PREFERENCES_KEY = "agent.browser.device.v1";
export const BROWSER_PREFERENCES_VERSION = 1;

export const DEFAULT_BROWSER_PREFERENCES: BrowserPreferences = Object.freeze({
  browserRecordingFrameRate: 30,
  browserRecordingShowCursor: true,
  browserRecordingShowMousePresses: false,
  browserRecordingShowKeyPresses: false,
  browserAutoShowFloatingPreview: true,
  openLinksIn: "system",
  searchEngine: DEFAULT_SEARCH_ENGINE,
  customSearchUrl: "",
  defaultViewport: FILL_VIEWPORT,
  defaultZoom: 1,
  defaultAppearance: "system",
  profiles: Object.freeze([]),
  defaultProfileId: DEFAULT_PROFILE_ID,
});

/** What "Restore device defaults" puts back. The profiles stay: they stand for logins on disk, not for a choice. */
export const RESETTABLE_BROWSER_PREFERENCES: readonly (keyof BrowserPreferences)[] = [
  "browserRecordingFrameRate",
  "browserRecordingShowCursor",
  "browserRecordingShowMousePresses",
  "browserRecordingShowKeyPresses",
  "browserAutoShowFloatingPreview",
  "openLinksIn",
  "searchEngine",
  "customSearchUrl",
  "defaultViewport",
  "defaultZoom",
  "defaultAppearance",
  "defaultProfileId",
];

type Stored = Record<string, unknown>;

const isRecord = (value: unknown): value is Stored =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** The stored document as preferences. A field of the wrong type takes its default; fields this build does not know stay in `rest`. */
export function parseBrowserPreferences(text: string | null | undefined): {
  preferences: BrowserPreferences;
  rest: Stored;
} {
  let stored: unknown;
  try {
    stored = text ? JSON.parse(text) : undefined;
  } catch {
    stored = undefined;
  }
  if (!isRecord(stored)) return { preferences: DEFAULT_BROWSER_PREFERENCES, rest: {} };
  const {
    browserRecordingFrameRate,
    browserRecordingShowCursor,
    browserRecordingShowMousePresses,
    browserRecordingShowKeyPresses,
    browserAutoShowFloatingPreview,
    openLinksIn,
    searchEngine,
    customSearchUrl,
    defaultViewport,
    defaultZoom,
    defaultAppearance,
    profiles: storedProfiles,
    defaultProfileId,
    version,
    ...rest
  } = stored;
  void version;
  const profiles = parseProfiles(storedProfiles);
  return {
    preferences: {
      browserRecordingFrameRate: browserRecordingFrameRate === 60 ? 60 : 30,
      browserRecordingShowCursor: browserRecordingShowCursor !== false,
      browserRecordingShowMousePresses: browserRecordingShowMousePresses === true,
      browserRecordingShowKeyPresses: browserRecordingShowKeyPresses === true,
      browserAutoShowFloatingPreview: browserAutoShowFloatingPreview !== false,
      openLinksIn: openLinksIn === "builtin" ? "builtin" : "system",
      searchEngine: SEARCH_ENGINE_IDS.includes(searchEngine as SearchEngine)
        ? (searchEngine as SearchEngine)
        : DEFAULT_BROWSER_PREFERENCES.searchEngine,
      // Longer than Settings lets anyone type: not this app's writing, so not kept.
      customSearchUrl:
        typeof customSearchUrl === "string" && customSearchUrl.length <= CUSTOM_SEARCH_URL_MAX_LENGTH
          ? customSearchUrl
          : DEFAULT_BROWSER_PREFERENCES.customSearchUrl,
      defaultViewport: parseViewport(defaultViewport) ?? DEFAULT_BROWSER_PREFERENCES.defaultViewport,
      defaultZoom: ZOOM_LEVELS.find((level) => level === defaultZoom) ?? DEFAULT_BROWSER_PREFERENCES.defaultZoom,
      defaultAppearance:
        APPEARANCE_IDS.find((appearance) => appearance === defaultAppearance) ??
        DEFAULT_BROWSER_PREFERENCES.defaultAppearance,
      profiles,
      // A default that is gone, or that keeps nothing, is the default profile.
      defaultProfileId:
        profiles.find((profile) => profile.id === defaultProfileId)?.id ?? DEFAULT_BROWSER_PREFERENCES.defaultProfileId,
    },
    rest,
  };
}

/** The stored profiles that are ones: an id of this app's making, met once, with a name of a length Settings allows. */
function parseProfiles(stored: unknown): readonly BrowserProfile[] {
  if (!Array.isArray(stored)) return DEFAULT_BROWSER_PREFERENCES.profiles;
  const profiles: BrowserProfile[] = [];
  for (const entry of stored) {
    if (profiles.length >= PROFILE_MAX_COUNT) break;
    if (!isRecord(entry)) continue;
    const { id, name } = entry;
    if (typeof id !== "string" || !PROFILE_ID.test(id) || isBuiltInProfile(id)) continue;
    if (typeof name !== "string" || name.trim() === "" || name.length > PROFILE_NAME_MAX_LENGTH) continue;
    if (profiles.some((profile) => profile.id === id)) continue;
    profiles.push({ id, name });
  }
  return profiles;
}

/** Every profile a tab can open in: the built-in two, then the user's. */
export const allProfiles = (preferences: Pick<BrowserPreferences, "profiles">): readonly BrowserProfile[] => [
  ...BUILT_IN_PROFILES,
  ...preferences.profiles,
];

/** The profiles Settings lists and a default can be chosen from: every one that keeps something. */
export const keptProfiles = (preferences: Pick<BrowserPreferences, "profiles">): readonly BrowserProfile[] =>
  allProfiles(preferences).filter((profile) => profile.id !== INCOGNITO_PROFILE_ID);

/** The profile with `id`, when there is one. */
export const findProfile = (preferences: Pick<BrowserPreferences, "profiles">, id: string | null | undefined) =>
  allProfiles(preferences).find((profile) => profile.id === id);

/** `preferences` with a new profile named after `baseName`, numbered when the name is taken; null at the limit. */
export function withProfileAdded(
  preferences: Pick<BrowserPreferences, "profiles">,
  baseName: string,
  id: string = newProfileId(),
): { profiles: readonly BrowserProfile[]; added: BrowserProfile } | null {
  if (preferences.profiles.length >= PROFILE_MAX_COUNT || !PROFILE_ID.test(id) || findProfile(preferences, id))
    return null;
  const taken = new Set(allProfiles(preferences).map((profile) => profile.name));
  const base = baseName.trim().slice(0, PROFILE_NAME_MAX_LENGTH - 3) || "New profile";
  let name = base;
  for (let index = 2; taken.has(name); index += 1) name = `${base} ${index}`;
  const added = { id, name };
  return { profiles: [...preferences.profiles, added], added };
}

/** `preferences` with profile `id` called `next`; unchanged for a name that is nothing, and for a built-in profile. */
export function withProfileRenamed(
  preferences: Pick<BrowserPreferences, "profiles">,
  id: string,
  next: string,
): { profiles: readonly BrowserProfile[] } {
  const name = next.trim().slice(0, PROFILE_NAME_MAX_LENGTH);
  if (name === "") return { profiles: preferences.profiles };
  return { profiles: preferences.profiles.map((profile) => (profile.id === id ? { ...profile, name } : profile)) };
}

/** `preferences` without profile `id`. New tabs open in the default profile when the one removed was their default. */
export function withProfileRemoved(
  preferences: Pick<BrowserPreferences, "profiles" | "defaultProfileId">,
  id: string,
): Pick<BrowserPreferences, "profiles" | "defaultProfileId"> {
  return {
    profiles: preferences.profiles.filter((profile) => profile.id !== id),
    defaultProfileId: preferences.defaultProfileId === id ? DEFAULT_PROFILE_ID : preferences.defaultProfileId,
  };
}

export function serializeBrowserPreferences(preferences: BrowserPreferences, rest: Stored = {}): string {
  return JSON.stringify({ ...rest, version: BROWSER_PREFERENCES_VERSION, ...preferences });
}

type KeyValueStorage = Pick<Storage, "getItem" | "setItem" | "removeItem">;

export interface BrowserPreferencesStore {
  get(): BrowserPreferences;
  /** Writes the changed fields; other windows hear it through the `storage` event. */
  set(patch: Partial<BrowserPreferences>): void;
  /** Back to the defaults for `keys`, or for every preference that is a choice (`RESETTABLE_BROWSER_PREFERENCES`). */
  reset(keys?: readonly (keyof BrowserPreferences)[]): void;
  subscribe(listener: () => void): () => void;
  /** Reads storage again, after another window wrote it. */
  refresh(): void;
}

const sameProfiles = (left: readonly BrowserProfile[], right: readonly BrowserProfile[]) =>
  left.length === right.length &&
  left.every((profile, index) => profile.id === right[index]!.id && profile.name === right[index]!.name);

const same = (left: BrowserPreferences, right: BrowserPreferences) =>
  left.browserRecordingFrameRate === right.browserRecordingFrameRate &&
  left.browserRecordingShowCursor === right.browserRecordingShowCursor &&
  left.browserRecordingShowMousePresses === right.browserRecordingShowMousePresses &&
  left.browserRecordingShowKeyPresses === right.browserRecordingShowKeyPresses &&
  left.searchEngine === right.searchEngine &&
  left.customSearchUrl === right.customSearchUrl &&
  viewportKey(left.defaultViewport) === viewportKey(right.defaultViewport) &&
  left.browserAutoShowFloatingPreview === right.browserAutoShowFloatingPreview &&
  left.openLinksIn === right.openLinksIn &&
  left.defaultZoom === right.defaultZoom &&
  left.defaultAppearance === right.defaultAppearance &&
  left.defaultProfileId === right.defaultProfileId &&
  sameProfiles(left.profiles, right.profiles);

export function createBrowserPreferencesStore(storage: KeyValueStorage | null): BrowserPreferencesStore {
  const read = () => {
    try {
      return parseBrowserPreferences(storage?.getItem(BROWSER_PREFERENCES_KEY));
    } catch {
      // Storage can refuse access; the window then keeps its choices for this run only.
      return { preferences: DEFAULT_BROWSER_PREFERENCES, rest: {} };
    }
  };
  let state = read();
  const listeners = new Set<() => void>();
  const publish = (next: typeof state) => {
    state = next;
    for (const listener of listeners) listener();
  };
  const write = (preferences: BrowserPreferences) => {
    // Another window may have written since this one read: its unknown fields are kept.
    const next = { preferences, rest: read().rest };
    try {
      storage?.setItem(BROWSER_PREFERENCES_KEY, serializeBrowserPreferences(next.preferences, next.rest));
    } catch {
      // A full or refused storage keeps the choice for this run.
    }
    publish(next);
  };
  return {
    get: () => state.preferences,
    set(patch) {
      const next = { ...state.preferences, ...patch };
      if (!same(next, state.preferences)) write(next);
    },
    reset(keys = RESETTABLE_BROWSER_PREFERENCES) {
      const next: Record<string, unknown> = { ...state.preferences };
      for (const key of keys) next[key] = DEFAULT_BROWSER_PREFERENCES[key];
      if (!same(next as unknown as BrowserPreferences, state.preferences)) write(next as unknown as BrowserPreferences);
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    refresh() {
      const next = read();
      if (!same(next.preferences, state.preferences)) publish(next);
      else state = { preferences: state.preferences, rest: next.rest };
    },
  };
}

function windowStorage(): KeyValueStorage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

/** This window's preferences. */
export const browserPreferences = createBrowserPreferencesStore(windowStorage());

if (typeof window !== "undefined") {
  window.addEventListener("storage", (event) => {
    if (event.key === null || event.key === BROWSER_PREFERENCES_KEY) browserPreferences.refresh();
  });
}

export function useBrowserPreferences(): BrowserPreferences {
  return useSyncExternalStore(browserPreferences.subscribe, browserPreferences.get, browserPreferences.get);
}

/** The search URL the address bar uses now, with `%s` where the query goes. */
export const currentSearchTemplate = (preferences: BrowserPreferences = browserPreferences.get()) =>
  searchTemplate(preferences.searchEngine, preferences.customSearchUrl);

/** The names of the preferences that differ from their defaults, for "Restore device defaults". */
export function changedBrowserPreferences(preferences: BrowserPreferences): string[] {
  const defaults = DEFAULT_BROWSER_PREFERENCES;
  const changed: [boolean, string][] = [
    [
      preferences.searchEngine !== defaults.searchEngine || preferences.customSearchUrl !== defaults.customSearchUrl,
      msg("Search engine"),
    ],
    [
      preferences.browserAutoShowFloatingPreview !== defaults.browserAutoShowFloatingPreview,
      msg("Auto-show floating preview"),
    ],
    [
      preferences.browserRecordingFrameRate !== defaults.browserRecordingFrameRate ||
        preferences.browserRecordingShowCursor !== defaults.browserRecordingShowCursor ||
        preferences.browserRecordingShowMousePresses !== defaults.browserRecordingShowMousePresses ||
        preferences.browserRecordingShowKeyPresses !== defaults.browserRecordingShowKeyPresses,
      msg("Recordings"),
    ],
    [preferences.openLinksIn !== defaults.openLinksIn, msg("Open links in")],
    [preferences.defaultProfileId !== defaults.defaultProfileId, msg("Default browser profile")],
    [
      viewportKey(preferences.defaultViewport) !== viewportKey(defaults.defaultViewport),
      msg("Default browser viewport"),
    ],
    [preferences.defaultZoom !== defaults.defaultZoom, msg("Default browser zoom")],
    [preferences.defaultAppearance !== defaults.defaultAppearance, msg("Default browser appearance")],
  ];
  return changed.flatMap(([differs, name]) => (differs ? [name] : []));
}
