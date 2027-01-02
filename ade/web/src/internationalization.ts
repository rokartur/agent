// The settings' text in the active language. English is the source: a message is its English text, with `{name}`
// where a value goes, and a catalog maps it to one language. Catalogs load on demand and a message without a
// translation reads in English, so a missing or late catalog never shows a key. The catalogs in `locale-*.json` take
// their translations from T3 Code where the message is T3 Code's (see `_source` in each file).
import { useSyncExternalStore } from "react";
import {
  DEFAULT_LOCALE,
  formatTimestamp,
  resolveLanguage,
  systemLanguages,
  trackSystemLanguage,
  type LocaleCode,
} from "./locale";
import { devicePreferences, type DevicePreferencesStore, type TimestampFormat } from "./settings-store";

export type Catalog = Readonly<Record<string, string>>;
export type MessageValues = Readonly<Record<string, string | number>>;
export type Translate = (source: string, values?: MessageValues) => string;

/** Marks a message kept in data (a section title, a search term) for translation where it is shown. */
export const msg = (source: string) => source;

/** The named places of a message, in order. */
export function placeholders(message: string): string[] {
  return [...message.matchAll(/\{([A-Za-z][A-Za-z0-9]*)\}/g)].map((match) => match[1]!);
}

export function interpolate(message: string, values?: MessageValues): string {
  if (!values) return message;
  return message.replace(/\{([A-Za-z][A-Za-z0-9]*)\}/g, (place, name: string) =>
    Object.hasOwn(values, name) ? String(values[name]) : place,
  );
}

/** An English word that other languages split in two says which it is after a bar: "Archive|button" is the action and
 * "Archive" the place. A catalog without the first uses the second, and English drops the bar. */
export function translateWith(catalog: Catalog | null | undefined, source: string, values?: MessageValues): string {
  const find = (key: string) => (catalog && Object.hasOwn(catalog, key) ? catalog[key] : undefined);
  const plain = source.replace(/\|[a-z]+$/, "");
  return interpolate(find(source) || find(plain) || plain, values);
}

const loaders: Readonly<Record<Exclude<LocaleCode, "en">, () => Promise<{ default: Catalog }>>> = {
  de: () => import("./locale-de.json"),
  es: () => import("./locale-es.json"),
  fr: () => import("./locale-fr.json"),
  ja: () => import("./locale-ja.json"),
  ko: () => import("./locale-ko.json"),
  pl: () => import("./locale-pl.json"),
  "pt-BR": () => import("./locale-pt-BR.json"),
  ru: () => import("./locale-ru.json"),
  sv: () => import("./locale-sv.json"),
  zh: () => import("./locale-zh.json"),
};

const EMPTY: Catalog = Object.freeze({});

/** The catalog of `locale`; English has none to load. */
export async function loadCatalog(locale: LocaleCode): Promise<Catalog> {
  if (locale === DEFAULT_LOCALE) return EMPTY;
  return (await loaders[locale]()).default;
}

export interface LocaleState {
  /** What the language row shows as chosen: "system" or a locale code. */
  readonly language: string;
  readonly catalogLocale: LocaleCode;
  /** The tag dates and numbers format with: the system's own regional tag in system mode. */
  readonly formattingLocale: string;
  readonly timestampFormat: TimestampFormat;
  readonly translate: Translate;
  /** A time of day in the chosen clock and language. */
  readonly time: (date: Date, options?: { seconds?: boolean }) => string;
}

export interface LocaleStore {
  get(): LocaleState;
  subscribe(listener: () => void): () => void;
  /** What `Settings.language` says, for a device that has not chosen a language of its own. */
  setSettingsLanguage(value: unknown): void;
  dispose(): void;
}

export function createLocaleStore(options: {
  preferences: DevicePreferencesStore;
  load?: (locale: LocaleCode) => Promise<Catalog>;
  systemLanguages?: () => readonly string[];
  target?: EventTarget;
}): LocaleStore {
  const { preferences } = options;
  const load = options.load ?? loadCatalog;
  const languages = options.systemLanguages ?? systemLanguages;
  const listeners = new Set<() => void>();
  const catalogs = new Map<LocaleCode, Catalog>([[DEFAULT_LOCALE, EMPTY]]);
  let settingsLanguage: unknown;
  let state = build();

  function build(): LocaleState {
    const device = preferences.get();
    const resolved = resolveLanguage(device.language, settingsLanguage, languages());
    const catalog = catalogs.get(resolved.catalogLocale) ?? null;
    return {
      ...resolved,
      timestampFormat: device.timestampFormat,
      translate: (source, values) => translateWith(catalog, source, values),
      time: (date, timeOptions) =>
        formatTimestamp(date, device.timestampFormat, resolved.formattingLocale, timeOptions),
    };
  }

  function publish() {
    state = build();
    for (const listener of listeners) listener();
  }

  const loading = new Set<LocaleCode>();

  function fetchCatalog() {
    const wanted = state.catalogLocale;
    if (catalogs.has(wanted) || loading.has(wanted)) return;
    loading.add(wanted);
    void load(wanted).then(
      (catalog) => {
        loading.delete(wanted);
        catalogs.set(wanted, catalog);
        // A language chosen meanwhile keeps its own text; this catalog waits in case it is chosen again.
        if (state.catalogLocale === wanted) publish();
      },
      () => {
        // The text stays English; the next change of language or preference tries once more.
        loading.delete(wanted);
      },
    );
  }

  function refresh() {
    publish();
    fetchCatalog();
  }

  // A language stored by an earlier run needs its catalog before the first change.
  fetchCatalog();
  const stopPreferences = preferences.subscribe(refresh);
  const stopSystem = trackSystemLanguage(refresh, options.target, languages);
  return {
    get: () => state,
    subscribe(listener) {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    setSettingsLanguage(value) {
      if (value === settingsLanguage) return;
      settingsLanguage = value;
      refresh();
    },
    dispose() {
      stopPreferences();
      stopSystem();
      listeners.clear();
    },
  };
}

/** This window's language. */
export const localeStore = createLocaleStore({ preferences: devicePreferences });

/** The active language outside a component, as in the text of an error. */
export const translate: Translate = (source, values) => localeStore.get().translate(source, values);

export function useLocale(): LocaleState {
  return useSyncExternalStore(localeStore.subscribe, localeStore.get, localeStore.get);
}

/** The translate function of the active language: a message's English text and its values in, the text to show out. */
export function useTranslation(): Translate {
  return useLocale().translate;
}
