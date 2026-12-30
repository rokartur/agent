// T3-159: Agent's own updates on the packaged app. Every test here runs a private copy of the installation ADE_APP
// comes from, made once for this file in a run folder of its own, so what an update writes beside an installation (a
// download, the version it replaced, a version that failed) lands there and the package under test stays as it was.
// The feed is a folder of the test's own (ADE_UPDATE_FEED_DIR) and each home is new: nothing here reaches the site,
// lets through a download Agent did not sign, or touches the user's ~/.agents.
//
// A Windows or Linux package without a signed manifest updates itself in its copy all the same: the copy gets the two
// files that make a folder an installation Agent updates (`stage::installation`), whose content Agent never reads. What
// a download must carry stays Agent's own: its release key, its Developer ID. Only a debug build takes the signer a test
// names (ADE_TEST_UPDATE_SIGNER), so the tests past the signature check, down to the swap, run on one and skip a release.
//
// Every step a user takes goes through the button they would press: Check for updates in Settings → About, Download,
// Try again and Dismiss in the pill, Update CLI and Stop. `invoke` only reads the state to compare, and asks for an
// install of a refused download, which no button offers, to see the app refuse it too.
import { execFileSync, spawn } from "node:child_process";
import { createHash, createPublicKey, generateKeyPairSync, sign, verify, type KeyObject } from "node:crypto";
import {
  appendFileSync,
  chmodSync,
  copyFileSync,
  existsSync,
  linkSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  renameSync,
  rmSync,
  statSync,
  symlinkSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { basename, delimiter, dirname, join, relative, sep } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, seedIndex, test, type Launch } from "./app";

type State = {
  status: string;
  channel: string;
  current_version: string;
  message: string | null;
  refused: boolean;
  error_step: string | null;
  rolled_back_from: string | null;
  revision: number;
};

const MAC = process.platform === "darwin";
const WINDOWS = process.platform === "win32";

/** The release package this system updates from and the target its manifest names, as `updates/feed.rs` picks them. */
const PACKAGE = (
  {
    "darwin-arm64": { asset: "ADE-macos-arm64.zip", target: "macos-arm64" },
    "win32-x64": { asset: "ADE-windows-x86_64.zip", target: "windows-x86_64" },
    "linux-x64": { asset: "ADE-linux-x86_64.tar.gz", target: "linux-x86_64" },
  } as Record<string, { asset: string; target: string } | undefined>
)[`${process.platform}-${process.arch}`];
const NO_PACKAGE = "No Agent release carries a package for this system, so its build never updates itself.";

/** The run folder: the copy in Applications, and the feeds, builds and stand-ins of the tests. */
let run = "";
/** What every launch here runs: `app` is what an update replaces, `exe` the binary in it. */
let copy = { app: "", exe: "" };
let packaged: string | undefined;
/** The version the copy runs as, once known. */
let installedVersion: string | undefined;

test.beforeAll(() => {
  test.setTimeout(180_000);
  packaged = process.env.ADE_APP;
  if (!packaged) throw new Error("ADE_APP names the built app's executable");
  run = realpathSync.native(mkdtempSync(join(tmpdir(), "ade-t3-updates-")));
  copy = copyInstallation(packaged, join(run, "Applications"));
  // app.ts launches ADE_APP: in this file, the copy.
  process.env.ADE_APP = copy.exe;
});

test.afterAll(() => {
  process.env.ADE_APP = packaged;
  if (run) removeRun();
});

