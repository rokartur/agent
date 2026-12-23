// The wizard that imports another browser's cookies (WEB-07): which step follows what, and what becomes of the profile
// the cookies went to. The native side answers through the mock; browser-import.e2e.ts runs it all in the app.
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import type { BrowserImportOutcome, BrowserImportSource_Serialize as BrowserImportSource } from "./bindings";
import {
  failureText,
  importCookies,
  isOfTarget,
  isRetryable,
  NEW_PROFILE,
  profileOf,
  stepFor,
  type ImportFailure,
} from "./browser-import";
import { browserPreferences, PROFILE_MAX_COUNT, withProfileAdded } from "./browser-prefs";
import { ImportSourceItems } from "./browser-settings";

const native = vi.hoisted(() => ({
  imported: vi.fn<(source: string, directory: string, profile: string) => Promise<BrowserImportOutcome>>(),
  cleared: vi.fn<(profile: string, remove: boolean) => Promise<void>>(),
}));
vi.mock("./browser-ipc", async (original) => ({
  ...(await original<typeof import("./browser-ipc")>()),
  browserImportCookies: native.imported,
  browserProfileClear: native.cleared,
}));
vi.mock("@rokartur/ui/menu", () => {
  const Part = ({ children, disabled }: { children?: React.ReactNode; disabled?: boolean }) => (
    <p data-disabled={!!disabled}>{children}</p>
  );
  return Object.fromEntries(
    ["Menu", "MenuContent", "MenuGroup", "MenuItem", "MenuLabel", "MenuSeparator", "MenuTrigger"].map((name) => [
      name,
      Part,
    ]),
  );
});

const chrome: BrowserImportSource = {
  id: "chrome",
  name: "Chrome",
  profiles: [
    { directory: "/c/Default", name: "Work", cookies: 3 },
    { directory: "/c/Profile 1", name: "Home", cookies: null },
  ],
  unavailable: null,
};
const imported = (count: number, skippedDomains: string[] = []): BrowserImportOutcome => ({
  kind: "imported",
  imported: count,
  skipped: skippedDomains.length,
  skippedDomains,
});
const names = () => browserPreferences.get().profiles.map((profile) => profile.name);

beforeEach(() => {
  native.imported.mockReset().mockResolvedValue(imported(2));
  native.cleared.mockReset().mockResolvedValue();
});
afterEach(() => {
  browserPreferences.reset();
  browserPreferences.set({ profiles: [] });
});

describe("what the wizard shows", () => {
  test("starts with what is in the way, and asks for the profiles once nothing is", () => {
    expect(stepFor(chrome)).toEqual({ step: "configure" });
    expect(stepFor({ ...chrome, unavailable: "browserRunning" })).toEqual({ step: "quit" });
    const denied: BrowserImportSource = { ...chrome, profiles: [], unavailable: "needsFullDiskAccess" };
    expect(stepFor(denied)).toEqual({ step: "fullDiskAccess", checked: false });
    // The user said it was given.
    expect(stepFor(denied, true)).toEqual({ step: "fullDiskAccess", checked: true });
    expect(stepFor({ ...chrome, profiles: [] })).toEqual({ step: "blocked", reason: "unknownSourceProfile" });
    expect(stepFor(undefined)).toEqual({ step: "blocked", reason: "unknownSource" });
  });

  test("keeps the profile chosen while the browser still has it", () => {
    expect(profileOf(chrome, "/c/Profile 1")).toBe("/c/Profile 1");
    expect(profileOf(chrome, "/c/Profile 7")).toBe("/c/Default");
    expect(profileOf({ ...chrome, profiles: [] }, "/c/Default")).toBe("");
  });

  test("offers another try only where one can help", () => {
    const again = ["needsKeychainApproval", "keychainItemMissing", "keychainUnavailable", "readFailed"] as const;
    const never = ["unsupportedPlatform", "unknownSource", "unknownSourceProfile"] as const;
    for (const reason of again) expect(isRetryable(reason), reason).toBe(true);
    for (const reason of [...never, "targetGone", "profileLimitReached"] as ImportFailure[])
      expect(isRetryable(reason), reason).toBe(false);
    for (const reason of [...again, ...never]) expect(isOfTarget(reason), reason).toBe(false);
    for (const reason of ["targetGone", "profileLimitReached"] as const) expect(isOfTarget(reason)).toBe(true);
    for (const reason of [...again, ...never]) expect(failureText(reason)).toMatch(/\.$/);
  });
});

