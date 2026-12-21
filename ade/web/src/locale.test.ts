import { describe, expect, test } from "vitest";
import {
  DEFAULT_LOCALE,
  formatTimestamp,
  localeFromSettingsLanguage,
  nativeLanguageName,
  resolveLanguage,
  resolveLocaleSelection,
  settingsLanguageFromLocale,
  SUPPORTED_LOCALES,
  SYSTEM_LANGUAGE,
  trackSystemLanguage,
} from "./locale";

describe("languages", () => {
  test("the eleven languages of T3 Code are offered, each under its own name", () => {
    expect([...SUPPORTED_LOCALES]).toEqual(["en", "de", "es", "fr", "ja", "ko", "pl", "pt-BR", "ru", "sv", "zh"]);
    expect(SUPPORTED_LOCALES.map(nativeLanguageName)).toEqual([
      "English",
      "Deutsch",
      "Español",
      "Français",
      "日本語",
      "한국어",
      "Polski",
      "Português (Brasil)",
      "Русский",
      "Svenska",
      "中文（简体）",
    ]);
  });

  test("a chosen language wins over the system's", () => {
    expect(resolveLocaleSelection("pl", ["de-DE"], SUPPORTED_LOCALES, DEFAULT_LOCALE)).toEqual({
      catalogLocale: "pl",
      formattingLocale: "pl",
    });
  });

  test("system follows the first system language with a catalog and keeps its region for formats", () => {
    expect(
      resolveLocaleSelection(SYSTEM_LANGUAGE, ["nb-NO", "pt_BR", "en-US"], SUPPORTED_LOCALES, DEFAULT_LOCALE),
    ).toEqual({ catalogLocale: "pt-BR", formattingLocale: "pt-BR" });
    expect(resolveLocaleSelection(SYSTEM_LANGUAGE, ["de-AT-u-nu-latn"], SUPPORTED_LOCALES, DEFAULT_LOCALE)).toEqual({
      catalogLocale: "de",
      formattingLocale: "de-AT-u-nu-latn",
    });
  });

  test("Traditional Chinese does not fall onto the Simplified catalog", () => {
    expect(
      resolveLocaleSelection(SYSTEM_LANGUAGE, ["zh-TW", "ja"], SUPPORTED_LOCALES, DEFAULT_LOCALE).catalogLocale,
    ).toBe("ja");
    expect(resolveLocaleSelection(SYSTEM_LANGUAGE, ["zh-CN"], SUPPORTED_LOCALES, DEFAULT_LOCALE).catalogLocale).toBe(
      "zh",
    );
  });

  test("a code this build does not know, as after a downgrade, follows the system and then English", () => {
    expect(resolveLocaleSelection("tlh", ["sv-SE"], SUPPORTED_LOCALES, DEFAULT_LOCALE).catalogLocale).toBe("sv");
    expect(resolveLocaleSelection("tlh", [], SUPPORTED_LOCALES, DEFAULT_LOCALE)).toEqual({
      catalogLocale: "en",
      formattingLocale: "en",
    });
  });

  test("a device without a choice of its own speaks the language settings.json names", () => {
    expect(resolveLanguage(null, "polish", ["de-DE"])).toMatchObject({ language: "pl", catalogLocale: "pl" });
    expect(resolveLanguage(null, "english", ["pl-PL"])).toMatchObject({ language: "en", catalogLocale: "en" });
    expect(resolveLanguage(null, undefined, ["pl-PL"])).toMatchObject({ language: "en", catalogLocale: "en" });
    expect(resolveLanguage("system", "english", ["pl-PL"])).toMatchObject({ language: "system", catalogLocale: "pl" });
    expect(resolveLanguage("ja", "polish", ["pl-PL"])).toMatchObject({ language: "ja", catalogLocale: "ja" });
  });

  test("only English and Polish have a value in settings.json, so no other code is ever written there", () => {
    expect(localeFromSettingsLanguage("polish")).toBe("pl");
    expect(localeFromSettingsLanguage("english")).toBe("en");
    expect(localeFromSettingsLanguage("klingon")).toBeNull();
    expect(settingsLanguageFromLocale("pl")).toBe("polish");
    expect(settingsLanguageFromLocale("en")).toBe("english");
    for (const locale of SUPPORTED_LOCALES.filter((code) => code !== "en" && code !== "pl"))
      expect(settingsLanguageFromLocale(locale), locale).toBeNull();
    expect(settingsLanguageFromLocale(SYSTEM_LANGUAGE)).toBeNull();
  });

  test("system mode hears the system language change and stops when asked", () => {
    const target = new EventTarget();
    let languages = ["en-US"];
    const seen: string[][] = [];
    const stop = trackSystemLanguage(
      (next) => seen.push([...next]),
      target,
      () => languages,
    );
    languages = ["pl-PL", "en-US"];
    target.dispatchEvent(new Event("languagechange"));
    stop();
    languages = ["de-DE"];
    target.dispatchEvent(new Event("languagechange"));
    expect(seen).toEqual([["pl-PL", "en-US"]]);
  });
});

describe("time format", () => {
  const afternoon = new Date(2026, 11, 20, 17, 5, 9);

  test("12-hour and 24-hour override the locale's clock", () => {
    expect(formatTimestamp(afternoon, "24-hour", "en-US")).toBe("17:05");
    expect(formatTimestamp(afternoon, "12-hour", "en-US")).toMatch(/^5:05\sPM$/);
    expect(formatTimestamp(afternoon, "12-hour", "pl")).toMatch(/^5:05\s/);
    expect(formatTimestamp(afternoon, "24-hour", "en-US", { seconds: true })).toBe("17:05:09");
  });

  test("the system default follows the locale's own clock", () => {
    expect(formatTimestamp(afternoon, "locale", "pl")).toBe("17:05");
    expect(formatTimestamp(afternoon, "locale", "en-US")).toMatch(/^5:05\sPM$/);
  });

  test("a locale tag the runtime rejects formats with the host's instead of throwing", () => {
    expect(formatTimestamp(afternoon, "24-hour", "not a tag")).toBe("17:05");
  });
});
