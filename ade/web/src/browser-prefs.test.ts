// What the browser keeps on this device: the engine the address bar searches with (WEB-02), and how a new tab starts
// and the profiles it may open in (WEB-06).
import { describe, expect, test } from "vitest";
import {
  allProfiles,
  DEFAULT_BROWSER_PREFERENCES,
  findProfile,
  keptProfiles,
  newProfileId,
  PROFILE_MAX_COUNT,
  PROFILE_NAME_MAX_LENGTH,
  withProfileAdded,
  withProfileRenamed,
} from "./browser-prefs";

describe("the browser's device preferences", () => {
  test("profiles are the default one, incognito and the user's own, each with a name of its own (WEB-06)", () => {
    const start = DEFAULT_BROWSER_PREFERENCES;
    expect(allProfiles(start).map((profile) => profile.name)).toEqual(["Default", "Incognito"]);
    // Incognito keeps nothing, so Settings does not list it and it is nobody's default.
    expect(keptProfiles(start).map((profile) => profile.id)).toEqual(["default"]);
    const first = withProfileAdded(start, "New profile", "profile-one")!;
    const second = withProfileAdded(first, "New profile", "profile-two")!;
    const third = withProfileAdded(second, "Default", "profile-three")!;
    expect(third.profiles.map((profile) => profile.name)).toEqual(["New profile", "New profile 2", "Default 2"]);
    expect(findProfile(third, "profile-two")).toEqual({ id: "profile-two", name: "New profile 2" });
    expect(findProfile(third, "incognito")?.name).toBe("Incognito");
    expect(findProfile(third, undefined)).toBeUndefined();
    // An id is made here, is new, and is one the native side takes for a directory's name.
    expect(newProfileId()).toMatch(/^profile-[0-9a-f-]{36}$/);
    for (const id of ["profile-one", "default", "incognito", "../etc", "Work", ""])
      expect(withProfileAdded(third, "Work", id), id).toBeNull();

    const renamed = withProfileRenamed(third, "profile-one", `  ${"w".repeat(PROFILE_NAME_MAX_LENGTH + 5)}  `);
    expect(renamed.profiles[0]!.name).toBe("w".repeat(PROFILE_NAME_MAX_LENGTH));
    expect(withProfileRenamed(third, "profile-one", "   ").profiles).toEqual(third.profiles);
    expect(withProfileRenamed(third, "default", "Mine").profiles).toEqual(third.profiles);

    let full: { profiles: readonly { id: string; name: string }[] } = start;
    for (let index = 0; index < PROFILE_MAX_COUNT; index += 1)
      full = withProfileAdded(full, "New profile", `profile-${index}`)!;
    expect(full.profiles).toHaveLength(PROFILE_MAX_COUNT);
    expect(withProfileAdded(full, "New profile", "profile-over")).toBeNull();
  });
});