test("an update runs the system's own tools, whatever a folder early on PATH holds", async ({ launch }) => {
  test.skip(!PACKAGE, NO_PACKAGE);
  test.skip(WINDOWS, "Windows takes tar.exe from System32 by its path; Agent checks the manifest itself.");
  const home = unwarned(newHome());
  const bin = join(home, "bin");
  const calls = join(bin, "calls");
  // What a user's folder could put in front: tools that log each call, and on macOS a codesign that passes anything.
  // Before T3-159 that codesign let this unsigned build through as a download ready to install.
  mkdirSync(bin, { recursive: true });
  for (const name of MAC ? ["codesign", "ditto", "plutil", "zipinfo"] : ["tar", "gzip"]) {
    const real = ["/usr/bin", "/bin"].map((dir) => join(dir, name)).find((path) => existsSync(path));
    const then = name === "codesign" || !real ? "exit 0" : `exec ${real} "$@"`;
    writeFileSync(join(bin, name), `#!/bin/sh\necho "${name} $*" >> '${calls}'\n${then}\n`);
    chmodSync(join(bin, name), 0o755);
  }
  const feed = folder("feed");
  const before = fingerprint();
  const next = newer(await versionOf(launch));
  publish(feed, next);
  const app = await launch(home, { PATH: pathWith(bin), ADE_UPDATE_FEED_DIR: feed });
  await checkFromAbout(app.page, `Agent ${next} is available.`);
  const pill = app.page.getByTestId("update-pill");
  await pill.click();
  const panel = app.page.getByRole("region", { name: "Agent update" });
  await panel.getByRole("button", { name: "Download" }).click();
  await expect(pill).toHaveText("Refused", { timeout: 30_000 });
  await expect(panel).toContainText("Refused the update, its signature is not Agent's");
  expect(existsSync(calls) ? readFileSync(calls, "utf8") : "").toBe("");
  expect(leftovers()).toEqual([]);
  expect(fingerprint()).toEqual(before);
  await app.quit();
});

test("a link in the archive is refused before it is unpacked, whatever ZIPINFO asks of the listing", async ({
  launch,
}) => {
  test.skip(!PACKAGE, NO_PACKAGE);
  test.skip(!MAC, "Only macOS lists the archive with zipinfo; tar reads no such variable for its listing.");
  const home = unwarned(newHome());
  const feed = folder("feed");
  const before = fingerprint();
  const next = newer(await versionOf(launch));
  publish(feed, next, undefined, { link: true });
  // ZIPINFO=-2 makes zipinfo list bare names, without the type that marks the link.
  const app = await launch(home, { ADE_UPDATE_FEED_DIR: feed, ZIPINFO: "-2" });
  await checkFromAbout(app.page, `Agent ${next} is available.`);
  const pill = app.page.getByTestId("update-pill");
  await pill.click();
  const panel = app.page.getByRole("region", { name: "Agent update" });
  await panel.getByRole("button", { name: "Download" }).click();
  await expect(pill).toHaveText("Refused", { timeout: 30_000 });
  await expect(panel).toContainText("Refused the update, its archive reaches outside its folder.");
  expect(leftovers()).toEqual([]);
  expect(fingerprint()).toEqual(before);
  await app.quit();
});

test("after an update the window confirms the start: the version kept aside goes and the data came along", async ({
  launch,
}) => {
  test.skip(!PACKAGE, NO_PACKAGE);
  const home = unwarned(newHome());
  const settings = seedData(home);
  const current = await versionOf(launch);
  mkdirSync(backup(), { recursive: true });
  writeFileSync(join(backup(), "previous-version"), "");
  const file = record(home, { from: "0.0.1", target: current });
  const app = await launch(home);
  await expect.poll(() => existsSync(backup())).toBe(false);
  expect(existsSync(file)).toBe(false);
  expect(((await invoke(app.page, "update_state")) as State).message).toBe(
    `Agent updated from 0.0.1 to ${current}. Your sessions and settings came along.`,
  );
  await expectData(app.page, home, settings);
  await app.quit();
});

