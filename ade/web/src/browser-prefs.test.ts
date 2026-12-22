// What the browser keeps on this device: the engine the address bar searches with (WEB-02), and how a new tab starts
// and the profiles it may open in (WEB-06).
import { describe, expect, test } from "vitest";
import { resolveAddress } from "./browser-address";
import {
  allProfiles,
  BROWSER_PREFERENCES_KEY,
  changedBrowserPreferences,
  createBrowserPreferencesStore,
  currentSearchTemplate,
  CUSTOM_SEARCH_URL_MAX_LENGTH,
  DEFAULT_BROWSER_PREFERENCES,
  findProfile,
  keptProfiles,
  newProfileId,
  parseBrowserPreferences,
  PROFILE_MAX_COUNT,
  PROFILE_NAME_MAX_LENGTH,
  SEARCH_ENGINE_IDS,
  serializeBrowserPreferences,
  withProfileAdded,
  withProfileRemoved,
  withProfileRenamed,
} from "./browser-prefs";
import { presetViewport } from "./browser-viewport";

/** What a device that never chose anything stores, once it stores something. */
const STORED_DEFAULTS = {
  version: 1,
  browserRecordingFrameRate: 30,
  browserRecordingShowCursor: true,
  browserRecordingShowMousePresses: false,
  browserRecordingShowKeyPresses: false,
  browserAutoShowFloatingPreview: true,
  openLinksIn: "system",
  searchEngine: "duckduckgo",
  customSearchUrl: "",
  defaultViewport: { kind: "fill" },
  defaultZoom: 1,
  defaultAppearance: "system",
  profiles: [],
  defaultProfileId: "default",
};

function memory(initial: Record<string, string> = {}) {
  const values = new Map(Object.entries(initial));
  return {
    values,
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => void values.set(key, value),
    removeItem: (key: string) => void values.delete(key),
  };
}

