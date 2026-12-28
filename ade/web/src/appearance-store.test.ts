// The store behind the page: history, preview, persistence, recovery. Expectations §1.1 A-03..A-07, §1.3 M-01/M-04/M-07, §1.4 U-01/U-02.
import { describe, expect, test } from "vitest";
import { STORAGE_KEY, type Env } from "./appearance-model";
import { createAppearanceStore, type Published } from "./appearance-store";
import { BUILTIN_THEMES, parseThemeImport, type Theme } from "./appearance-themes";

const env: Env = {
  systemDark: false,
  prefersReducedMotion: false,
  prefersMoreContrast: false,
  forcedColors: false,
  mac: true,
};

class Memory {
  data = new Map<string, string>();
  fail = false;
  getItem = (key: string) => this.data.get(key) ?? null;
  setItem = (key: string, value: string) => {
    if (this.fail) throw new DOMException("quota", "QuotaExceededError");
    this.data.set(key, value);
  };
}

function make(storage: Memory | null = new Memory()) {
  const applied: Array<{ scheme: string; preview: boolean }> = [];
  const store = createAppearanceStore({
    storage,
    env: () => env,
    apply: (view) => applied.push({ scheme: view.settings.scheme, preview: view.preview }),
  });
  return { store, storage: storage as Memory, applied };
}

const night = (): Theme => {
  const result = parseThemeImport(
    '{"name":"Night","mode":"dark","colors":{"background":"#000","foreground":"#fff"}}',
    [],
  );
  if (!result.ok) throw new Error(result.error);
  return result.themes[0]!;
};