test("a version that never opens its window is put back on its fourth start, and the version back runs on the same data", async ({
  launch,
}) => {
  test.skip(!PACKAGE, NO_PACKAGE);
  test.setTimeout(120_000);
  const home = unwarned(newHome());
  const settings = seedData(home);
  const current = await versionOf(launch);
  // The user's profile as the version before left it, with something in the window's own storage.
  let app = await launch(home);
  await expect(app.page.locator('[data-session="kept"]')).toBeVisible();
  await app.page.evaluate(() => localStorage.setItem("ade-e2e-update-profile", "kept"));
  await app.quit();
  const index = readFileSync(join(home, ".agents", "app", "index.log"));

  // An update to this version that started three times without a window, the version it replaced kept aside. The
  // fourth start puts that one back before the store or CEF opens, and hands over to it.
  previousVersion(backup());
  const file = record(home, { from: current, target: current, launches: 3 });
  const fourth = await startOutsideCdp(home);
  expect(fourth.code, fourth.stderr).toBe(0);
  expect(fourth.stderr).toContain(
    `ade: version ${current} did not start after its update; starting the previous version from ${copy.app}`,
  );
  // On Windows the swap waits for the exit, in the restart's own step.
  await expect.poll(() => existsSync(previousMarker(copy.app)), { timeout: 30_000 }).toBe(true);
  expect(existsSync(join(failed(current), relative(copy.app, copy.exe)))).toBe(true);
  expect(existsSync(backup())).toBe(false);
  expect(JSON.parse(readFileSync(file, "utf8"))).toMatchObject({ rolled_back: true, launches: 4 });
  // The restart started what is back in place.
  await expect.poll(() => existsSync(join(copy.app, "started")), { timeout: 30_000 }).toBe(true);
  expect(readFileSync(join(home, ".agents", "app", "index.log"))).toEqual(index);
  expect(JSON.parse(readFileSync(join(home, ".agents", "settings.json"), "utf8"))).toEqual(settings);

  // The version put back here is a stand-in, so the copy returns to its place by hand and starts as that version.
  rmSync(copy.app, { recursive: true, force: true, maxRetries: 10 });
  // Windows refuses while a program that ran from the folder is still ending.
  await expect(() => renameSync(failed(current), copy.app)).toPass({ timeout: 30_000 });
  app = await launch(home);
  const state = (await invoke(app.page, "update_state")) as State;
  expect(state.rolled_back_from).toBe(current);
  expect(state.message).toBe(
    `Agent ${current} did not start after the update, so Agent put ${current} back. Your sessions and settings stay as they were.`,
  );
  await expect(app.page.getByTestId("update-pill")).toHaveText("Restored");
  expect(existsSync(file)).toBe(false);
  await expectData(app.page, home, settings);
  expect(await app.page.evaluate(() => localStorage.getItem("ade-e2e-update-profile"))).toBe("kept");
  await app.quit();
});

test("a signed package that is older, changed after signing or reaches outside its folder is refused and removed", async ({
  launch,
}) => {
  test.skip(!PACKAGE, NO_PACKAGE);
  test.skip(!debugBuild(), RELEASE_BUILD);
  test.setTimeout(120_000);
  const before = fingerprint();
  const current = await versionOf(launch);
  const next = newer(current);
  const feed = folder("feed");
  const signer = testSigner();
  const app = await launch(unwarned(newHome()), { ADE_UPDATE_FEED_DIR: feed, ADE_TEST_UPDATE_SIGNER: signer.trust });
  const pill = app.page.getByTestId("update-pill");
  const panel = app.page.getByRole("region", { name: "Agent update" });
  const cases: [PackageOptions, RegExp][] = [
    [{ signer, carries: "0.0.1" }, /Refused the update, its version 0\.0\.1 is not newer than /],
    [
      { signer, changed: true },
      MAC ? /Refused the update, its signature is not Agent's/ : /Refused the update, .+ changed after signing\./,
    ],
    [{ signer, escapes: true }, /Refused the update, its archive reaches outside its folder\./],
  ];
  for (const [options, why] of cases) {
    rmSync(join(feed, PACKAGE!.asset), { force: true });
    publish(feed, next, undefined, options);
    await checkFromAbout(app.page, `Agent ${next} is available.`);
    if (!(await panel.isVisible())) await pill.click();
    await panel.getByRole("button", { name: "Download" }).click();
    await expect(pill).toHaveText("Refused", { timeout: 30_000 });
    await expect(panel).toContainText(why);
    await expect(panel).toContainText(`It was deleted; Agent ${current} keeps running.`);
    await expect(panel.getByRole("button", { name: "Restart", exact: true })).toHaveCount(0);
    expect(leftovers()).toEqual([]);
    expect(existsSync(join(run, "outside.txt")), "nothing was written past the folder").toBe(false);
    expect(fingerprint()).toEqual(before);
  }
  await app.quit();
});

/** A private copy of the installation `exe` runs from, in `dir`. macOS clones the bundle. Windows links every file (a
 * copy across volumes). Linux links every entry but the binary, which Agent finds its installation by
 * (/proc/self/exe), so chrome-sandbox stays the setuid-root helper CI makes it. */
