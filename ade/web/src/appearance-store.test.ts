// The store behind the page: history, preview, persistence, recovery. Expectations §1.1 A-03..A-07, §1.3 M-01/M-04/M-07, §1.4 U-01/U-02.
import { describe, expect, test } from "vitest";
import { STORAGE_KEY, type Env } from "./appearance-model";
import { createAppearanceStore, type Published } from "./appearance-store";
import { parseThemeImport, type Theme } from "./appearance-themes";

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
});

describe("M-04 editing", () => {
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
});

describe("CFG-18 themes published for this computer", () => {
  const file = (id: string, theme: Record<string, unknown>, background: string | null = null) => ({
    id,
    text: JSON.stringify({ name: id, canvas: "#101418", accent: "#7aa2f7", ...theme }),
    background,
  });
  const dusk = file("dusk", { appearance: "dark" }, "1-2-3");
  const none: Published["selection"] = { theme: null, themeSetAt: 0, appearance: null, appearanceSetAt: 0 };
  const answer = (themes: Published["themes"], selection: Partial<Published["selection"]> = {}): Published => ({
    themes,
    selection: { ...none, ...selection },
    skipped: [],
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
});
