// WIN-20: the operating system opens `agent://` links in Agent, the running one or one it has to start
// (plans/ade-t3-evidence/links-w1.md). `desktop-links.e2e.ts` hands links over as a launch does and covers what each one
// does; here the system's own opener delivers them.
//
// The links of the user running this stay theirs. macOS gets a copy of the bundle with an identifier of its own, which
// every link is sent to by name (`open -a`) and which is unregistered at the end; that the bundle claims the scheme is
// read from its Info.plist. Linux writes the entry and the default handler to
// folders of the test's home. Windows has one place for both, the user's registry, so that part runs on CI alone.
import { execFileSync, execSync, spawn, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, realpathSync, rmSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { chromium, type Page } from "@playwright/test";
import { expect, invoke, pageTargets, sandboxEnv, test } from "./app";
import { added, composer, desktopHome, FAST, front, sent, sessions } from "./desktop-fixtures";

test.describe.configure({ timeout: 180_000 });

const SOON = { timeout: 20_000 };
const PLIST = "/usr/libexec/PlistBuddy";
const LSREGISTER =
  "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

const run = (program: string, args: string[], env = process.env) =>
  execFileSync(program, args, { env, encoding: "utf8", timeout: 60_000 }).trim();

/** What the system runs `agent://` links with. */
type System = {
  /** What the app's own launch needs for its links to come from the system. */
  env: Record<string, string>;
  /** Waits until the running app is what the system opens links with. */
  ready: () => Promise<void>;
  /** Opens a link as a click on one does. `port` is where a start of the closed app answers. */
  open: (link: string, port: number) => void;
  /** Leaves the system as it was. */
  restore: () => Promise<void>;
};

/** macOS: the app that opens `agent://` links by default. */
const macDefault = () =>
  run("osascript", [
    "-l",
    "JavaScript",
    "-e",
    `ObjC.import("AppKit");
     const app = $.NSWorkspace.sharedWorkspace.URLForApplicationToOpenURL($.NSURL.URLWithString("agent://threads/a"));
     app.isNil() ? "" : app.path.js`,
  ]);

function macSystem(home: string): System {
  const original = process.env.ADE_APP!;
  const bundle = dirname(dirname(dirname(original)));
  const before = macDefault();
  const plist = join("Contents", "Info.plist");
  expect(run(PLIST, ["-c", "Print :CFBundleURLTypes:0:CFBundleURLSchemes:0", join(bundle, plist)])).toBe("agent");
  // In a folder of the test's own: one beside the original may be on a disk macOS asks the user about.
  const folder = realpathSync.native(mkdtempSync(join(tmpdir(), "ade-t3-e2e-links-")));
  const copy = join(folder, "Agent links test.app");
  run("cp", ["-cR", bundle, copy]);
  run(PLIST, ["-c", "Set :CFBundleIdentifier com.rokartur.agent.e2e-links", join(copy, plist)]);
  // macOS gives a scheme to the app opened last of those that claim it, whatever its rank, so the copy claims none.
  run(PLIST, ["-c", "Delete :CFBundleURLTypes", join(copy, plist)]);
  run("codesign", ["--force", "--sign", "-", "--preserve-metadata=entitlements", copy]);
  process.env.ADE_APP = join(copy, "Contents", "MacOS", basename(original));
  return {
    env: {},
    ready: async () => {},
    open: (link, port) => {
      const passed = /^(?:HOME|USERPROFILE|CFFIXED_USER_HOME|TMPDIR|TMP|TEMP|PATH|ADE_ONBOARDING|ADE_FAKE_.+)$/;
      const env = Object.entries(sandboxEnv(home, FAST)).filter(([name]) => passed.test(name));
      // --env and --args count only for a start: the running app gets the link alone, as `open-url`.
      const start = env.flatMap(([name, value]) => ["--env", `${name}=${value}`]);
      run("open", ["-a", copy, ...start, link, "--args", `--remote-debugging-port=${port}`]);
    },
    restore: async () => {
      process.env.ADE_APP = original;
      // One the test started and never reached.
      spawnSync("pkill", ["-KILL", "-f", copy]);
      // Its helper for notifications is registered too, and a start by the system leaves preferences in the real home.
      spawnSync(LSREGISTER, ["-u", join(copy, "Contents", "Frameworks", "ade-tauri Helper (Alerts).app")]);
      spawnSync("defaults", ["delete", "com.rokartur.agent.e2e-links"]);
      rmSync(join(homedir(), "Library", "Preferences", "com.rokartur.agent.e2e-links.plist"), { force: true });
      run(LSREGISTER, ["-u", copy]);
      rmSync(folder, { recursive: true, force: true });
      expect(macDefault(), "the links open where they did").toBe(before);
    },
  };
}

function linuxSystem(home: string): System {
  const env = {
    ADE_DESKTOP_REGISTER_LINKS: "on",
    XDG_DATA_HOME: join(home, ".local", "share"),
    XDG_CONFIG_HOME: join(home, ".config"),
  };
  const entry = "com.rokartur.agent.links.desktop";
  return {
    env,
    ready: async () => {
      const query = () =>
        run("xdg-mime", ["query", "default", "x-scheme-handler/agent"], sandboxEnv(home, { ...FAST, ...env }));
      await expect.poll(query, SOON).toBe(entry);
      const text = readFileSync(join(env.XDG_DATA_HOME, "applications", entry), "utf8");
      expect(text).toContain("NoDisplay=true\n");
      expect(text).toContain(process.env.ADE_APP!);
    },
    // Not waited for: a generic xdg-open runs the app it starts as its own child.
    open: (link) =>
      void spawn("xdg-open", [link], {
        env: sandboxEnv(home, { ...FAST, ...env }),
        stdio: "inherit",
        detached: true,
      }).unref(),
    restore: async () => {},
  };
}

function windowsSystem(home: string): System {
  const key = String.raw`HKCU\Software\Classes\agent`;
  const command = () => {
    try {
      return run("reg", ["query", String.raw`${key}\shell\open\command`, "/ve"]);
    } catch {
      return "";
    }
  };
  expect(command(), "nothing on this runner has the links yet").toBe("");
  const env = { ADE_DESKTOP_REGISTER_LINKS: "on" };
  return {
    env,
    ready: async () => {
      await expect.poll(command, SOON).toContain(`"${process.env.ADE_APP}" --remote-debugging-port=`);
      expect(command()).toContain('"%1"');
    },
    open: (link) => {
      execSync(`start "" "${link}"`, {
        env: sandboxEnv(home, { ...FAST, ...env }),
        stdio: "ignore",
        timeout: 60_000,
      });
    },
    restore: async () => {
      if (command()) run("reg", ["delete", key, "/f"]);
    },
  };
}

/** The main window of an app the system started: this process is not its parent, so it is found by its own port. */
async function attach(port: number) {
  let found: { page: Page; kill: () => void; quit: () => Promise<void> } | undefined;
  await expect(async () => {
    const browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`, { timeout: 5_000 });
    const page = browser
      .contexts()
      .flatMap((context) => context.pages())
      .find((page) => /^(?:https?:\/\/tauri\.localhost|tauri:\/\/localhost)\//.test(page.url()));
    if (!page) {
      await browser.close();
      throw new Error("The app has not opened its window yet");
    }
    const { processInfo } = await (await browser.newBrowserCDPSession()).send("SystemInfo.getProcessInfo");
    const pid = processInfo.find((row) => row.type === "browser")!.id;
    const alive = () => {
      try {
        return process.kill(pid, 0);
      } catch {
        return false;
      }
    };
    found = {
      page,
      kill: () => void (alive() && process.kill(pid, "SIGKILL")),
      quit: async () => {
        await invoke(page, "quit").catch(() => {});
        await browser.close();
        await expect.poll(alive, { timeout: 30_000, message: "the started app quit" }).toBe(false);
      },
    };
  }).toPass({ timeout: 60_000 });
  return found!;
}

test("WIN-20: the system opens links in the running app and starts a closed one with its link", async ({ launch }) => {
  test.skip(process.platform === "win32" && !process.env.CI, "it takes agent:// links over in the user's registry");
  const home = desktopHome([
    { id: "b", title: "B" },
    { id: "a", title: "A" },
  ]);
  const systems: Partial<Record<NodeJS.Platform, (home: string) => System>> = {
    darwin: macSystem,
    linux: linuxSystem,
    win32: windowsSystem,
  };
  const system = systems[process.platform]!(home);
  let started: Awaited<ReturnType<typeof attach>> | undefined;
  try {
    const app = await launch(home, { ...FAST, ...system.env });
    const { page, port } = app;
    await system.ready();
    await front(page, "a");
    const windows = (await pageTargets(port)).length;

    // A session link opens the session it names.
    system.open("agent://threads/b", port);
    await front(page, "b");
    system.open("agent://threads/a", port);
    await front(page, "a");

    // A prompt link opens a session with the prompt in its draft, sent to nobody.
    const before = await sessions(page);
    system.open("agent://new?prompt=from+the+system&provider=nobody", port);
    await expect.poll(async () => (await added(page, before)).length, SOON).toBe(1);
    const [session] = await added(page, before);
    await front(page, session!.id);
    await expect(composer(page)).toHaveValue("from the system", SOON);
    expect(await sent(page, session!.id)).toHaveLength(0);

    // A pairing link asks to pair with the computer it names, directly. Nothing listens on that port, and nothing is sent.
    system.open(`agent://pair?url=${encodeURIComponent("http://127.0.0.1:9/pair#token=ABCDEFGHJKMN")}`, port);
    const question = page.getByRole("dialog", { name: "Link the computer at http://127.0.0.1:9?", exact: true });
    await expect(question).toBeVisible(SOON);
    await question.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    expect((await pageTargets(port)).length, "the running app took every link").toBe(windows);

    // Closed, the app is started by the link and opens the session it names, not the one that was in front.
    system.open("agent://threads/a", port);
    await front(page, "a");
    await app.quit();
    system.open("agent://threads/b", port);
    started = await attach(port);
    await front(started.page, "b");
    expect(await invoke(started.page, "desktop_take_links"), "the link was taken once").toEqual([]);
    await started.quit();
  } finally {
    started?.kill();
    await system.restore();
  }
});