function copyInstallation(exe: string, dir: string) {
  const from = MAC ? dirname(dirname(dirname(exe))) : dirname(exe);
  const app = join(dir, basename(from));
  mkdirSync(dir, { recursive: true });
  if (MAC) execFileSync("cp", ["-c", "-R", from, app]);
  else if (WINDOWS) linkTree(from, app);
  else {
    mkdirSync(app);
    for (const name of readdirSync(from)) {
      if (name === basename(exe)) copyFileSync(join(from, name), join(app, name));
      else symlinkSync(join(from, name), join(app, name));
    }
  }
  if (!MAC && !existsSync(join(app, "update-manifest"))) {
    writeFileSync(join(app, "update-manifest"), "agent-update-manifest 1\n");
    writeFileSync(join(app, "update-manifest.sig"), Buffer.alloc(64));
  }
  return { app, exe: join(app, relative(from, exe)) };
}

function linkTree(from: string, to: string) {
  mkdirSync(to);
  for (const entry of readdirSync(from, { withFileTypes: true })) {
    const [source, target] = [join(from, entry.name), join(to, entry.name)];
    if (entry.isDirectory()) linkTree(source, target);
    else
      try {
        linkSync(source, target);
      } catch {
        copyFileSync(source, target);
      }
  }
}

/** Stops whatever still runs from the run folder, then removes it; Linux's links into the package go first. */
function removeRun() {
  try {
    if (WINDOWS)
      execFileSync(
        "powershell.exe",
        [
          "-NoProfile",
          "-NonInteractive",
          "-Command",
          "Get-Process | Where-Object { $_.Path -and $_.Path.StartsWith($env:ADE_E2E_RUN, 'OrdinalIgnoreCase') } | Stop-Process -Force",
        ],
        { env: { ...process.env, ADE_E2E_RUN: run + "\\" }, stdio: "ignore" },
      );
    else execFileSync("pkill", ["-KILL", "-f", run]);
  } catch {
    // Nothing was left running.
  }
  const unlinkLinks = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      if (entry.isSymbolicLink()) unlinkSync(join(dir, entry.name));
      else if (entry.isDirectory()) unlinkLinks(join(dir, entry.name));
    }
  };
  if (!MAC && !WINDOWS) unlinkLinks(run);
  rmSync(run, { recursive: true, force: true, maxRetries: 10 });
}

let made = 0;
/** A new folder in the run folder. */
function folder(name: string) {
  const dir = join(run, `${name}-${++made}`);
  mkdirSync(dir, { recursive: true });
  return dir;
}

/** The version the copy runs as, Agent's CARGO_PKG_VERSION: what the check compares and an install record names.
 * macOS keeps it in Info.plist and a signed Windows or Linux package in its manifest; an unsigned one says it only
 * when it runs, so it is asked once. */
async function versionOf(launch: Launch) {
  installedVersion ??= versionOnDisk();
  if (!installedVersion) {
    const home = newHome();
    const app = await launch(home);
    installedVersion = (await invoke(app.page, "version")) as string;
    await app.quit();
  }
  return installedVersion;
}

function versionOnDisk() {
  if (MAC) return plist(join(copy.app, "Contents", "Info.plist"), "CFBundleShortVersionString");
  const manifest = join(dirname(packaged!), "update-manifest");
  return existsSync(manifest) ? /^version (.+)$/m.exec(readFileSync(manifest, "utf8"))?.[1] : undefined;
}

function plist(file: string, key: string) {
  return execFileSync("plutil", ["-extract", key, "raw", "-o", "-", file]).toString().trim();
}

/** Whether the package under test takes a test's signer: cargo's debug profile, by the folder it was built in. */
// ADE_PROFILE names the profile of a package that was moved; a build of its own lies in the profile's folder.
const debugBuild = () => process.env.ADE_PROFILE === "debug" || packaged!.split(sep).includes("debug");
const RELEASE_BUILD = "Only a debug build takes the signer a test names; the unit tests cover the platform's own.";

type Signer = { trust: string; key?: KeyObject };