describe("the browser's device preferences", () => {
  test("a device that never chose searches with DuckDuckGo, as T3 Code does", () => {
    const store = createBrowserPreferencesStore(memory());
    expect(store.get()).toEqual(DEFAULT_BROWSER_PREFERENCES);
    expect(store.get()).toMatchObject({ searchEngine: "duckduckgo", customSearchUrl: "" });
    expect(currentSearchTemplate(store.get())).toBe("https://duckduckgo.com/?q=%s");
    expect(changedBrowserPreferences(store.get())).toEqual([]);
    // T3 Code's engines, in its order.
    expect(SEARCH_ENGINE_IDS).toEqual(["duckduckgo", "google", "bing", "brave", "kagi", "ecosia", "custom"]);
  });

  test("terminal web links default to system and remember the built-in browser on this device", () => {
    const storage = memory();
    const store = createBrowserPreferencesStore(storage);
    expect(store.get().openLinksIn).toBe("system");
    store.set({ openLinksIn: "builtin" });
    expect(createBrowserPreferencesStore(storage).get().openLinksIn).toBe("builtin");
    expect(changedBrowserPreferences(store.get())).toEqual(["Open links in"]);
    store.reset(["openLinksIn"]);
    expect(store.get().openLinksIn).toBe("system");
    expect(parseBrowserPreferences('{"openLinksIn":"unknown"}').preferences.openLinksIn).toBe("system");
  });

  test("the chosen engine is where text that is not an address goes", () => {
    const store = createBrowserPreferencesStore(memory());
    const search = (text: string) => resolveAddress(text, currentSearchTemplate(store.get()));
    for (const [engine, url] of [
      ["google", "https://www.google.com/search?q=two%20words"],
      ["bing", "https://www.bing.com/search?q=two%20words"],
      ["brave", "https://search.brave.com/search?q=two%20words"],
      ["kagi", "https://kagi.com/search?q=two%20words"],
      ["ecosia", "https://www.ecosia.org/search?q=two%20words"],
      ["duckduckgo", "https://duckduckgo.com/?q=two%20words"],
    ] as const) {
      store.set({ searchEngine: engine });
      expect(search("two words"), engine).toEqual({ kind: "web", url });
    }
    // WEB-02's edge: a word without a scheme or a dot is a search; an address stays an address whatever the engine.
    store.set({ searchEngine: "kagi" });
    expect(search("weather")).toEqual({ kind: "web", url: "https://kagi.com/search?q=weather" });
    expect(search("localhost:5173")).toEqual({ kind: "web", url: "http://localhost:5173/" });
    expect(search("example.com")).toEqual({ kind: "web", url: "https://example.com/" });
    expect(search("/tmp/page.html")).toEqual({ kind: "file", path: "/tmp/page.html" });
  });

  test("a custom engine searches with its own URL, and with DuckDuckGo until that URL can be used", () => {
    const store = createBrowserPreferencesStore(memory());
    store.set({ searchEngine: "custom" });
    expect(currentSearchTemplate(store.get())).toBe("https://duckduckgo.com/?q=%s");
    for (const unusable of [
      "",
      "search.example/?q=%s",
      "https://search.example/",
      "ftp://search.example/?q=%s",
      "https://%s.example/",
    ]) {
      store.set({ customSearchUrl: unusable });
      expect(currentSearchTemplate(store.get()), unusable).toBe("https://duckduckgo.com/?q=%s");
    }
    store.set({ customSearchUrl: "http://127.0.0.1:8080/find?q=%s&from=bar" });
    expect(resolveAddress("a b&c", currentSearchTemplate(store.get()))).toEqual({
      kind: "web",
      url: "http://127.0.0.1:8080/find?q=a%20b%26c&from=bar",
    });
    expect(changedBrowserPreferences(store.get())).toEqual(["Search engine"]);
  });

  test("the custom URL is kept while another engine is chosen, so choosing Custom again restores it", () => {
    const storage = memory();
    const store = createBrowserPreferencesStore(storage);
    store.set({ searchEngine: "custom", customSearchUrl: "https://search.example/?q=%s" });
    store.set({ searchEngine: "google" });
    expect(currentSearchTemplate(store.get())).toBe("https://www.google.com/search?q=%s");
    expect(store.get().customSearchUrl).toBe("https://search.example/?q=%s");
    // Still not the default, though the engine is a named one: the reset beside the row clears both.
    expect(changedBrowserPreferences(store.get())).toEqual(["Search engine"]);
    store.set({ searchEngine: "custom" });
    expect(currentSearchTemplate(store.get())).toBe("https://search.example/?q=%s");
    store.reset(["searchEngine", "customSearchUrl"]);
    expect(store.get()).toEqual(DEFAULT_BROWSER_PREFERENCES);
    expect(createBrowserPreferencesStore(storage).get()).toEqual(DEFAULT_BROWSER_PREFERENCES);
  });

  test("a choice is written at once and read by a window opened later, and by one already open when storage says so", () => {
    const storage = memory();
    const here = createBrowserPreferencesStore(storage);
    const there = createBrowserPreferencesStore(storage);
    let heard = 0;
    there.subscribe(() => heard++);
    here.set({ searchEngine: "ecosia" });
    expect(JSON.parse(storage.values.get(BROWSER_PREFERENCES_KEY)!)).toEqual({
      ...STORED_DEFAULTS,
      searchEngine: "ecosia",
    });
    expect(there.get().searchEngine).toBe("duckduckgo");
    there.refresh();
    expect(there.get().searchEngine).toBe("ecosia");
    expect(heard).toBe(1);
    // Nothing changed: nobody is told again.
    there.refresh();
    here.set({ searchEngine: "ecosia" });
    expect(heard).toBe(1);
    expect(createBrowserPreferencesStore(storage).get().searchEngine).toBe("ecosia");
  });

  test("what is stored is read tolerantly: a wrong value takes its default and a newer build's fields are kept", () => {
    for (const text of [null, undefined, "", "not json", "[]", "7", '"text"'])
      expect(parseBrowserPreferences(text).preferences, String(text)).toEqual(DEFAULT_BROWSER_PREFERENCES);
    const read = (stored: unknown) => parseBrowserPreferences(JSON.stringify(stored)).preferences;
    expect(read({ searchEngine: "altavista", customSearchUrl: 7 })).toEqual(DEFAULT_BROWSER_PREFERENCES);
    expect(read({ searchEngine: "__proto__" }).searchEngine).toBe("duckduckgo");
    expect(read({ searchEngine: "kagi" })).toEqual({ ...DEFAULT_BROWSER_PREFERENCES, searchEngine: "kagi" });
    // Longer than Settings lets anyone type.
    expect(
      read({ customSearchUrl: `https://search.example/?q=%s&pad=${"x".repeat(CUSTOM_SEARCH_URL_MAX_LENGTH)}` })
        .customSearchUrl,
    ).toBe("");

    const storage = memory({
      [BROWSER_PREFERENCES_KEY]: JSON.stringify({
        version: 2,
        searchEngine: "bing",
        recordingFrameRate: 60,
      }),
    });
    const store = createBrowserPreferencesStore(storage);
    expect(store.get().searchEngine).toBe("bing");
    store.set({ searchEngine: "brave" });
    expect(JSON.parse(storage.values.get(BROWSER_PREFERENCES_KEY)!)).toEqual({
      ...STORED_DEFAULTS,
      recordingFrameRate: 60,
      searchEngine: "brave",
    });
    expect(JSON.parse(serializeBrowserPreferences(DEFAULT_BROWSER_PREFERENCES))).toEqual(STORED_DEFAULTS);
  });

  test("a new tab starts as Settings says: its size, its zoom and its colours (WEB-06)", () => {
    const storage = memory();
    const store = createBrowserPreferencesStore(storage);
    expect(store.get()).toMatchObject({
      defaultViewport: { kind: "fill" },
      defaultZoom: 1,
      defaultAppearance: "system",
    });
    const phone = presetViewport("iphone-se");
    store.set({ defaultViewport: phone, defaultZoom: 1.25, defaultAppearance: "dark" });
    expect(createBrowserPreferencesStore(storage).get()).toMatchObject({
      defaultViewport: { kind: "preset", preset: "iphone-se", width: 375, height: 667 },
      defaultZoom: 1.25,
      defaultAppearance: "dark",
    });
    expect(changedBrowserPreferences(store.get())).toEqual([
      "Default browser viewport",
      "Default browser zoom",
      "Default browser appearance",
    ]);
    // The same size again changes nothing, though it is another object.
    let heard = 0;
    store.subscribe(() => heard++);
    store.set({ defaultViewport: { ...phone } });
    expect(heard).toBe(0);
    // What is not a size, a zoom level or a scheme takes its default.
    const read = (stored: unknown) => parseBrowserPreferences(JSON.stringify(stored)).preferences;
    for (const defaultViewport of [
      { kind: "freeform", width: 100, height: 100 },
      { kind: "preset", preset: "nokia" },
      7,
    ])
      expect(read({ defaultViewport }).defaultViewport).toEqual({ kind: "fill" });
    for (const defaultZoom of [0, 1.01, 40, "1", null]) expect(read({ defaultZoom }).defaultZoom).toBe(1);
    expect(read({ defaultAppearance: "sepia" }).defaultAppearance).toBe("system");
    store.reset();
    expect(store.get()).toEqual(DEFAULT_BROWSER_PREFERENCES);
  });

  test("profiles are the default one, incognito and the user's own, each with a name of its own (WEB-06)", () => {
    const start = DEFAULT_BROWSER_PREFERENCES;
    expect(allProfiles(start).map((profile) => profile.name)).toEqual(["Default", "Incognito"]);
    // Incognito keeps nothing, so Settings does not list it and it is nobody's default.
    expect(keptProfiles(start).map((profile) => profile.id)).toEqual(["default"]);
    const first = withProfileAdded(start, "New profile", "profile-one")!;
    const second = withProfileAdded(first, "New profile", "profile-two")!;
    const third = withProfileAdded(second, "Default", "profile-three")!;
    expect(third.profiles.map((profile) => profile.name)).toEqual(["New profile", "New profile 2", "Default 2"]);
    expect(findProfile(third, "profile-two")).toEqual({ id: "profile-two", name: "New profile 2" });
    expect(findProfile(third, "incognito")?.name).toBe("Incognito");
    expect(findProfile(third, undefined)).toBeUndefined();
    // An id is made here, is new, and is one the native side takes for a directory's name.
    expect(newProfileId()).toMatch(/^profile-[0-9a-f-]{36}$/);
    for (const id of ["profile-one", "default", "incognito", "../etc", "Work", ""])
      expect(withProfileAdded(third, "Work", id), id).toBeNull();

    const renamed = withProfileRenamed(third, "profile-one", `  ${"w".repeat(PROFILE_NAME_MAX_LENGTH + 5)}  `);
    expect(renamed.profiles[0]!.name).toBe("w".repeat(PROFILE_NAME_MAX_LENGTH));
    expect(withProfileRenamed(third, "profile-one", "   ").profiles).toEqual(third.profiles);
    expect(withProfileRenamed(third, "default", "Mine").profiles).toEqual(third.profiles);

    let full: { profiles: readonly { id: string; name: string }[] } = start;
    for (let index = 0; index < PROFILE_MAX_COUNT; index += 1)
      full = withProfileAdded(full, "New profile", `profile-${index}`)!;
    expect(full.profiles).toHaveLength(PROFILE_MAX_COUNT);
    expect(withProfileAdded(full, "New profile", "profile-over")).toBeNull();
  });

  test("removing the profile new tabs open in leaves them the default one (WEB-06)", () => {
    const storage = memory();
    const store = createBrowserPreferencesStore(storage);
    const work = withProfileAdded(store.get(), "Work", "profile-work")!;
    store.set({ profiles: work.profiles, defaultProfileId: "profile-work" });
    const play = withProfileAdded(store.get(), "Play", "profile-play")!;
    store.set({ profiles: play.profiles });
    expect(changedBrowserPreferences(store.get())).toEqual(["Default browser profile"]);
    // Another profile's removal leaves the default alone.
    store.set(withProfileRemoved(store.get(), "profile-play"));
    expect(store.get()).toMatchObject({
      profiles: [{ id: "profile-work", name: "Work" }],
      defaultProfileId: "profile-work",
    });
    store.set(withProfileRemoved(store.get(), "profile-work"));
    expect(store.get()).toMatchObject({ profiles: [], defaultProfileId: "default" });
    expect(createBrowserPreferencesStore(storage).get()).toEqual(DEFAULT_BROWSER_PREFERENCES);
  });

  test("restoring the device's defaults keeps the profiles, which are logins rather than choices", () => {
    const store = createBrowserPreferencesStore(memory());
    const work = withProfileAdded(store.get(), "Work", "profile-work")!;
    store.set({ profiles: work.profiles, defaultProfileId: "profile-work", searchEngine: "kagi", defaultZoom: 2 });
    store.reset();
    expect(store.get()).toEqual({ ...DEFAULT_BROWSER_PREFERENCES, profiles: [{ id: "profile-work", name: "Work" }] });
  });

  test("stored profiles are read tolerantly: no made-up id, no repeat, no default that is gone", () => {
    const read = (stored: unknown) => parseBrowserPreferences(JSON.stringify(stored)).preferences;
    const stored = {
      profiles: [
        { id: "profile-a", name: "A" },
        { id: "profile-a", name: "Again" },
        { id: "default", name: "Mine" },
        { id: "incognito", name: "Hidden" },
        { id: "../../Library", name: "Up" },
        { id: "Profile-B", name: "Capital" },
        { id: "profile-c", name: "   " },
        { id: "profile-d", name: "d".repeat(PROFILE_NAME_MAX_LENGTH + 1) },
        { id: 7, name: "Seven" },
        "profile-e",
        { id: "profile-f", name: "F" },
      ],
    };
    expect(read(stored).profiles).toEqual([
      { id: "profile-a", name: "A" },
      { id: "profile-f", name: "F" },
    ]);
    expect(read({ ...stored, defaultProfileId: "profile-f" }).defaultProfileId).toBe("profile-f");
    for (const defaultProfileId of ["profile-gone", "incognito", "../../Library", 7])
      expect(read({ ...stored, defaultProfileId }).defaultProfileId).toBe("default");
    expect(read({ profiles: "none" }).profiles).toEqual([]);
    const many = Array.from({ length: PROFILE_MAX_COUNT + 6 }, (_, index) => ({
      id: `profile-${index}`,
      name: `P${index}`,
    }));
    expect(read({ profiles: many }).profiles).toHaveLength(PROFILE_MAX_COUNT);
  });

  test("storage that refuses keeps the choice for this run", () => {
    const refusing = {
      getItem: () => {
        throw new Error("denied");
      },
      setItem: () => {
        throw new Error("denied");
      },
      removeItem: () => undefined,
    };
    const store = createBrowserPreferencesStore(refusing);
    expect(store.get()).toEqual(DEFAULT_BROWSER_PREFERENCES);
    store.set({ searchEngine: "google" });
    expect(store.get().searchEngine).toBe("google");
    expect(createBrowserPreferencesStore(null).get()).toEqual(DEFAULT_BROWSER_PREFERENCES);
  });
});

