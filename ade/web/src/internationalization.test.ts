import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, test } from "vitest";
import {
  createLocaleStore,
  interpolate,
  loadCatalog,
  placeholders,
  translateWith,
  type Catalog,
} from "./internationalization";
import { SUPPORTED_LOCALES } from "./locale";
import { createDevicePreferencesStore } from "./settings-store";

const here = import.meta.dirname;

/**
 * Every source string the settings and the diagnostics pages and the keybindings editor mark for translation: the
 * first argument of `t(…)` and `msg(…)`.
 */
function sources(): Set<string> {
  const found = new Set<string>();
  const files = readdirSync(here).filter(
    (file) =>
      /^(settings-|appearance-themes-panel|automations-workflows|automations-tasks|agent-defaults|agent-account|tool-settings-|sidebar-layout-editor|usage-credits|usage-hub|environment-page|host-pressure|composer-controls|composer-paste-preview|rewind-picker|parallel-models|child-approvals|child-sessions|voice-settings|microphone-tests|cli-custom-providers|internationalization|locale|broadcast|diagnostics|keys-settings|browser-settings|browser-comment|browser-recording|desktop-frontend|browser-views|floating-browser|palette|managed-policy|chatgpt-plan|provider-limits|read-aloud|browser-agent-strip|browser-import|desktop-links|desktop-shell|linked-hosts-views|update-|environment-job|host-queue).*\.tsx?$/.test(
        file,
      ) && !/\.test\.tsx?$/.test(file),
  );
  for (const file of files) {
    const text = readFileSync(join(here, file), "utf8");
    for (const match of text.matchAll(/\b(?:t|msg)\(\s*"((?:[^"\\]|\\.)*)"/g)) found.add(JSON.parse(`"${match[1]}"`));
  }
  return found;
}

const translated = (catalog: Catalog) => Object.keys(catalog).filter((key) => !key.startsWith("_"));

describe("messages", () => {
  test("values fill the named places of a message, and a place without a value stays visible", () => {
    expect(interpolate("Reset {title} to default", { title: "Language" })).toBe("Reset Language to default");
    expect(interpolate("{enabled} of {total} on", { enabled: 2, total: 3 })).toBe("2 of 3 on");
    expect(interpolate("Inherited from {environment}")).toBe("Inherited from {environment}");
    expect(placeholders("{enabled} of {total} on")).toEqual(["enabled", "total"]);
  });

  test("a message without a translation reads in English, never as a key or an empty string", () => {
    const catalog: Catalog = { Language: "Język", "Reset {title} to default": "Przywróć domyślne: {title}", Empty: "" };
    expect(translateWith(catalog, "Language")).toBe("Język");
    expect(translateWith(catalog, "Reset {title} to default", { title: "Język" })).toBe("Przywróć domyślne: Język");
    expect(translateWith(catalog, "Time format")).toBe("Time format");
    expect(translateWith(catalog, "Empty")).toBe("Empty");
    expect(translateWith(null, "Language")).toBe("Language");
  });
});

describe("catalogs", () => {
  test("the page marks its text for translation", () => {
    const marked = sources();
    for (const expected of [
      "Search settings",
      "No settings found",
      "Applying settings for",
      "Language",
      "Time format",
      "Navigation entries",
      "Broadcast mode",
      "Labs features are not stable",
      "I understand",
      "Go back",
      "Advanced",
      "Open source licenses",
    ])
      expect(marked.has(expected), expected).toBe(true);
  });

  test("the keybindings editor marks its text too, and what it translates from its model is marked for it", () => {
    const marked = sources();
    for (const expected of [
      "Keybindings",
      "Search keybindings",
      "Add keybinding",
      "Press shortcut",
      "No keybindings match your search.",
      // A group's name and a condition's error reach the editor from its model.
      "Preview & diff",
      "Use variables with !, &&, ||, and parentheses.",
    ])
      expect(marked.has(expected), expected).toBe(true);
  });

  test("Polish has every message, as ADE's second language", async () => {
    const polish = await loadCatalog("pl");
    const missing = [...sources()].filter((source) => !polish[source]);
    expect(missing).toEqual([]);
  });

  test("every language of T3 Code has a catalog whose messages the page uses, with the same named places", async () => {
    const marked = sources();
    for (const locale of SUPPORTED_LOCALES.filter((code) => code !== "en")) {
      const catalog = await loadCatalog(locale);
      const keys = translated(catalog);
      expect(keys.length, locale).toBeGreaterThan(20);
      expect(
        keys.filter((key) => !marked.has(key)),
        `${locale}: stale messages`,
      ).toEqual([]);
      for (const key of keys)
        expect(placeholders(catalog[key]!).toSorted(), `${locale}: ${key}`).toEqual(placeholders(key).toSorted());
      expect(catalog._source, locale).toMatch(/T3 Code.*MIT/);
    }
  });

  test("the words T3 Code's translators chose are kept", async () => {
    expect((await loadCatalog("pl"))["Search settings"]).toBe("Szukaj w ustawieniach");
    expect((await loadCatalog("de"))["Language"]).toBe("Sprache");
    expect((await loadCatalog("ja"))["Settings"]).toBe("設定");
    expect((await loadCatalog("pl"))["Keybindings"]).toBe("Skróty klawiszowe");
    expect((await loadCatalog("de"))["Add keybinding"]).toBe("Tastenkürzel hinzufügen");
    expect((await loadCatalog("pl"))["Response streaming"]).toBe("Streamowanie odpowiedzi");
    expect((await loadCatalog("de"))["Word wrap"]).toBe("Zeilenumbruch");
    expect((await loadCatalog("ja"))["Open threads at your last message"]).toBeTruthy();
    // A mode only ADE has reads in English where T3 Code's translators had nothing to translate, and in Polish here.
    expect((await loadCatalog("de"))["Show text as it arrives"]).toBeUndefined();
    expect((await loadCatalog("pl"))["Show text as it arrives"]).toBe("Pokazuj tekst na bieżąco");
  });

  test("every catalog says what automatic detection of the spoken language costs", async () => {
    const cost =
      "The language whisper listens for. Automatic detection takes about 0.2 s longer and can misread a clip of a second or two.";
    expect(sources()).toContain(cost);
    for (const locale of SUPPORTED_LOCALES.filter((code) => code !== "en"))
      expect((await loadCatalog(locale))[cost], locale).toMatch(/0[.,]2/);
  });

  test("English needs no catalog", async () => {
    expect(translated(await loadCatalog("en"))).toEqual([]);
  });
});