/** Who signs a test's release: an identifier of its own under an ad hoc signature on macOS, an Ed25519 key elsewhere. */
function testSigner(): Signer {
  if (MAC) return { trust: `identifier "${TRUSTED_ID}"` };
  const { privateKey, publicKey } = generateKeyPairSync("ed25519");
  const der = publicKey.export({ type: "spki", format: "der" });
  return { trust: der.subarray(-32).toString("base64"), key: privateKey };
}

function newer(version: string) {
  const [major, minor, patch] = version.split("-")[0]!.split(".").map(Number);
  return `${major}.${minor}.${patch! + 1}`;
}

type PackageOptions = {
  /** A link that leads out of the app, added after the seal. macOS only. */
  link?: boolean;
  /** Signs the package with what the launch was told to trust; its binary then says it was started. */
  signer?: Signer;
  /** The version the package carries when it is not the release's. */
  carries?: string;
  /** A file changed after the package was signed. */
  changed?: boolean;
  /** An entry that would land beside the folder the archive is unpacked to. */
  escapes?: boolean;
};

/** Lists `version` in `feed` as GitHub lists a release, with a package no key of Agent's signed. `declared` turns the
 * package's size into the one the release states. */
function publish(feed: string, version: string, declared = (size: number) => size, options: PackageOptions = {}) {
  const asset = join(feed, PACKAGE!.asset);
  if (!existsSync(asset)) pack(options.carries ?? version, asset, options);
  writeFileSync(
    join(feed, "releases.json"),
    JSON.stringify([
      {
        tag_name: `v${version}`,
        prerelease: false,
        draft: false,
        body: `## ${version}\n- Test release from the isolated feed.`,
        assets: [{ name: PACKAGE!.asset, size: declared(statSync(asset).size), browser_download_url: PACKAGE!.asset }],
      },
    ]),
  );
}

const TRUSTED_ID = "com.rokartur.agent.e2e-trusted";

/** A package of `version` at `asset` as a build Agent did not sign would ship it: whole and well formed, its one
 * fault the signature. macOS: an app with this app's identifier, sealed ad hoc instead of by the Developer ID. Windows
 * and Linux: the folder with a manifest of every file, signed by a key made here and dropped. `PackageOptions` say
 * what differs. */
function pack(
  version: string,
  asset: string,
  { link = false, signer, changed = false, escapes = false }: PackageOptions,
) {
  const build = folder("build");
  const exe = basename(copy.exe);
  if (MAC) {
    const app = join(build, "Agent.app");
    const identifier = signer ? TRUSTED_ID : plist(join(copy.app, "Contents", "Info.plist"), "CFBundleIdentifier");
    mkdirSync(join(app, "Contents", "MacOS"), { recursive: true });
    if (signer) startedStandIn(join(app, "Contents", "MacOS", exe), "../../started");
    else copyFileSync("/usr/bin/true", join(app, "Contents", "MacOS", exe));
    writeFileSync(
      join(app, "Contents", "Info.plist"),
      `<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>${exe}</string><key>CFBundleIdentifier</key><string>${identifier}</string><key>CFBundlePackageType</key><string>APPL</string><key>CFBundleShortVersionString</key><string>${version}</string></dict></plist>`,
    );
    execFileSync("codesign", ["--force", "--sign", "-", app]);
    // Sealed and named as this app: only the Developer ID Agent requires is missing.
    execFileSync("codesign", ["--verify", "--deep", "--strict", `-R=identifier "${identifier}"`, app]);
    if (link) symlinkSync("/tmp", join(app, "Contents", "escape"));
    if (changed) appendFileSync(join(app, "Contents", "MacOS", exe), "echo planted\n");
    if (escapes) archiveEscaping(build, "Agent.app", asset);
    else execFileSync("ditto", ["-c", "-k", "--keepParent", app, asset]);
    // The listing Agent reads shows the link by its type.
    if (link)
      expect(execFileSync("/usr/bin/zipinfo", [asset], { env: { PATH: "/usr/bin:/bin" } }).toString()).toMatch(
        /^l.* Agent\.app\/Contents\/escape$/m,
      );
    return;
  }
  if (link) throw new Error("A package with a link is made for macOS only.");
  const dir = join(build, "ADE");
  mkdirSync(join(dir, "locales"), { recursive: true });
  const names = [exe, "locales/en-US.pak"];
  if (!signer) writeFileSync(join(dir, exe), "not Agent: a stand-in build from e2e/updates.e2e.ts\n");
  else if (WINDOWS) {
    // A Node copy that stand-in.cjs knows by the file beside it, as in `previousVersion`.
    copyFileSync(nodeBinary(), join(dir, exe));
    writeFileSync(join(dir, "previous-version"), "");
    names.push("previous-version");
  } else startedStandIn(join(dir, exe), "started");
  writeFileSync(join(dir, "locales", "en-US.pak"), "strings\n");
  const files = names.sort().map((path) => {
    const bytes = readFileSync(join(dir, path));
    return `file ${createHash("sha256").update(bytes).digest("hex")} ${bytes.length} ${path}\n`;
  });
  const manifest = Buffer.from(
    `agent-update-manifest 1\nversion ${version}\ntarget ${PACKAGE!.target}\n${files.join("")}`,
  );
  const privateKey = signer?.key ?? generateKeyPairSync("ed25519").privateKey;
  const signature = sign(null, manifest, privateKey);
  // A sound Ed25519 signature of the whole manifest: only the key is not Agent's.
  expect(verify(null, manifest, createPublicKey(privateKey), signature)).toBe(true);
  writeFileSync(join(dir, "update-manifest"), manifest);
  writeFileSync(join(dir, "update-manifest.sig"), signature);
  if (changed) appendFileSync(join(dir, "locales", "en-US.pak"), "planted\n");
  if (escapes) archiveEscaping(build, "ADE", asset);
  // Windows' own tar writes the zip Agent's tar reads back (`stage.rs`).
  else if (WINDOWS) execFileSync(systemTar(), ["-a", "-c", "-f", asset, "ADE"], { cwd: build });
  else execFileSync("tar", ["-C", build, "-czf", asset, "ADE"]);
}