test("WEB-12 floating preview defaults on and only a boolean false disables it", () => {
  const storage = memory();
  const store = createBrowserPreferencesStore(storage);
  expect(store.get().browserAutoShowFloatingPreview).toBe(true);
  store.set({ browserAutoShowFloatingPreview: false });
  expect(createBrowserPreferencesStore(storage).get().browserAutoShowFloatingPreview).toBe(false);
  expect(changedBrowserPreferences(store.get())).toEqual(["Floating browser preview"]);
  store.reset(["browserAutoShowFloatingPreview"]);
  expect(store.get().browserAutoShowFloatingPreview).toBe(true);
  expect(
    parseBrowserPreferences('{"browserAutoShowFloatingPreview":"false"}').preferences.browserAutoShowFloatingPreview,
  ).toBe(true);
});

test("remembers recording choices on this device and ignores malformed values", () => {
  const storage = memory();
  const store = createBrowserPreferencesStore(storage);
  store.set({
    browserRecordingFrameRate: 60,
    browserRecordingShowKeyPresses: true,
    browserRecordingShowMousePresses: true,
  });
  expect(createBrowserPreferencesStore(storage).get()).toMatchObject({
    browserRecordingFrameRate: 60,
    browserRecordingShowKeyPresses: true,
    browserRecordingShowMousePresses: true,
  });
  store.reset();
  expect(store.get()).toEqual(DEFAULT_BROWSER_PREFERENCES);
  expect(
    parseBrowserPreferences('{"browserRecordingShowKeyPresses":"true","browserRecordingFrameRate":999}').preferences,
  ).toEqual(DEFAULT_BROWSER_PREFERENCES);
});
