import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, realpathSync, rmSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";

const PLIST = "/usr/libexec/PlistBuddy";
export const LSREGISTER =
  "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

export const run = (program: string, args: string[], env = process.env) =>
  execFileSync(program, args, { env, encoding: "utf8", timeout: 60_000 }).trim();

/** The bundle that `ADE_APP` runs from. */
export const macBundle = () => dirname(dirname(dirname(process.env.ADE_APP!)));

/**
 * A copy of the bundle with an identifier of its own, which `ADE_APP` runs until `remove`: what the system keeps by
 * identifier (links, notifications, preferences) stays that of the user's Agent. `prepare` changes the copy before it
 * is signed.
 */
export function copyMacBundle(identifier: string, name: string, prepare: (copy: string) => void = () => {}) {
  const original = process.env.ADE_APP!;
  // In a folder of the test's own: one beside the original may be on a disk macOS asks the user about.
  const folder = realpathSync.native(mkdtempSync(join(tmpdir(), "ade-t3-e2e-bundle-")));
  const copy = join(folder, `${name}.app`);
  run("cp", ["-cR", macBundle(), copy]);
  const plist = join(copy, "Contents", "Info.plist");
  run(PLIST, ["-c", `Set :CFBundleIdentifier ${identifier}`, plist]);
  // macOS gives a scheme to the app opened last of those that claim it, whatever its rank, so the copy claims none.
  run(PLIST, ["-c", "Delete :CFBundleURLTypes", plist]);
  prepare(copy);
  run("codesign", ["--force", "--sign", "-", "--preserve-metadata=entitlements", copy]);
  process.env.ADE_APP = join(copy, "Contents", "MacOS", basename(original));
  return {
    copy,
    remove: () => {
      process.env.ADE_APP = original;
      // One the test started and never reached.
      spawnSync("pkill", ["-KILL", "-f", copy]);
      // Its helper for notifications is registered too, and a start by the system leaves preferences in the real home.
      spawnSync(LSREGISTER, ["-u", join(copy, "Contents", "Frameworks", "ade-tauri Helper (Alerts).app")]);
      spawnSync("defaults", ["delete", identifier]);
      rmSync(join(homedir(), "Library", "Preferences", `${identifier}.plist`), { force: true });
      run(LSREGISTER, ["-u", copy]);
      rmSync(folder, { recursive: true, force: true });
    },
  };
}