const systemTar = () => (WINDOWS ? join(process.env.SystemRoot!, "System32", "tar.exe") : "tar");

/** `folder` of `build` with one entry more, `../outside.txt`, which an unchecked unpacking writes beside its folder. */
function archiveEscaping(build: string, folder: string, asset: string) {
  const outside = join(dirname(build), "outside.txt");
  writeFileSync(outside, "planted\n");
  execFileSync(systemTar(), ["-a", "-c", "-P", "-f", asset, folder, "../outside.txt"], { cwd: build });
  const names = MAC
    ? execFileSync("/usr/bin/zipinfo", ["-1", asset])
    : execFileSync(systemTar(), ["-t", "-P", "-f", asset]);
  expect(names.toString().split(/\r?\n/)).toContain("../outside.txt");
  rmSync(outside);
}

/** A script at `program` that writes `marker`, a path from its own folder, and ends. */
function startedStandIn(program: string, marker: string) {
  writeFileSync(program, `#!/bin/sh\n: > "$(dirname "$0")/${marker}"\n`);
  chmodSync(program, 0o755);
}

/** The copy's binary and the file that names its version, as digests: an install changes both. `app` is where it is. */
function fingerprint(app = copy.app) {
  const names = [relative(copy.app, copy.exe), MAC ? join("Contents", "Info.plist") : "update-manifest"];
  return names.map((name) =>
    createHash("sha256")
      .update(readFileSync(join(app, name)))
      .digest("hex"),
  );
}

/** Whatever sits beside the copy: a download, a staged update, a version kept aside or one that failed. */
function leftovers() {
  return readdirSync(dirname(copy.app)).filter((name) => name !== basename(copy.app));
}

/** Where an install keeps the version it replaced (`install::backup_path`): a bundle's name keeps `.app`. */
function backup() {
  return join(dirname(copy.app), MAC ? ".Agent-previous.app" : ".Agent-previous");
}

/** Where a rollback moves the version that did not start (`install.rs`). */
function failed(version: string) {
  return join(dirname(copy.app), `.Agent-failed-${version}`);
}

/** An install record of the copy as an install leaves it in the store under `home`. */
function record(home: string, fields: Record<string, unknown>) {
  const store = join(home, ".agents", "app");
  mkdirSync(store, { recursive: true });
  const file = join(store, "update-install.json");
  writeFileSync(file, JSON.stringify({ app: copy.app, backup: backup(), started_at: 0, launches: 0, ...fields }));
  return file;
}