describe("the active language", () => {
  const memory = () => {
    const values = new Map<string, string>();
    return {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => void values.set(key, value),
      removeItem: (key: string) => void values.delete(key),
    };
  };
  const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

  function fixture(options: { languages?: string[]; fail?: string[] } = {}) {
    const preferences = createDevicePreferencesStore(memory());
    const target = new EventTarget();
    const system = { languages: options.languages ?? ["en-US"] };
    const loaded: string[] = [];
    const store = createLocaleStore({
      preferences,
      target,
      systemLanguages: () => system.languages,
      load: async (locale) => {
        loaded.push(locale);
        if (options.fail?.includes(locale)) throw new Error("offline");
        return { Language: `Language in ${locale}` };
      },
    });
    return { preferences, target, system, loaded, store };
  }

  test("starts in English without loading anything", () => {
    const { store, loaded } = fixture({ languages: ["pl-PL"] });
    expect(store.get()).toMatchObject({ language: "en", catalogLocale: "en" });
    expect(store.get().translate("Language")).toBe("Language");
    expect(loaded).toEqual([]);
  });

  test("choosing a language switches in place once its catalog arrives, and keeps the other preferences", async () => {
    const { store, preferences, loaded } = fixture();
    preferences.set({ timestampFormat: "24-hour", broadcastMode: true });
    let heard = 0;
    store.subscribe(() => heard++);
    preferences.set({ language: "pl" });
    // Until the catalog is here the text stays readable English.
    expect(store.get().translate("Language")).toBe("Language");
    await settled();
    expect(store.get()).toMatchObject({ language: "pl", catalogLocale: "pl", formattingLocale: "pl" });
    expect(store.get().translate("Language")).toBe("Language in pl");
    expect(loaded).toEqual(["pl"]);
    expect(heard).toBeGreaterThan(0);
    expect(preferences.get()).toMatchObject({ timestampFormat: "24-hour", broadcastMode: true });
  });

  test("a device without its own choice follows settings.json, and its own choice then wins", async () => {
    const { store, preferences } = fixture();
    store.setSettingsLanguage("polish");
    await settled();
    expect(store.get().catalogLocale).toBe("pl");
    preferences.set({ language: "de" });
    await settled();
    expect(store.get().catalogLocale).toBe("de");
    preferences.reset(["language"]);
    await settled();
    expect(store.get().catalogLocale).toBe("pl");
  });

  test("system mode follows the system language when it changes", async () => {
    const { store, preferences, target, system } = fixture({ languages: ["sv-SE"] });
    preferences.set({ language: "system" });
    await settled();
    expect(store.get()).toMatchObject({ catalogLocale: "sv", formattingLocale: "sv-SE" });
    system.languages = ["ja-JP"];
    target.dispatchEvent(new Event("languagechange"));
    await settled();
    expect(store.get()).toMatchObject({ language: "system", catalogLocale: "ja", formattingLocale: "ja-JP" });
    // A chosen language no longer listens to the system.
    preferences.set({ language: "en" });
    system.languages = ["ko-KR"];
    target.dispatchEvent(new Event("languagechange"));
    await settled();
    expect(store.get().catalogLocale).toBe("en");
  });

  test("an unknown code or a catalog that fails to load leaves the page in readable English", async () => {
    const unknown = fixture({ languages: [] });
    unknown.preferences.set({ language: "tlh" });
    await settled();
    expect(unknown.store.get()).toMatchObject({ catalogLocale: "en" });
    expect(unknown.store.get().translate("Language")).toBe("Language");

    const offline = fixture({ fail: ["fr"] });
    offline.preferences.set({ language: "fr" });
    await settled();
    expect(offline.store.get().catalogLocale).toBe("fr");
    expect(offline.store.get().translate("Language")).toBe("Language");
  });

  test("the catalog of a language left behind does not overwrite the one chosen after it", async () => {
    const preferences = createDevicePreferencesStore(memory());
    const waiting = new Map<string, (catalog: Catalog) => void>();
    const store = createLocaleStore({
      preferences,
      target: new EventTarget(),
      systemLanguages: () => [],
      load: (locale) => new Promise((resolve) => waiting.set(locale, resolve)),
    });
    preferences.set({ language: "de" });
    preferences.set({ language: "pl" });
    waiting.get("pl")!({ Language: "Język" });
    await settled();
    waiting.get("de")!({ Language: "Sprache" });
    await settled();
    expect(store.get().translate("Language")).toBe("Język");
  });
});