describe("A-03 persistence", () => {
  test("a change is written, and a store built on the same storage starts from it", () => {
    const { store, storage } = make();
    expect(store.update({ contrast: 140, scheme: "dark" })).toEqual({ ok: true });
    expect(JSON.parse(storage.data.get(STORAGE_KEY)!)).toMatchObject({
      version: 1,
      settings: { contrast: 140, scheme: "dark" },
    });
    const reopened = make(storage).store;
    expect(reopened.getState().settings).toMatchObject({ contrast: 140, scheme: "dark" });
  });

  test("a second window's write is picked up by reload()", () => {
    const storage = new Memory();
    const first = make(storage).store;
    const second = make(storage).store;
    second.update({ glass: 50 });
    expect(first.getState().settings.glass).toBe(80);
    first.reload();
    expect(first.getState().settings.glass).toBe(50);
  });

  test("the first apply happens when the store is made, so the page is styled before it paints", () => {
    const { applied } = make();
    expect(applied.length).toBe(1);
  });

  test("a damaged storage is defaults and says so, then a write repairs it", () => {
    const storage = new Memory();
    storage.data.set(STORAGE_KEY, "{broken");
    const { store } = make(storage);
    expect(store.getState().status).toBe("damaged");
    expect(store.update({ contrast: 120 })).toEqual({ ok: true });
    expect(JSON.parse(storage.data.get(STORAGE_KEY)!).settings.contrast).toBe(120);
    expect(store.getState().status).toBe("ok");
  });

  test("A-04 a newer format is applied but never overwritten", () => {
    const storage = new Memory();
    const newer = JSON.stringify({ version: 7, settings: { contrast: 130 }, themes: [{ future: true }] });
    storage.data.set(STORAGE_KEY, newer);
    const { store } = make(storage);
    expect(store.getState().status).toBe("newer");
    const result = store.update({ contrast: 90 });
    expect(result.ok).toBe(false);
    expect(storage.data.get(STORAGE_KEY)).toBe(newer);
    expect(store.getState().settings.contrast).toBe(90); // holds for this session
    expect(store.getState().saveError).toMatch(/newer/i);
  });

  test("A-05 a refused write is an error the page can show, and the value holds for the session", () => {
    const storage = new Memory();
    const { store } = make(storage);
    storage.fail = true;
    const result = store.update({ contrast: 150 });
    expect(result.ok).toBe(false);
    expect(store.getState().saveError).toMatch(/not saved|couldn't|could not/i);
    expect(store.getState().settings.contrast).toBe(150);
    storage.fail = false;
    expect(store.update({ contrast: 151 })).toEqual({ ok: true });
    expect(store.getState().saveError).toBeNull();
  });

  test("no storage at all is the same refusal, not an exception", () => {
    const { store } = make(null);
    expect(store.update({ contrast: 150 }).ok).toBe(false);
    expect(store.getState().settings.contrast).toBe(150);
  });

  test("a value out of range is clamped on the way in", () => {
    const { store } = make();
    store.update({ contrast: 9000, fontSizeCode: 1 });
    expect(store.getState().settings).toMatchObject({ contrast: 200, fontSizeCode: 10 });
  });
});

describe("U-01 history", () => {
  test("undo and redo walk the changes, and a new change after an undo drops the redo", () => {
    const { store } = make();
    store.update({ contrast: 120 });
    store.update({ contrast: 130 });
    expect(store.getState()).toMatchObject({ canUndo: true, canRedo: false });
    store.undo();
    expect(store.getState().settings.contrast).toBe(120);
    expect(store.getState().canRedo).toBe(true);
    store.redo();
    expect(store.getState().settings.contrast).toBe(130);
    store.undo();
    store.update({ contrast: 70 });
    expect(store.getState().canRedo).toBe(false);
    store.undo();
    expect(store.getState().settings.contrast).toBe(120);
    store.undo();
    expect(store.getState().settings.contrast).toBe(100);
    expect(store.getState().canUndo).toBe(false);
  });

  test("an undo is written too, so a restart does not bring the undone value back", () => {
    const { store, storage } = make();
    store.update({ glass: 60 });
    store.undo();
    expect(JSON.parse(storage.data.get(STORAGE_KEY)!).settings.glass).toBe(80);
  });

  test("a change that changes nothing is not a history entry", () => {
    const { store } = make();
    store.update({ contrast: 100 });
    expect(store.getState().canUndo).toBe(false);
  });

  test("the history keeps the last 50 changes", () => {
    const { store } = make();
    for (let step = 1; step <= 60; step++) store.update({ contrast: 100 + (step % 90) + 1 });
    let undone = 0;
    while (store.getState().canUndo) {
      store.undo();
      undone++;
    }
    expect(undone).toBe(50);
  });

  test("U-02 reset puts the keys back in one step an undo takes back", () => {
    const { store } = make();
    store.update({ fontSizeCode: 16, fontSizeInterface: 18, contrast: 150 });
    store.reset(["fontSizeCode", "fontSizeInterface"]);
    expect(store.getState().settings).toMatchObject({ fontSizeCode: 13, fontSizeInterface: 16, contrast: 150 });
    store.undo();
    expect(store.getState().settings).toMatchObject({ fontSizeCode: 16, fontSizeInterface: 18 });
  });
});

describe("M-01 preview", () => {
  test("a preview is applied but neither stored nor in the history, and leaving it restores the committed look", () => {
    const { store, storage, applied } = make();
    store.update({ scheme: "dark" });
    const written = storage.data.get(STORAGE_KEY);
    store.preview({ scheme: "light", darkTheme: "ocean" });
    expect(applied.at(-1)).toEqual({ scheme: "light", preview: true });
    expect(storage.data.get(STORAGE_KEY)).toBe(written);
    expect(store.getState().settings.scheme).toBe("dark");
    expect(store.getState().canUndo).toBe(true);
    store.preview(null);
    expect(applied.at(-1)).toEqual({ scheme: "dark", preview: false });
    store.undo();
    expect(store.getState().settings.scheme).toBe("system");
  });

  test("committing while a preview is shown ends the preview", () => {
    const { store } = make();
    store.preview({ darkTheme: "ocean" });
    store.update({ darkTheme: "ocean" });
    expect(store.getState().preview).toBeNull();
    expect(store.getState().settings.darkTheme).toBe("ocean");
  });

  test("the same preview asked for again, as a pointer moving over a theme asks, is painted once", () => {
    const { store, applied } = make();
    store.preview({ darkTheme: "ocean" });
    const painted = applied.length;
    store.preview({ darkTheme: "ocean" });
    store.preview({ darkTheme: "ocean" });
    expect(applied).toHaveLength(painted);
    // Another theme, or a preview of more than the theme, is another preview.
    store.preview({ darkTheme: "grove" });
    expect(applied).toHaveLength(painted + 1);
    store.preview({ darkTheme: "grove", scheme: "dark" });
    expect(applied).toHaveLength(painted + 2);
    store.preview(null);
    expect(applied).toHaveLength(painted + 3);
    store.preview(null);
    expect(applied).toHaveLength(painted + 3);
  });
});

describe("A-07 theme slots and the library", () => {
  test("a built-in theme with a palette for the mode may take the slot", () => {
    const { store } = make();
    expect(store.update({ lightTheme: "grove", darkTheme: "ocean" })).toEqual({ ok: true });
    expect(store.getState().settings).toMatchObject({ lightTheme: "grove", darkTheme: "ocean" });
  });

  test("a theme that is not there, or has no palette for the slot, is the default for that slot", () => {
    const { store } = make();
    store.addThemes([night()]);
    store.update({ lightTheme: "night" }); // night is dark only
    expect(store.getState().settings.lightTheme).toBe("agent");
    store.update({ darkTheme: "ghost" });
    expect(store.getState().settings.darkTheme).toBe("agent");
  });

  test("adding, renaming, duplicating and deleting a custom theme are history steps", () => {
    const { store } = make();
    store.addThemes([night()]);
    store.update({ darkTheme: "night" });
    expect(store.getState().themes.map((theme) => theme.id)).toEqual(["night"]);
    expect(store.rename("night", "Midnight")).toEqual({ ok: true });
    expect(store.getState().themes[0]).toMatchObject({ id: "night", name: "Midnight" });
    const copy = store.duplicate("night");
    expect(copy).toMatchObject({ ok: true, id: "midnight-copy" });
    expect(store.getState().themes.map((theme) => theme.id)).toEqual(["night", "midnight-copy"]);
    store.remove("night");
    expect(store.getState().themes.map((theme) => theme.id)).toEqual(["midnight-copy"]);
    expect(store.getState().settings.darkTheme).toBe("agent"); // the deleted one was in use
    store.undo();
    expect(store.getState().settings.darkTheme).toBe("night");
    expect(store.getState().themes.map((theme) => theme.id)).toEqual(["night", "midnight-copy"]);
  });

  test("built-ins cannot be renamed or removed; editing one is editing a copy", () => {
    const { store } = make();
    expect(store.rename("ocean", "Mine").ok).toBe(false);
    expect(store.remove("ocean").ok).toBe(false);
    const edited = store.saveEdit("ocean", "dark", { background: "#010203" });
    expect(edited).toMatchObject({ ok: true, id: "ocean-2" });
    expect(store.getState().themes.find((theme) => theme.id === "ocean-2")?.dark?.background).toBe("#010203");
    expect(BUILTIN_THEMES.find((theme) => theme.id === "ocean")?.dark?.background).not.toBe("#010203");
  });

  test("a rename to more than 48 characters, or to nothing, is refused and changes nothing", () => {
    const { store } = make();
    store.addThemes([night()]);
    expect(store.rename("night", "x".repeat(49)).ok).toBe(false);
    expect(store.rename("night", "  ").ok).toBe(false);
    expect(store.getState().themes[0]!.name).toBe("Night");
  });

  test("at most 100 custom themes", () => {
    const { store } = make();
    const many = Array.from({ length: 101 }, (_, i): Theme => ({
      id: `t${i}`,
      name: `T${i}`,
      dark: { background: "#000" },
    }));
    expect(store.addThemes(many)).toMatchObject({ ok: false });
    expect(store.getState().themes).toHaveLength(0);
  });
});

describe("M-04 editing", () => {
  test("an edit preview shows the colors without saving; cancel restores", () => {
    const { store, storage } = make();
    store.addThemes([night()]);
    store.update({ scheme: "dark", darkTheme: "night" });
    const written = storage.data.get(STORAGE_KEY);
    store.previewEdit("night", "dark", { background: "#123456" });
    expect(store.getState().editPreview?.dark?.background).toBe("#123456");
    expect(storage.data.get(STORAGE_KEY)).toBe(written);
    store.previewEdit(null);
    expect(store.getState().editPreview).toBeNull();
  });

  test("a theme being edited shows its own accent, and the chosen one is back after", () => {
    const { store } = make();
    store.update({ accent: "red" });
    store.previewEdit("ocean", "light", { "primary.background": "#123456" });
    expect(store.getState().shown.accent).toBe("auto");
    expect(store.getState().settings.accent).toBe("red");
    store.previewEdit(null);
    expect(store.getState().shown.accent).toBe("red");
  });

  test("saving an edit of a custom theme replaces its palette in one undoable step", () => {
    const { store } = make();
    store.addThemes([night()]);
    expect(store.saveEdit("night", "dark", { background: "#123456", foreground: "#eeeeee" })).toMatchObject({
      ok: true,
      id: "night",
    });
    expect(store.getState().themes[0]!.dark).toEqual({ background: "#123456", foreground: "#eeeeee" });
    store.undo();
    expect(store.getState().themes[0]!.dark).toEqual({ background: "#000", foreground: "#fff" });
  });

  test("a color that is not literal is refused with the token it came from", () => {
    const { store } = make();
    store.addThemes([night()]);
    const result = store.saveEdit("night", "dark", { background: "url(https://evil.test/a.png)" });
    expect(result).toMatchObject({ ok: false });
    expect(result.ok === false && result.error).toMatch(/background/);
    expect(store.getState().themes[0]!.dark?.background).toBe("#000");
  });
});

describe("M-06 custom CSS", () => {
  test("it is off until the user allows it, and a theme's CSS is cleaned when saved", () => {
    const { store } = make();
    expect(store.getState().settings.allowCustomCss).toBe(false);
    store.addThemes([night()]);
    const saved = store.saveCss("night", ".a{color:red;background:url(https://evil.test/a.png)}");
    expect(saved.ok).toBe(true);
    expect(store.getState().themes[0]!.css).not.toMatch(/evil/);
    expect(store.getState().activeCss).toBe(""); // not allowed yet
    store.update({ allowCustomCss: true, scheme: "dark", darkTheme: "night" });
    expect(store.getState().activeCss).toMatch(/color:\s*red/);
  });

  test("CSS saved while the theme is open in the editor is the CSS in use, and the typed palette still shows", () => {
    const { store } = make();
    store.addThemes([night()]);
    store.update({ allowCustomCss: true, scheme: "dark", darkTheme: "night" });
    store.previewEdit("night", "dark", { background: "#123456" });
    store.saveCss("night", ".a{color:red}");
    expect(store.getState().activeCss).toMatch(/color:\s*red/);
    expect(store.getState().editPreview?.dark?.background).toBe("#123456");
  });

  test("M-07 rescue turns custom CSS off and puts the default theme back for the current mode, in one undoable step", () => {
    const { store } = make();
    store.addThemes([night()]);
    store.saveCss("night", ".a{color:red}");
    store.update({ allowCustomCss: true, scheme: "dark", darkTheme: "night" });
    store.rescue();
    expect(store.getState().settings).toMatchObject({ allowCustomCss: false, darkTheme: "agent" });
    expect(store.getState().activeCss).toBe("");
    store.undo();
    expect(store.getState().settings).toMatchObject({ allowCustomCss: true, darkTheme: "night" });
  });
});

describe("subscribers", () => {
  test("a change calls each subscriber once; an unsubscribed one hears nothing", () => {
    const { store } = make();
    let heard = 0;
    const off = store.subscribe(() => heard++);
    store.update({ contrast: 120 });
    expect(heard).toBe(1);
    off();
    store.update({ contrast: 130 });
    expect(heard).toBe(1);
  });

  test("A-11 hiding the composer's context is one stored change, heard once and taken back by one undo", () => {
    const { store, storage } = make();
    let heard = 0;
    store.subscribe(() => heard++);
    expect(store.getState().shown.persistComposerContextStrip).toBe(true);
    store.update({ persistComposerContextStrip: false });
    expect(heard).toBe(1);
    expect(store.getState().shown.persistComposerContextStrip).toBe(false);
    expect(JSON.parse(storage.data.get(STORAGE_KEY)!).settings.persistComposerContextStrip).toBe(false);
    store.undo();
    expect(store.getState().shown.persistComposerContextStrip).toBe(true);
    expect(JSON.parse(storage.data.get(STORAGE_KEY)!).settings.persistComposerContextStrip).toBe(true);
    store.update({ persistComposerContextStrip: false, chatWidth: "wide" });
    store.reset(["persistComposerContextStrip"]);
    expect(store.getState().settings).toMatchObject({ persistComposerContextStrip: true, chatWidth: "wide" });
  });

  test("the snapshot is the same object until something changes (useSyncExternalStore needs that)", () => {
    const { store } = make();
    const first = store.getState();
    expect(store.getState()).toBe(first);
    store.update({ contrast: 120 });
    expect(store.getState()).not.toBe(first);
  });
});

describe("CFG-18 themes published for this computer", () => {
  const file = (id: string, theme: Record<string, unknown>, background: string | null = null) => ({
    id,
    text: JSON.stringify({ name: id, canvas: "#101418", accent: "#7aa2f7", ...theme }),
    background,
  });
  const dusk = file("dusk", { appearance: "dark" }, "1-2-3");
  const pair = file("pair", { appearance: "dark", variants: { light: { canvas: "#fafafa" } } });
  const none: Published["selection"] = { theme: null, themeSetAt: 0, appearance: null, appearanceSetAt: 0 };
  const answer = (themes: Published["themes"], selection: Partial<Published["selection"]> = {}): Published => ({
    themes,
    selection: { ...none, ...selection },
    skipped: [],
  });

  test("they can be chosen, and the next window starts with them before it has asked for them", () => {
    const { store, storage } = make();
    store.setPublished(answer([dusk]));
    expect(store.getState()).toMatchObject({ themes: [], published: [{ id: "dusk", published: true }] });
    expect(store.getState().settings.darkTheme).toBe("agent");
    expect(store.update({ darkTheme: "dusk" })).toEqual({ ok: true });
    const next = make(storage).store;
    expect(next.getState().shown.darkTheme).toBe("dusk");
    expect(next.getState().published[0]).toMatchObject({ background: "1-2-3" });
  });

  test("a set is taken once: a later choice stays, the same theme set again is taken again", () => {
    const { store, storage } = make();
    const set = answer([dusk], { theme: "dusk", themeSetAt: 5 });
    store.setPublished(set);
    // It has one palette, so it brings its mode.
    expect(store.getState().settings).toMatchObject({ scheme: "dark", darkTheme: "dusk", lightTheme: "agent" });
    store.update({ darkTheme: "ocean", scheme: "light" });
    store.setPublished(set);
    make(storage).store.setPublished(set);
    expect(make(storage).store.getState().settings).toMatchObject({ scheme: "light", darkTheme: "ocean" });
    store.setPublished(answer([dusk], { theme: "dusk", themeSetAt: 6 }));
    expect(store.getState().settings).toMatchObject({ scheme: "dark", darkTheme: "dusk" });
    // Cleared: the window keeps what it shows.
    store.setPublished(answer([dusk], { themeSetAt: 6 }));
    expect(store.getState().settings.darkTheme).toBe("dusk");
  });

  test("a mode set with the theme or after it wins over the theme's own, and an older one does not", () => {
    const together = make().store;
    together.setPublished(answer([dusk], { theme: "dusk", themeSetAt: 5, appearance: "light", appearanceSetAt: 5 }));
    expect(together.getState().settings).toMatchObject({ scheme: "light", darkTheme: "dusk" });
    const older = make().store;
    older.setPublished(answer([dusk], { theme: "dusk", themeSetAt: 5, appearance: "light", appearanceSetAt: 4 }));
    expect(older.getState().settings.scheme).toBe("dark");
    const both = make().store;
    both.setPublished(answer([pair], { theme: "pair", themeSetAt: 5 }));
    expect(both.getState().settings).toMatchObject({ scheme: "system", lightTheme: "pair", darkTheme: "pair" });
    both.setPublished(answer([pair], { theme: "agent", themeSetAt: 6 }));
    expect(both.getState().settings).toMatchObject({ scheme: "system", lightTheme: "agent", darkTheme: "agent" });
  });

  test("a set theme that comes later is taken then, and one that goes away comes back as chosen", () => {
    const { store } = make();
    const set = { theme: "dusk", themeSetAt: 5 };
    store.setPublished(answer([], set));
    expect(store.getState().settings.darkTheme).toBe("agent");
    store.setPublished(answer([dusk], set));
    expect(store.getState().settings.darkTheme).toBe("dusk");
    store.setPublished(answer([], set));
    expect(store.getState().shown.darkTheme).toBe("agent");
    store.update({ contrast: 120 });
    store.setPublished(answer([dusk], set));
    expect(store.getState()).toMatchObject({ settings: { darkTheme: "dusk", contrast: 120 } });
  });

  test("a set that could not be saved is taken again by the next window", () => {
    const { store, storage } = make();
    const set = answer([dusk], { theme: "dusk", themeSetAt: 5 });
    storage.fail = true;
    store.setPublished(set);
    expect(store.getState().settings.darkTheme).toBe("dusk");
    // Not over the user's choice in this window.
    store.update({ darkTheme: "ocean" });
    store.setPublished(set);
    expect(store.getState().settings.darkTheme).toBe("ocean");
    storage.fail = false;
    const next = make(storage).store;
    next.setPublished(set);
    expect(next.getState().settings.darkTheme).toBe("dusk");
  });

  test("it changes only in its file: an edit or a copy is a theme of the user's own, which wins over the same id", () => {
    const { store } = make();
    store.setPublished(answer([dusk]));
    expect(store.rename("dusk", "Mine").ok).toBe(false);
    expect(store.remove("dusk").ok).toBe(false);
    expect(store.saveCss("dusk", "a{color:red}").ok).toBe(false);
    const copy = store.saveEdit("dusk", "dark", { background: "#000000" }, true);
    expect(copy).toEqual({ ok: true, id: "dusk-2" });
    const [mine] = store.getState().themes;
    expect(mine).not.toHaveProperty("published");
    expect(mine).not.toHaveProperty("background");
    expect(store.getState().published[0]!.dark!.background).toBe("#101418");
    const own = make().store;
    own.addThemes([{ ...night(), id: "dusk" }]);
    own.setPublished(answer([dusk]));
    expect(own.getState().published).toEqual([]);
    expect(own.addThemes([{ ...night(), id: "dusk" }]).ok).toBe(false);
  });

  test("what is no theme, or has a built-in's id, is not offered, and the reasons given are kept", () => {
    const { store } = make();
    const bad = [
      file("grove", { appearance: "dark" }),
      file("system", { appearance: "dark" }),
      { id: "half", text: "{", background: null },
      { id: "plain", text: '{"name":"Plain","appearance":"dark","colors":{}}', background: null },
      file("dim", { appearance: "dim" }),
    ];
    store.setPublished({ ...answer(bad), skipped: ["half.json: is not valid JSON."] });
    expect(store.getState().published).toEqual([]);
    expect(store.getState().publishedProblems).toEqual(["half.json: is not valid JSON."]);
  });
});
