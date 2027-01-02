// The state behind the appearance page (T3-143/144/145): the committed settings and themes, a preview shown on top of
// them, the undo history, and the storage they are written to. It knows nothing of the document: `apply` is given
// what to show, so a test runs it with a fake storage and a recording `apply`.
import { sanitizeCss } from "./appearance-css";
import {
  DEFAULT_SETTINGS,
  STORAGE_KEY,
  normalizeSettings,
  readStored,
  resolveEffective,
  sameSettings,
  writeStored,
  type Env,
  type Settings,
  type StoredStatus,
} from "./appearance-model";
import { translate } from "./internationalization";
import {
  BUILTIN_THEMES,
  DEFAULT_THEME_ID,
  KIT_TOKENS,
  THEME_LIMITS,
  freshIdentity,
  isThemeColor,
  isThemeName,
  readPublishedTheme,
  supportsMode,
  type Mode,
  type Palette,
  type Theme,
} from "./appearance-themes";

export type Result = { ok: true } | { ok: false; error: string };
export type ResultWithId = { ok: true; id: string } | { ok: false; error: string };

export type State = {
  /** The committed settings; a preview is not in them. */
  settings: Settings;
  /** The user's own themes; the built-ins are `BUILTIN_THEMES`. */
  themes: Theme[];
  /** The themes published for this computer, less those with the id of one of the user's own. */
  published: Theme[];
  /** Files in the themes folder that are not used, each with the reason. */
  publishedProblems: string[];
  status: StoredStatus;
  /** Why the last write did not reach the storage, or null. */
  saveError: string | null;
  canUndo: boolean;
  canRedo: boolean;
  preview: Partial<Settings> | null;
  /** The theme being edited, with the colors typed so far, shown but not saved. */
  editPreview: Theme | null;
  /** The settings as shown: the committed ones under the preview. */
  shown: Settings;
  /** The cleaned CSS of the theme in use, or "" while custom CSS is not allowed. */
  activeCss: string;
};

/** What the document is to show. */
export type View = {
  settings: Settings;
  themes: Theme[];
  preview: boolean;
  activeCss: string;
  env: Env;
};

type Snapshot = { settings: Settings; themes: Theme[] };
const HISTORY = 50;

export type StoreOptions = {
  storage: Pick<Storage, "getItem" | "setItem"> | null;
  env: () => Env;
  apply: (view: View) => void;
};

export const allThemes = (custom: readonly Theme[]): Theme[] => [...BUILTIN_THEMES, ...custom];
/** Every theme there is to choose from. */
export const knownThemes = (state: Pick<State, "published" | "themes">): Theme[] =>
  allThemes([...state.published, ...state.themes]);

/** What `themes.rs` answers: the themes published for this computer and what was last set for its windows. */
export type Published = {
  themes: { id: string; text: string; background: string | null }[];
  selection: { theme: string | null; themeSetAt: number; appearance: string | null; appearanceSetAt: number };
  skipped: string[];
};

/** The published themes as last read, so the first paint has them, and which sets this device has taken. */
export const PUBLISHED_KEY = "agent.published-themes.v1";
export const TAKEN_KEY = "agent.published-themes-taken.v1";
type Taken = { theme?: string; appearance?: string };

/** What a copy of a built-in or published theme takes with it. */
const ownPart = ({ builtin: _builtin, published: _published, background: _background, ...rest }: Theme) => rest;

/** Whether two previews ask for the same thing. */
const samePatch = (a: Partial<Settings> | null, b: Partial<Settings> | null) => {
  if (a === b) return true;
  if (!a || !b) return false;
  const keys = Object.keys(a) as (keyof Settings)[];
  return keys.length === Object.keys(b).length && keys.every((key) => a[key] === b[key]);
};