describe("an import", () => {
  test("into a new profile lists it, called after the browser, once it holds cookies", async () => {
    native.imported.mockResolvedValue(imported(2, ["embed.test"]));
    const step = await importCookies(chrome, "/c/Default", NEW_PROFILE);
    expect(step).toEqual({ step: "done", imported: 2, skipped: 1, skippedDomains: ["embed.test"], profile: "Chrome" });
    const [added] = browserPreferences.get().profiles;
    expect(native.imported.mock.calls).toEqual([["chrome", "/c/Default", added!.id]]);
    // The same browser again makes one of its own.
    expect(await importCookies(chrome, "/c/Profile 1", NEW_PROFILE)).toMatchObject({ profile: "Chrome 2" });
    expect(names()).toEqual(["Chrome", "Chrome 2"]);
    expect(native.cleared).not.toHaveBeenCalled();
  });

  test("into a profile there is adds none", async () => {
    expect(await importCookies(chrome, "/c/Default", "default")).toMatchObject({ step: "done", profile: "Default" });
    expect(native.imported.mock.calls).toEqual([["chrome", "/c/Default", "default"]]);
    expect(names()).toEqual([]);
  });

  test("that brings nothing leaves no profile behind", async () => {
    native.imported.mockResolvedValue(imported(0));
    expect(await importCookies(chrome, "/c/Default", NEW_PROFILE)).toMatchObject({ step: "done", imported: 0 });
    expect(native.cleared).not.toHaveBeenCalled();
    // One that was opened and took none of the cookies goes with its data, and so does one that could not be filled.
    for (const outcome of [imported(0, ["a.test"]), { kind: "blocked", reason: "sessionUnavailable" } as const]) {
      native.cleared.mockClear();
      native.imported.mockResolvedValue(outcome);
      await importCookies(chrome, "/c/Default", NEW_PROFILE);
      expect(native.cleared.mock.calls).toEqual([[native.imported.mock.lastCall![2], true]]);
    }
    expect(names()).toEqual([]);
  });

  test("does not start past the limit or into a profile that is gone", async () => {
    let profiles = browserPreferences.get().profiles;
    while (profiles.length < PROFILE_MAX_COUNT) profiles = withProfileAdded({ profiles }, "Work")!.profiles;
    browserPreferences.set({ profiles });
    const limit = { step: "blocked", reason: "profileLimitReached" };
    expect(await importCookies(chrome, "/c/Default", NEW_PROFILE)).toEqual(limit);
    expect(await importCookies(chrome, "/c/Default", "profile-gone")).toEqual({
      step: "blocked",
      reason: "targetGone",
    });
    expect(native.imported).not.toHaveBeenCalled();
    // The last place taken while the cookies were on their way.
    browserPreferences.set({ profiles: profiles.slice(1) });
    native.imported.mockImplementation(async () => {
      browserPreferences.set({ profiles });
      return imported(2);
    });
    expect(await importCookies(chrome, "/c/Default", NEW_PROFILE)).toEqual(limit);
    expect(native.cleared).toHaveBeenCalledTimes(1);
  });

  test("goes back to what stands in the way, and gives a policy's refusal in its own words", async () => {
    const after = async (reason: "browserRunning" | "needsFullDiskAccess" | "needsKeychainApproval") => {
      native.imported.mockResolvedValue({ kind: "blocked", reason });
      return importCookies(chrome, "/c/Default", NEW_PROFILE);
    };
    expect(await after("browserRunning")).toEqual({ step: "quit" });
    expect(await after("needsFullDiskAccess")).toEqual({ step: "fullDiskAccess", checked: true });
    expect(await after("needsKeychainApproval")).toEqual({ step: "blocked", reason: "needsKeychainApproval" });
    const message = "Acme's policy does not allow importing browser cookies.";
    native.imported.mockRejectedValue(message);
    expect(await importCookies(chrome, "/c/Default", NEW_PROFILE)).toEqual({ step: "refused", message });
    expect(names()).toEqual([]);
  });
});

describe("the menu that adds a profile", () => {
  const menu = (found: Parameters<typeof ImportSourceItems>[0]["found"]) =>
    renderToStaticMarkup(<ImportSourceItems found={found} onImport={() => {}} />);

  test("lists the browsers found, or says why there is none to choose", () => {
    expect(menu({ deniedBy: null, sources: [chrome] })).toBe('<p data-disabled="false">Chrome</p>');
    expect(menu(null)).toBe('<p data-disabled="true">Looking for browsers…</p>');
    expect(menu({ deniedBy: null, sources: [] })).toBe('<p data-disabled="true">No supported browsers found</p>');
    // A policy leaves no way in, whatever else the answer held.
    const denied = menu({ deniedBy: "Acme", sources: [chrome] });
    expect(denied).toBe('<p data-disabled="true">Acme&#x27;s policy does not allow importing browser cookies.</p>');
  });
});
