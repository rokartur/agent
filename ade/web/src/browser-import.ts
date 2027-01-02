// What the wizard that imports another browser's cookies (browser-import-wizard.tsx) shows next, and the import into a
// profile of Agent's. ade/host/src/browser/import.rs reads and stores the cookies; none of them come here.
// The steps and most of the words are T3 Code's, apps/web/src/components/settings/browserImportWizard.logic.ts and
// importBrowserCookiesIntoTarget in IntegrationsSettings.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import type {
  BrowserImportFailure,
  BrowserImportOutcome,
  BrowserImportSource_Serialize as BrowserImportSource,
} from "./bindings";
import { browserImportCookies, browserProfileClear } from "./browser-ipc";
import { browserPreferences, findProfile, isBuiltInProfile, newProfileId, withProfileAdded } from "./browser-prefs";
import { msg, translate } from "./internationalization";

/** The new profile among the wizard's targets; no profile's id is empty. */
export const NEW_PROFILE = "";

/** Why an import stopped: the native side's reasons but the two with a step of their own, and the profile list's. */
export type ImportFailure =
  | Exclude<BrowserImportFailure, "browserRunning" | "needsFullDiskAccess">
  | "unknownSource"
  | "targetGone"
  | "profileLimitReached";

export type ImportStep =
  | { step: "quit" }
  /** `checked` when the user has said the access is there and it is not. */
  | { step: "fullDiskAccess"; checked: boolean }
  | { step: "configure" }
  | { step: "checking" }
  | { step: "importing" }
  | { step: "done"; imported: number; skipped: number; skippedDomains: readonly string[]; profile: string }
  | { step: "blocked"; reason: ImportFailure }
  /** In the native side's own words: a policy's refusal. */
  | { step: "refused"; message: string };

const FAILURES: Record<ImportFailure, string> = {
  needsKeychainApproval: msg("Needs Keychain access to read its cookies."),
  keychainItemMissing: msg("No encryption key in your Keychain. Sign in to that browser once, then retry."),
  keychainUnavailable: msg(
    "The system keyring could not be accessed. Make sure your desktop keyring is running and unlocked, then retry.",
  ),
  unsupportedPlatform: msg("Importing from this browser isn't possible on this platform."),
  unknownSource: msg("That browser is no longer available to import from."),
  unknownSourceProfile: msg("That browser profile no longer exists."),
  sessionUnavailable: msg("The target profile could not be opened."),
  readFailed: msg("The browser's cookie database could not be read."),
  targetGone: msg("That profile is no longer available. Choose where to import these cookies."),
  profileLimitReached: msg("You've reached the profile limit. Delete a profile or import into an existing one."),
};
export const failureText = (reason: ImportFailure) => FAILURES[reason];

/** Whether trying again can end otherwise without leaving the wizard. */
export const isRetryable = (reason: ImportFailure) =>
  ["needsKeychainApproval", "keychainItemMissing", "keychainUnavailable", "readFailed", "sessionUnavailable"].includes(
    reason,
  );

/** Whether another choice of where the cookies go is what helps. */
export const isOfTarget = (reason: ImportFailure) => reason === "targetGone" || reason === "profileLimitReached";

/** The step for what stands in the way, if the user can do something about it here. */
const stepAgainst = (reason: BrowserImportFailure, checked: boolean): ImportStep => {
  if (reason === "browserRunning") return { step: "quit" };
  if (reason === "needsFullDiskAccess") return { step: "fullDiskAccess", checked };
  return { step: "blocked", reason };
};

/** The step for a browser as it is now; `checked` when the user has just said nothing is in the way. */
export function stepFor(source: BrowserImportSource | undefined, checked = false): ImportStep {
  if (!source) return { step: "blocked", reason: "unknownSource" };
  if (source.unavailable) return stepAgainst(source.unavailable, checked);
  if (source.profiles.length === 0) return { step: "blocked", reason: "unknownSourceProfile" };
  return { step: "configure" };
}

/** The profile of `source` to import, `chosen` while it is still there. */
export const profileOf = (source: BrowserImportSource, chosen: string) =>
  source.profiles.find((profile) => profile.directory === chosen)?.directory ?? source.profiles[0]?.directory ?? "";

/**
 * Imports the cookies of `source`'s profile in `directory` into profile `target`, or into a new one called after the
 * browser. A new one is listed only once it holds a cookie; what a failure leaves of it goes.
 */
export async function importCookies(
  source: BrowserImportSource,
  directory: string,
  target: string,
): Promise<ImportStep> {
  const isNew = target === NEW_PROFILE;
  // One of its own for each try: a name the native side removed is not opened again.
  const newId = newProfileId();
  // Cookies in a profile no list names could never be deleted.
  const forget = () => browserProfileClear(newId, true).catch(() => undefined);
  if (isNew && !withProfileAdded(browserPreferences.get(), source.name, newId))
    return { step: "blocked", reason: "profileLimitReached" };
  if (!isNew && !findProfile(browserPreferences.get(), target)) return { step: "blocked", reason: "targetGone" };
  const profile = isNew ? newId : target;
  let outcome: BrowserImportOutcome;
  try {
    outcome = await browserImportCookies(source.id, directory, profile);
  } catch (error) {
    return { step: "refused", message: String(error) };
  }
  if (outcome.kind === "blocked") {
    if (isNew && outcome.reason === "sessionUnavailable") await forget();
    return stepAgainst(outcome.reason, true);
  }
  const { imported, skipped, skippedDomains } = outcome;
  // The list as it is now: a profile may have been added or removed meanwhile, in another window too.
  const preferences = browserPreferences.get();
  if (!isNew) {
    const name = findProfile(preferences, target)?.name;
    if (name === undefined) return { step: "blocked", reason: "targetGone" };
    const profile = isBuiltInProfile(target) ? translate(name) : name;
    return { step: "done", imported, skipped, skippedDomains, profile };
  }
  const added = imported > 0 ? withProfileAdded(preferences, source.name, newId) : null;
  if (added) {
    browserPreferences.set({ profiles: added.profiles });
    return { step: "done", imported, skipped, skippedDomains, profile: added.added.name };
  }
  if (imported + skipped > 0) await forget();
  if (imported > 0) return { step: "blocked", reason: "profileLimitReached" };
  return { step: "done", imported, skipped, skippedDomains, profile: source.name };
}