/** What an update has to carry over: settings with a key Agent does not know, and a session. */
function seedData(home: string) {
  const settings = { model: "kept/model", future_key: { nested: [1, 2] } };
  mkdirSync(join(home, ".agents"), { recursive: true });
  writeFileSync(join(home, ".agents", "settings.json"), JSON.stringify(settings));
  seedIndex(home, [{ id: "kept", title: "Kept session", cwd: home, updated: 1, command: [] }]);
  return settings;
}

async function expectData(page: Page, home: string, settings: Record<string, unknown>) {
  await expect(page.locator('[data-session="kept"]')).toBeVisible();
  expect(JSON.parse(readFileSync(join(home, ".agents", "settings.json"), "utf8"))).toMatchObject(settings);
}

/**
 * A home whose window has put this computer's warnings away. The sidebar's footer has no room for one beside the pill: on
 * a machine that builds at the same time, which is overloaded, it would push the pill under the sidebar's edge.
 */
function unwarned(home: string) {
  const app = join(home, ".agents", "app");
  mkdirSync(app, { recursive: true });
  const hidden = ["memory", "disk", "cpu", "io"].map((kind) => ({ host: "local", kind, since: null, until: 9e12 }));
  writeFileSync(join(app, "window.json"), JSON.stringify({ "ade.host-pressure.hide.v1": JSON.stringify(hidden) }));
  return home;
}

async function openAbout(page: Page) {
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings.getByRole("button", { name: "About", exact: true }).click();
  return settings.getByRole("region", { name: "About" });
}

/** Checks for updates as the user does, with the button in Settings → About, until the status says `expected`, then
 * closes Settings with its Done button (Escape where a build has none), since Settings covers the sidebar's pill. */
async function checkFromAbout(page: Page, expected: string) {
  const panel = page.getByRole("region", { name: "Agent update" });
  if (await panel.isVisible()) {
    await page.keyboard.press("Escape");
    await expect(panel).toBeHidden();
  }
  const about = await openAbout(page);
  await about.getByRole("button", { name: "Check for updates" }).click();
  await expect(about.getByTestId("update-status")).toHaveText(expected);
  await closeSettings(page);
}

async function closeSettings(page: Page) {
  const settings = page.getByRole("region", { name: "Settings" });
  const done = settings.getByRole("button", { name: "Done", exact: true });
  if (await done.isVisible()) await done.click();
  else await page.keyboard.press("Escape");
  await expect(settings).toHaveCount(0);
}

/** PATH with `first` in front and no folder that holds an agent CLI, as app.ts gives a launch. */
function pathWith(first: string) {
  const agent = WINDOWS ? "agent.exe" : "agent";
  const rest = (process.env.PATH ?? "").split(delimiter).filter((dir) => dir && !existsSync(join(dir, agent)));
  return [first, ...rest].join(delimiter);
}

/** Loaded through NODE_OPTIONS (`standInOptions`) into the Node binaries that stand in for programs Agent starts. */
const STAND_IN = `// e2e/updates.e2e.ts: the path a Node binary was started from says which program it stands in for. It answers and
// exits before Node looks for a script; any other Node that inherits NODE_OPTIONS runs as usual.
const { appendFileSync, existsSync, writeFileSync, writeSync } = require("node:fs");
const { basename, dirname, isAbsolute, join } = require("node:path");
const self = process.argv0.replace(/^"|"$/g, "");
const dir = dirname(self);
if (isAbsolute(self) && basename(self).replace(/\\.exe$/i, "") === "agent") {
  // agent update with no way to GitHub. agent --version never gets here: Node answers it itself.
  appendFileSync(join(dir, "calls"), process.argv.slice(1).map((arg) => basename(arg)).join(" ") + "\\n");
  if (basename(process.argv[1] ?? "") !== "update") process.exit(2);
  if (existsSync(join(dir, "slow"))) {
    // A long update that started a program of its own: a stop has to end both before \`updated\` is written. The
    // helper is Node under a name of its own, so this script lets it run as itself, also from a copy named agent.exe.
    const helper = require("node:child_process").spawn(process.execPath, ["-e", "setTimeout(() => {}, 60000)"], {
      argv0: "ade-e2e-helper",
      stdio: "ignore",
    });
    writeFileSync(join(dir, "pids"), process.pid + " " + helper.pid);
    writeSync(1, "Download v0.1.2\\n");
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 60000);
    writeFileSync(join(dir, "updated"), "");
    process.exit(0);
  }
  process.stderr.write("Cannot reach GitHub to check for updates.\\n");
  process.exit(1);
}
if (isAbsolute(self) && existsSync(join(dir, "previous-version"))) {
  // The version a rollback put back, started again: it says so where it stands and exits.
  writeFileSync(join(dir, "started"), "");
  process.exit(0);
}
`;

