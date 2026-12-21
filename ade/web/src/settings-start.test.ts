import { afterEach, describe, expect, test, vi } from "vitest";

const installBroadcastMode = vi.fn();
const settingsView = vi.fn();
const setSettingsLanguage = vi.fn();
vi.mock("./broadcast", () => ({ installBroadcastMode }));
vi.mock("./ipc", () => ({ settingsView }));
vi.mock("./internationalization", () => ({ localeStore: { setSettingsLanguage } }));

const view = (language: unknown) => ({
  pages: [
    { title: "General", note: null, fields: [{ path: ["worktree", "language"], value: "nested" }] },
    { title: "Other", note: null, fields: [{ path: ["language"], value: language }] },
  ],
});
const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

/** A fresh copy of the module, as a window that has just opened has it. */
async function fresh() {
  vi.resetModules();
  return import("./settings-start");
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

describe("what a window starts of Settings before the page is opened", () => {
  test("Broadcast mode is installed once, however many of the window's parts ask", async () => {
    const { startSettings } = await fresh();
    startSettings();
    startSettings();
    expect(installBroadcastMode).toHaveBeenCalledTimes(1);
    // Outside the app there is nothing to read the language from.
    expect(settingsView).not.toHaveBeenCalled();
  });

  test("in the app the language of settings.json is read once, for a device without a language of its own", async () => {
    vi.stubGlobal("window", { __TAURI_INTERNALS__: {} });
    settingsView.mockResolvedValue(view("polish"));
    const { startSettings } = await fresh();
    startSettings();
    startSettings();
    await settled();
    expect(settingsView).toHaveBeenCalledTimes(1);
    expect(settingsView).toHaveBeenCalledWith(null);
    expect(setSettingsLanguage).toHaveBeenCalledTimes(1);
    expect(setSettingsLanguage).toHaveBeenCalledWith("polish");
  });

  test("a read that fails, or an app that cannot be asked, leaves the window as it was", async () => {
    vi.stubGlobal("window", { __TAURI_INTERNALS__: {} });
    settingsView.mockRejectedValueOnce(new Error("no settings"));
    const failing = await fresh();
    expect(() => failing.startSettings()).not.toThrow();
    await settled();
    expect(setSettingsLanguage).not.toHaveBeenCalled();

    settingsView.mockImplementationOnce(() => {
      throw new Error("no bridge");
    });
    const broken = await fresh();
    expect(() => broken.startSettings()).not.toThrow();
    expect(installBroadcastMode).toHaveBeenCalledTimes(2);
  });

  test("the language is the top-level key of settings.json, whichever page draws it", async () => {
    const { languageField } = await fresh();
    expect(languageField(view("english") as never)?.value).toBe("english");
    expect(languageField(undefined)).toBeUndefined();
  });
});
