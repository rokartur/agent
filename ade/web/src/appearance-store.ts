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
import {
  BUILTIN_THEMES,
  DEFAULT_THEME_ID,
  KIT_TOKENS,
  THEME_LIMITS,
  freshIdentity,
  isThemeColor,
  isThemeName,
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
  let state: State;
  const listeners = new Set<() => void>();

  /** A slot holds a theme only if there is one with a palette for its mode; otherwise it holds the default. */
  const fitSlots = (settings: Settings, themes: readonly Theme[]): Settings => {
    const all = allThemes(themes);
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
    const shown = fitSlots(normalizeSettings({ ...committed.settings, ...preview }), visible);
    const effective = resolveEffective(shown, options.env());
    const active = allThemes(visible).findLast((theme) => theme.id === effective.themeId);
    return {
      settings: committed.settings,
      themes: committed.themes,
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
      themes: visibleThemes(),
      preview: preview !== null || editPreview !== null,
      activeCss: state.activeCss,
      env: options.env(),
    });
    for (const listener of listeners) listener();
  };

  /** Writes the committed state. A newer format on disk is never overwritten; the change holds for this session. */
  const persist = (): Result => {
    if (status === "newer") {
      saveError =
        "These settings were saved by a newer version of Agent, so this change is kept for this session only and the saved ones are left as they are.";
      return { ok: false, error: saveError };
    }
    try {
      if (!options.storage) throw new Error("no storage");
      options.storage.setItem(STORAGE_KEY, writeStored(committed, extra));
      saveError = null;
      if (status !== "ok") status = "ok";
      return { ok: true };
    } catch {
      saveError = "Not saved: this device's storage refused the write, so the change is kept until the window closes.";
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
    committed = { settings: fitSlots(loaded.settings, loaded.themes), themes: loaded.themes };
    status = loaded.status;
    extra = loaded.extra;
  };

  load();
  publish();

  const sameThemes = (a: readonly Theme[], b: readonly Theme[]) => JSON.stringify(a) === JSON.stringify(b);

  const withSettings = (patch: Partial<Settings>, themes = committed.themes): Snapshot => ({
    settings: fitSlots(normalizeSettings({ ...committed.settings, ...patch }), themes),
    themes,
  });

  const customIndex = (id: string) => committed.themes.findIndex((theme) => theme.id === id);

  const renameCheck = (name: string): string | null =>
    isThemeName(name) ? null : `A theme name has 1 to ${THEME_LIMITS.name} characters.`;

  const checkPalette = (palette: Palette): string | null => {
    const tokens = new Set(KIT_TOKENS.map(([token]) => token));
    for (const [token, color] of Object.entries(palette)) {
      if (!tokens.has(token)) return `"${token}" is not a color Agent has a place for.`;
      if (!isThemeColor(color))
        return `The color for "${token}" is not a literal color such as #1a2b3c or oklch(0.6 0.2 280).`;
    }
    return null;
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
        const source = allThemes(committed.themes).find((theme) => theme.id === id);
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
        return { ok: false, error: `Agent keeps at most ${THEME_LIMITS.themes} themes of your own; delete one first.` };
      }
      const taken = new Set(allThemes(committed.themes).map((theme) => theme.id));
      if (themes.some((theme) => taken.has(theme.id)))
        return { ok: false, error: "A theme with that id already exists." };
      return commit({ settings: committed.settings, themes: [...committed.themes, ...themes] });
    },
    rename(id: string, name: string): Result {
      const index = customIndex(id);
      if (index < 0)
        return { ok: false, error: "A built-in theme keeps its name; duplicate it to make one of your own." };
      const problem = renameCheck(name);
      if (problem) return { ok: false, error: problem };
      const themes = committed.themes.map((theme, at) => (at === index ? { ...theme, name: name.trim() } : theme));
      return sameThemes(themes, committed.themes) ? { ok: true } : commit({ settings: committed.settings, themes });
    },
    duplicate(id: string): ResultWithId {
      const source = allThemes(committed.themes).find((theme) => theme.id === id);
      if (!source) return { ok: false, error: "That theme is not there any more." };
      if (committed.themes.length >= THEME_LIMITS.themes)
        return { ok: false, error: `Agent keeps at most ${THEME_LIMITS.themes} themes of your own; delete one first.` };
      const identity = freshIdentity(`${source.name} copy`.slice(0, THEME_LIMITS.name), allThemes(committed.themes));
      const { builtin: _builtin, ...rest } = source;
      const copy: Theme = { ...structuredClone(rest), ...identity };
      const result = commit({ settings: committed.settings, themes: [...committed.themes, copy] });
      return result.ok ? { ok: true, id: copy.id } : { ok: false, error: result.error };
    },
    remove(id: string): Result {
      const index = customIndex(id);
      if (index < 0) return { ok: false, error: "A built-in theme cannot be deleted." };
      const themes = committed.themes.filter((_, at) => at !== index);
      const settings = { ...committed.settings };
      if (settings.lightTheme === id) settings.lightTheme = DEFAULT_THEME_ID;
      if (settings.darkTheme === id) settings.darkTheme = DEFAULT_THEME_ID;
      editPreview = editPreview?.id === id ? null : editPreview;
      return commit({ settings, themes });
    },
    /** Saves `palette` as the colors of `id` for `mode`. A built-in is left as it is and its copy is saved. */
    saveEdit(id: string, mode: Mode, palette: Palette, assign = false): ResultWithId {
      const problem = checkPalette(palette);
      if (problem) return { ok: false, error: problem };
      const source = allThemes(committed.themes).find((theme) => theme.id === id);
      if (!source) return { ok: false, error: "That theme is not there any more." };
      editPreview = null;
      if (source.builtin) {
        if (committed.themes.length >= THEME_LIMITS.themes)
          return {
            ok: false,
            error: `Agent keeps at most ${THEME_LIMITS.themes} themes of your own; delete one first.`,
          };
        const identity = freshIdentity(source.name, allThemes(committed.themes));
        const { builtin: _builtin, ...rest } = source;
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
      if (index < 0) return { ok: false, error: "A built-in theme has no CSS of its own; duplicate it first." };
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