export function createAppearanceStore(options: StoreOptions) {
  let committed: Snapshot = { settings: DEFAULT_SETTINGS, themes: [] };
  let status: StoredStatus = "empty";
  let extra: Record<string, unknown> = {};
  let saveError: string | null = null;
  let past: Snapshot[] = [];
  let future: Snapshot[] = [];
  let preview: Partial<Settings> | null = null;
  let editPreview: Theme | null = null;
  let editMode: Mode = "light";
  let published: Theme[] = [];
  let publishedFiles = "";
  let publishedProblems: string[] = [];
  let taken: Taken = {};
  let state: State;
  const listeners = new Set<() => void>();

  /** A slot holds a theme only if there is one with a palette for its mode; otherwise it holds the default. */
  const fitSlots = (settings: Settings, themes: readonly Theme[]): Settings => {
    const all = allThemes([...published, ...themes]);
    const fit = (id: string, mode: Mode) =>
      all.some((theme) => theme.id === id && supportsMode(theme, mode)) ? id : DEFAULT_THEME_ID;
    const lightTheme = fit(settings.lightTheme, "light");
    const darkTheme = fit(settings.darkTheme, "dark");
    return lightTheme === settings.lightTheme && darkTheme === settings.darkTheme
      ? settings
      : { ...settings, lightTheme, darkTheme };
  };

  /** The user's themes with the one being edited as typed so far; a built-in being edited comes after its original. */
  const visibleThemes = (): Theme[] => {
    if (!editPreview) return committed.themes;
    const typed = editPreview;
    const own = committed.themes.find((theme) => theme.id === typed.id);
    // Only the palette being typed is the preview's; everything else (its CSS too) is what is saved right now.
    const shown: Theme = own ? { ...own, [editMode]: typed[editMode] } : typed;
    return own
      ? committed.themes.map((theme) => (theme.id === shown.id ? shown : theme))
      : [...committed.themes, shown];
  };

  const compute = (): State => {
    const visible = visibleThemes();
    // A theme being edited shows its own accent, or typing one would change nothing on screen.
    const edited = editPreview && { accent: "auto" };
    const shown = fitSlots(normalizeSettings({ ...committed.settings, ...preview, ...edited }), visible);
    const effective = resolveEffective(shown, options.env());
    const active = allThemes([...published, ...visible]).findLast((theme) => theme.id === effective.themeId);
    return {
      settings: fitSlots(committed.settings, committed.themes),
      themes: committed.themes,
      published: published.filter((theme) => customIndex(theme.id) < 0),
      publishedProblems,
      status,
      saveError,
      canUndo: past.length > 0,
      canRedo: future.length > 0,
      preview,
      editPreview,
      shown,
      activeCss: shown.allowCustomCss && active?.css ? active.css : "",
    };
  };

  const publish = () => {
    state = compute();
    options.apply({
      settings: state.shown,
      themes: [...published, ...visibleThemes()],
      preview: preview !== null || editPreview !== null,
      activeCss: state.activeCss,
      env: options.env(),
    });
    for (const listener of listeners) listener();
  };

  /** Writes the committed state. A newer format on disk is never overwritten; the change holds for this session. */
  const persist = (): Result => {
    if (status === "newer") {
      saveError = translate(
        "These settings were saved by a newer version of Agent, so this change is kept until the window closes and the saved ones are left as they are.",
      );
      return { ok: false, error: saveError };
    }
    try {
      if (!options.storage) throw new Error("no storage");
      options.storage.setItem(STORAGE_KEY, writeStored(committed, extra));
      saveError = null;
      if (status !== "ok") status = "ok";
      return { ok: true };
    } catch {
      saveError = translate(
        "Not saved: this device's storage refused the write, so the change is kept until the window closes.",
      );
      return { ok: false, error: saveError };
    }
  };

  const commit = (next: Snapshot): Result => {
    past = [...past, committed].slice(-HISTORY);
    future = [];
    committed = next;
    preview = null;
    const result = persist();
    publish();
    return result;
  };

  const load = () => {
    let text: string | null = null;
    try {
      text = options.storage?.getItem(STORAGE_KEY) ?? null;
    } catch {
      text = null;
    }
    const loaded = readStored(text);
    // A slot whose theme is not there is kept: a published theme can come back, and until then the default is shown.
    committed = { settings: loaded.settings, themes: loaded.themes };
    status = loaded.status;
    extra = loaded.extra;
  };

  const customIndex = (id: string) => committed.themes.findIndex((theme) => theme.id === id);

  const readKept = (key: string): unknown => {
    try {
      return JSON.parse(options.storage?.getItem(key) ?? "null");
    } catch {
      return null;
    }
  };
  const keep = (key: string, value: unknown) => {
    try {
      options.storage?.setItem(key, JSON.stringify(value));
    } catch {
      // The next window reads the folder again anyway.
    }
  };
  const readPublished = (files: unknown): Theme[] =>
    (Array.isArray(files) ? files : []).flatMap((file: unknown) => {
      const { id, text, background } = (file ?? {}) as Record<string, unknown>;
      if (typeof id !== "string" || typeof text !== "string") return [];
      const theme = readPublishedTheme({ id, text, background: typeof background === "string" ? background : null });
      return theme ? [theme] : [];
    });

  load();
  const keptThemes = readKept(PUBLISHED_KEY);
  published = readPublished(keptThemes);
  publishedFiles = JSON.stringify(keptThemes ?? []);
  publish();

  const sameThemes = (a: readonly Theme[], b: readonly Theme[]) => JSON.stringify(a) === JSON.stringify(b);

  const withSettings = (patch: Partial<Settings>, themes = committed.themes): Snapshot => ({
    settings: fitPatch(normalizeSettings({ ...committed.settings, ...patch }), patch, themes),
    themes,
  });

  /** Only a slot that is being set is fitted: a change of anything else leaves the choice of an absent theme alone. */
  const fitPatch = (settings: Settings, patch: Partial<Settings>, themes: readonly Theme[]): Settings => {
    const fitted = fitSlots(settings, themes);
    return {
      ...settings,
      ...("lightTheme" in patch ? { lightTheme: fitted.lightTheme } : {}),
      ...("darkTheme" in patch ? { darkTheme: fitted.darkTheme } : {}),
    };
  };

  const tooMany = () =>
    translate("Agent keeps at most {count} themes of your own; delete one first.", { count: THEME_LIMITS.themes });
  const renameCheck = (name: string): string | null =>
    isThemeName(name) ? null : translate("A theme name has 1 to {count} characters.", { count: THEME_LIMITS.name });

  const checkPalette = (palette: Palette): string | null => {
    const tokens = new Set(KIT_TOKENS.map(([token]) => token));
    for (const [token, color] of Object.entries(palette)) {
      if (!tokens.has(token)) return translate('"{token}" is not a color Agent has a place for.', { token });
      if (!isThemeColor(color))
        return translate('The color for "{token}" is not a literal color such as #1a2b3c or oklch(0.6 0.2 280).', {
          token,
        });
    }
    return null;
  };

  /**
   * The settings a set asks for, once each: what the user chooses after it stays. A theme with one palette brings its
   * mode, unless a mode was set with it or after it. A theme that is not here yet is taken when it comes.
   */
  const take = ({ theme, themeSetAt, appearance, appearanceSetAt }: Published["selection"]) => {
    const patch: Partial<Settings> = {};
    const next: Taken = { ...(readKept(TAKEN_KEY) as Taken | null), ...taken };
    const mode = `${appearance}@${appearanceSetAt}`;
    if ((appearance === "light" || appearance === "dark" || appearance === "system") && next.appearance !== mode) {
      patch.scheme = appearance;
      next.appearance = mode;
    }
    const set = `${theme}@${themeSetAt}`;
    const found = theme && next.theme !== set ? knownThemes(state).findLast((known) => known.id === theme) : undefined;
    if (found) {
      const [light, dark] = [supportsMode(found, "light"), supportsMode(found, "dark")];
      if (light) patch.lightTheme = found.id;
      if (dark) patch.darkTheme = found.id;
      if (light !== dark && !(appearance && appearanceSetAt >= themeSetAt)) patch.scheme = light ? "light" : "dark";
      next.theme = set;
    }
    if (!Object.keys(patch).length) return;
    taken = next;
    const wanted = withSettings(patch);
    // Not written down when the choice was not: the next window takes it then.
    if (sameSettings(wanted.settings, committed.settings) || commit(wanted).ok) keep(TAKEN_KEY, next);
  };

  return {
    getState: () => state,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    /** Shows the document again, for a change the system made (its scheme, its motion setting). */
    refresh: publish,
    /** Reads the storage again: another window may have written to it. */
    reload() {
      load();
      past = [];
      future = [];
      preview = null;
      editPreview = null;
      saveError = null;
      publish();
    },

    /** Shows the themes published for this computer as they are now, and takes a theme or a mode set since. */
    setPublished({ themes, selection, skipped }: Published) {
      const files = JSON.stringify(themes);
      const changed = files !== publishedFiles;
      if (changed) {
        publishedFiles = files;
        published = readPublished(themes);
        keep(PUBLISHED_KEY, themes);
      }
      if (changed || skipped.join("\n") !== publishedProblems.join("\n")) {
        publishedProblems = skipped;
        publish();
      }
      take(selection);
    },

    update(patch: Partial<Settings>): Result {
      const next = withSettings(patch);
      if (sameSettings(next.settings, committed.settings)) {
        if (preview) {
          preview = null;
          publish();
        }
        return { ok: true };
      }
      return commit(next);
    },
    reset(keys: (keyof Settings)[]): Result {
      return this.update(Object.fromEntries(keys.map((key) => [key, DEFAULT_SETTINGS[key]])) as Partial<Settings>);
    },
    preview(patch: Partial<Settings> | null) {
      // A pointer over a theme asks for the same preview with every move: it is painted once.
      if (samePatch(patch, preview)) return;
      preview = patch;
      publish();
    },
    previewEdit(id: string | null, mode?: Mode, palette?: Palette) {
      if (id === null || !mode || !palette) editPreview = null;
      else {
        const source = knownThemes(state).findLast((theme) => theme.id === id);
        editPreview = source ? { ...source, [mode]: palette } : null;
        editMode = mode;
      }
      publish();
    },
    undo() {
      const previous = past.at(-1);
      if (!previous) return;
      past = past.slice(0, -1);
      future = [committed, ...future].slice(0, HISTORY);
      committed = previous;
      preview = null;
      editPreview = null;
      persist();
      publish();
    },
    redo() {
      const next = future[0];
      if (!next) return;
      future = future.slice(1);
      past = [...past, committed].slice(-HISTORY);
      committed = next;
      preview = null;
      editPreview = null;
      persist();
      publish();
    },

    addThemes(themes: Theme[]): Result {
      if (committed.themes.length + themes.length > THEME_LIMITS.themes) {
        return { ok: false, error: tooMany() };
      }
      const ids = new Set(knownThemes(state).map((theme) => theme.id));
      if (themes.some((theme) => ids.has(theme.id)))
        return { ok: false, error: translate("A theme with that id already exists.") };
      return commit({ settings: committed.settings, themes: [...committed.themes, ...themes] });
    },
    rename(id: string, name: string): Result {
      const index = customIndex(id);
      if (index < 0)
        return { ok: false, error: translate("This theme keeps its name; duplicate it to make one of your own.") };
      const problem = renameCheck(name);
      if (problem) return { ok: false, error: problem };
      const themes = committed.themes.map((theme, at) => (at === index ? { ...theme, name: name.trim() } : theme));
      return sameThemes(themes, committed.themes) ? { ok: true } : commit({ settings: committed.settings, themes });
    },
    duplicate(id: string): ResultWithId {
      const source = knownThemes(state).findLast((theme) => theme.id === id);
      if (!source) return { ok: false, error: translate("That theme is not there any more.") };
      if (committed.themes.length >= THEME_LIMITS.themes) return { ok: false, error: tooMany() };
      const identity = freshIdentity(
        translate("{name} copy", { name: source.name }).slice(0, THEME_LIMITS.name),
        knownThemes(state),
      );
      const rest = ownPart(source);
      const copy: Theme = { ...structuredClone(rest), ...identity };
      const result = commit({ settings: committed.settings, themes: [...committed.themes, copy] });
      return result.ok ? { ok: true, id: copy.id } : { ok: false, error: result.error };
    },
    remove(id: string): Result {
      const index = customIndex(id);
      if (index < 0) return { ok: false, error: translate("Only a theme of your own can be deleted.") };
      const themes = committed.themes.filter((_, at) => at !== index);
      const settings = { ...committed.settings };
      if (settings.lightTheme === id) settings.lightTheme = DEFAULT_THEME_ID;
      if (settings.darkTheme === id) settings.darkTheme = DEFAULT_THEME_ID;
      editPreview = editPreview?.id === id ? null : editPreview;
      return commit({ settings, themes });
    },
    /** Saves `palette` as the colors of `id` for `mode`. A built-in or published theme stays as it is; its copy is saved. */
    saveEdit(id: string, mode: Mode, palette: Palette, assign = false): ResultWithId {
      const problem = checkPalette(palette);
      if (problem) return { ok: false, error: problem };
      const source = knownThemes(state).findLast((theme) => theme.id === id);
      if (!source) return { ok: false, error: translate("That theme is not there any more.") };
      editPreview = null;
      if (source.builtin || source.published) {
        if (committed.themes.length >= THEME_LIMITS.themes) return { ok: false, error: tooMany() };
        const identity = freshIdentity(source.name, knownThemes(state));
        const rest = ownPart(source);
        const copy: Theme = { ...structuredClone(rest), ...identity, [mode]: { ...palette } };
        const themes = [...committed.themes, copy];
        const settings = assign
          ? { ...committed.settings, [mode === "dark" ? "darkTheme" : "lightTheme"]: copy.id }
          : committed.settings;
        const result = commit({ settings, themes });
        return result.ok ? { ok: true, id: copy.id } : { ok: false, error: result.error };
      }
      const themes = committed.themes.map((theme) => (theme.id === id ? { ...theme, [mode]: { ...palette } } : theme));
      const settings = assign
        ? { ...committed.settings, [mode === "dark" ? "darkTheme" : "lightTheme"]: id }
        : committed.settings;
      const result = commit({ settings, themes });
      return result.ok ? { ok: true, id } : { ok: false, error: result.error };
    },
    /** Saves `css`, cleaned, as the CSS of the custom theme `id`. */
    saveCss(id: string, css: string): { ok: true; removed: number } | { ok: false; error: string } {
      const index = customIndex(id);
      if (index < 0)
        return {
          ok: false,
          error: translate("Only the CSS of your own theme can be changed; duplicate this one first."),
        };
      const cleaned = sanitizeCss(css);
      const themes = committed.themes.map((theme, at) => {
        if (at !== index) return theme;
        const { css: _old, ...rest } = theme;
        return cleaned.css ? { ...rest, css: cleaned.css } : rest;
      });
      const result = sameThemes(themes, committed.themes)
        ? ({ ok: true } as Result)
        : commit({ settings: committed.settings, themes });
      return result.ok ? { ok: true, removed: cleaned.removed.length } : { ok: false, error: result.error };
    },
    /** The way back from CSS that hides the interface: custom CSS off, the default theme for the mode in use. */
    rescue(): Result {
      const mode = resolveEffective(committed.settings, options.env()).mode;
      return commit(
        withSettings({
          allowCustomCss: false,
          ...(mode === "dark" ? { darkTheme: DEFAULT_THEME_ID } : { lightTheme: DEFAULT_THEME_ID }),
        }),
      );
    },
  };
}

export type AppearanceStore = ReturnType<typeof createAppearanceStore>;
