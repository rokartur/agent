// Which language and clock the window uses. The resolution is adapted from T3 Code, packages/client-runtime/src/locales.ts
// and apps/web/src/timestampFormat.ts at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import type { TimestampFormat } from "./settings-store";

export const SYSTEM_LANGUAGE = "system";
export const DEFAULT_LOCALE = "en";
/** The languages T3 Code ships a catalog for; English is the source. */
export const SUPPORTED_LOCALES = ["en", "de", "es", "fr", "ja", "ko", "pl", "pt-BR", "ru", "sv", "zh"] as const;
export type LocaleCode = (typeof SUPPORTED_LOCALES)[number];

// Shown in their own language so a user can find theirs from any UI language.
const NATIVE_LANGUAGE_NAMES: Readonly<Record<string, string>> = {
  en: "English",
  de: "Deutsch",
  es: "Español",
  fr: "Français",
  ja: "日本語",
  ko: "한국어",
  pl: "Polski",
  "pt-BR": "Português (Brasil)",
  ru: "Русский",
  sv: "Svenska",
  zh: "中文（简体）",
};

export function nativeLanguageName(locale: string): string {
  return NATIVE_LANGUAGE_NAMES[locale] ?? locale;
}

// Our `zh` is Simplified, so Traditional tags only match an exact locale.
const TRADITIONAL_CHINESE = /^zh-(hant|tw|hk|mo)\b/;

function matchSupportedLocale(tag: string, supported: ReadonlyArray<string>): string | undefined {
  const normalized = tag.trim().toLowerCase().replaceAll("_", "-");
  const language = normalized.split("-")[0];
  // BCP 47 extensions (`-u-nu-latn`, `-x-…`) start at a single-character subtag.
  const base = normalized.split(/-[0-9a-z](?=-|$)/)[0];
  const exact = supported.find((locale) => {
    const candidate = locale.toLowerCase();
    return candidate === normalized || candidate === base;
  });
  if (exact || TRADITIONAL_CHINESE.test(normalized)) return exact;
  return supported.find((locale) => locale.toLowerCase() === language);
}

/** Keep the matching system tag for regional formats while loading a supported catalog. */
export function resolveLocaleSelection<Locale extends string>(
  language: string,
  systemLocales: ReadonlyArray<string>,
  supported: ReadonlyArray<Locale>,
  fallback: Locale,
): { readonly catalogLocale: Locale; readonly formattingLocale: string } {
  const chosen = supported.find((locale) => locale === language);
  if (chosen) return { catalogLocale: chosen, formattingLocale: chosen };
  for (const tag of systemLocales) {
    const match = matchSupportedLocale(tag, supported) as Locale | undefined;
    if (match) return { catalogLocale: match, formattingLocale: tag.trim().replaceAll("_", "-") };
  }
  return { catalogLocale: fallback, formattingLocale: fallback };
}

/** `Settings.language` in settings.json has two values, shared with the CLI and the gpui ADE. */
export type SettingsLanguage = "english" | "polish";

export function localeFromSettingsLanguage(value: unknown): LocaleCode | null {
  return value === "polish" ? "pl" : value === "english" ? "en" : null;
}

/** The value settings.json takes for `locale`, or null when it has none: the choice then stays on this device. */
export function settingsLanguageFromLocale(locale: string): SettingsLanguage | null {
  return locale === "pl" ? "polish" : locale === "en" ? "english" : null;
}

export interface ResolvedLanguage {
  /** What the language row shows as chosen: "system" or a locale code. */
  readonly language: string;
  readonly catalogLocale: LocaleCode;
  readonly formattingLocale: string;
}

/**
 * The language in effect. A device that chose one uses it ("system" follows the system's languages, as an unknown
 * code does); a device that never chose speaks the language settings.json names, English by default.
 */
export function resolveLanguage(
  devicePreference: string | null,
  settingsLanguage: unknown,
  systemLocales: ReadonlyArray<string>,
): ResolvedLanguage {
  const language = devicePreference ?? localeFromSettingsLanguage(settingsLanguage) ?? DEFAULT_LOCALE;
  return { language, ...resolveLocaleSelection(language, systemLocales, SUPPORTED_LOCALES, DEFAULT_LOCALE) };
}

/** The system's languages, most preferred first. */
export function systemLanguages(): readonly string[] {
  if (typeof navigator === "undefined") return [];
  return navigator.languages?.length ? navigator.languages : navigator.language ? [navigator.language] : [];
}

/** Calls `changed` with the system's languages whenever the system changes them. Returns how to stop. */
export function trackSystemLanguage(
  changed: (languages: readonly string[]) => void,
  target: EventTarget | undefined = typeof window === "undefined" ? undefined : window,
  read: () => readonly string[] = systemLanguages,
): () => void {
  if (!target) return () => undefined;
  const listener = () => changed(read());
  target.addEventListener("languagechange", listener);
  return () => target.removeEventListener("languagechange", listener);
}

function validLocale(locale: string | undefined): string | undefined {
  const tag = locale?.trim();
  if (!tag) return undefined;
  try {
    // Reject structurally invalid tags; let ICU fall back for valid tags it lacks data for.
    Intl.DateTimeFormat.supportedLocalesOf([tag]);
    return tag;
  } catch {
    return undefined;
  }
}

/** A time of day in the chosen clock: the locale's own, or 12-hour or 24-hour over it. */
export function formatTimestamp(
  date: Date,
  format: TimestampFormat,
  locale?: string,
  options: { seconds?: boolean } = {},
): string {
  return new Intl.DateTimeFormat(validLocale(locale), {
    hour: "numeric",
    minute: "2-digit",
    ...(options.seconds ? { second: "2-digit" } : {}),
    ...(format === "locale" ? {} : { hour12: format === "12-hour" }),
  }).format(date);
}