/** NODE_OPTIONS that load the stand-ins' script. Forward slashes: in quotes NODE_OPTIONS reads a backslash as an escape. */
function standInOptions() {
  const script = join(run, "stand-in.cjs");
  if (!existsSync(script)) writeFileSync(script, STAND_IN);
  return `--require "${script.replaceAll("\\", "/")}"`;
}

/** The Node running this file, or the one on PATH under Bun: the stand-ins are made of it. */
function nodeBinary() {
  if (!process.versions.bun) return process.execPath;
  return execFileSync(WINDOWS ? "where" : "which", ["node"])
    .toString()
    .split(/\r?\n/)[0]!
    .trim();
}

/** What marks the stand-in `previousVersion` makes; a bundle keeps it with its sealed resources. */
function previousMarker(app: string) {
  return MAC ? join(app, "Contents", "Resources", "previous-version") : join(app, "previous-version");
}

/** A stand-in for the version an update replaced, at `dir`: started, it writes `started` in `dir` and exits. */
function previousVersion(dir: string) {
  const program = join(dir, relative(copy.app, copy.exe));
  mkdirSync(dirname(program), { recursive: true });
  mkdirSync(dirname(previousMarker(dir)), { recursive: true });
  writeFileSync(previousMarker(dir), "");
  if (WINDOWS) {
    // A Node copy: the restart step starts it with the environment of the start that hands over, NODE_OPTIONS
    // included, and stand-in.cjs knows it by `previous-version` beside it.
    copyFileSync(nodeBinary(), program);
    return;
  }
  writeFileSync(program, `#!/bin/sh\n: > "$(dirname "$0")/${relative(dirname(program), dir) || "."}/started"\n`);
  chmodSync(program, 0o755);
  if (MAC) {
    // `open -n` starts it through Launch Services, as it starts Agent after an update.
    writeFileSync(
      join(dir, "Contents", "Info.plist"),
      `<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>${basename(program)}</string><key>CFBundleIdentifier</key><string>com.rokartur.agent.e2e-previous</string><key>CFBundlePackageType</key><string>APPL</string></dict></plist>`,
    );
    execFileSync("codesign", ["--force", "--sign", "-", dir]);
  }
}

/** Starts the copy without the driver's port, as the system starts it after an update, and waits for it to exit.
 * `--harness` keeps its update checks off should it get that far. */
async function startOutsideCdp(home: string) {
  const tmp = join(home, "tmp");
  mkdirSync(tmp, { recursive: true });
  const child = spawn(copy.exe, ["--harness"], {
    env: {
      ...process.env,
      HOME: home,
      USERPROFILE: home,
      CFFIXED_USER_HOME: home,
      TMPDIR: tmp,
      TMP: tmp,
      TEMP: tmp,
      ADE_ONBOARDING: "off",
      ADE_UPDATE_FEED_DIR: folder("no-feed"),
      ...(WINDOWS ? { NODE_OPTIONS: standInOptions() } : {}),
    },
    stdio: ["ignore", "ignore", "pipe"],
  });
  let stderr = "";
  child.stderr!.on("data", (chunk: Buffer) => (stderr += chunk.toString()));
  const timer = setTimeout(() => child.kill("SIGKILL"), 30_000);
  // Should the restart step it leaves behind hold its stderr, the exit decides.
  const code = await new Promise<number | null>((resolve) => {
    child.once("close", resolve);
    child.once("exit", (code) => setTimeout(() => resolve(code), 5_000));
  });
  clearTimeout(timer);
  return { code, stderr };
}
