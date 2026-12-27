// NTF-05: a click on the notification the system shows opens its session where it is by then
// (plans/ade-t3-evidence/notification-click-w1.md). activity.e2e.ts covers the same with the in-app notice.
//
// Linux gets a session bus and a notification server (dunst) of the test's own on a disposable X display, and xdotool
// clicks. Windows shows its own toast, so that part runs on CI alone; there a toast goes away once the user is back in
// Agent, so the test posts it with the window behind and changes the session as another client would. macOS gets a copy
// of the bundle with an identifier of its own, which no one has allowed to notify: there notification-click.m reads what
// the system's center holds and makes the call of a click, so the banner itself is the one part the macOS run does not
// show.
import { execFileSync, spawn, spawnSync, type ChildProcess } from "node:child_process";
import { existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { enableThreadWindows, expect, invoke, pageTargets, sandboxEnv, test, withPopup } from "./app";
import { openBrowser } from "./browser-helpers";
import { chat, desktopHome, FAST, front, menuAction, sessions } from "./desktop-fixtures";
import { copyMacBundle, LSREGISTER, run as system } from "./mac-bundle";
import { POWERSHELL } from "./native-chooser";

const SOON = { timeout: 30_000 };
const has = (tool: string) => spawnSync("sh", ["-c", `command -v ${tool}`]).status === 0;
const helper = process.platform === "darwin" ? process.env.ADE_TEST_NATIVE_MENU : undefined;
const ready = {
  darwin: !!helper,
  // The clicks land on a display no one looks at.
  linux: process.env.ADE_TEST_ISOLATED_X11 === "1" && ["dunst", "dbus-daemon", "xdotool"].every(has),
  win32: !!process.env.CI,
}[process.platform as string];

test.describe.configure({ timeout: 180_000 });
test.skip(
  !ready,
  "needs desktop-native.swift on macOS, dunst and xdotool on a display of its own on Linux, CI on Windows",
);

/** The notifications of one system, as a person sees and clicks them. */
type Center = {
  /** What the app's launch needs to post here. */
  env: Record<string, string>;
  /** The titles of the notifications that wait for a click. */
  shown: () => string[];
  click: (title: string) => void;
  /** Windows: leaves the app's window on screen without the user in it, or clicks it. */
  leave?: (pid: number) => void;
  comeBack?: (pid: number) => void;
  /** Windows: Do not disturb, and the texts of the notification center. */
  quiet?: (on: boolean) => void;
  center?: () => string[];
  stop: () => void;
};

function linuxCenter(home: string): Center {
  const bus = join(home, "bus");
  const env = { DBUS_SESSION_BUS_ADDRESS: `unix:path=${bus}` };
  const config = join(home, "dunstrc");
  const script = join(home, "dunst-shown.sh");
  const seen = join(home, "dunst-shown");
  writeFileSync(seen, "");
  writeFileSync(script, `#!/bin/sh\nprintf '%s\\n' "$DUNST_SUMMARY" >>'${seen}'\n`, { mode: 0o755 });
  // One notice in the corner, kept until the click, which takes the action the app offers as a desktop's own does.
  writeFileSync(
    config,
    `[global]\nwidth = 400\nheight = 120\norigin = top-left\noffset = 0x0\nmouse_left_click = do_action, close_current\n[urgency_normal]\ntimeout = 0\n[seen]\nsummary = "*"\nscript = "${script}"\n`,
  );
  const children: ChildProcess[] = [
    spawn("dbus-daemon", ["--session", "--nofork", `--address=${env.DBUS_SESSION_BUS_ADDRESS}`], { stdio: "inherit" }),
  ];
  for (let i = 0; i < 100 && !existsSync(bus); i++) spawnSync("sleep", ["0.1"]);
  const options = { env: sandboxEnv(home, env) };
  children.push(spawn("dunst", ["-conf", config], { ...options, stdio: "inherit" }));
  return {
    env,
    shown: () => {
      const displayed = spawnSync("dunstctl", ["count", "displayed"], {
        ...options,
        encoding: "utf8",
        timeout: 10_000,
      });
      return Number(displayed.stdout) > 0 ? readFileSync(seen, "utf8").trim().split("\n") : [];
    },
    click: () => {
      // A window manager keeps notices above the windows; this display has none.
      system("xdotool", ["search", "--onlyvisible", "--class", "dunst", "windowraise"]);
      system("xdotool", ["mousemove", "60", "20", "click", "1"]);
    },
    stop: () => {
      for (const child of children.reverse()) child.kill("SIGKILL");
    },
  };
}

function windowsCenter(): Center {
  const run = (...args: string[]) =>
    execFileSync("powershell.exe", [...POWERSHELL, ...args], { encoding: "utf8", timeout: 60_000 });
  run("allow-toasts");
  return {
    env: {},
    shown: () => JSON.parse(run("toasts")) as string[],
    click: (title) => void run("click-toast", title),
    leave: (pid) => void run("step-back", String(pid)),
    comeBack: (pid) => void run("come-back", String(pid)),
    quiet: (on) => void run("quiet", on ? "On" : "Off"),
    center: () => JSON.parse(run("center")) as string[],
    stop: () => {
      spawnSync("reg", ["delete", String.raw`HKCU\Software\Classes\AppUserModelId\com.rokartur.ade`, "/f"]);
    },
  };
}

function macCenter(home: string): Center {
  const library = join(home, "notification-click.dylib");
  const source = join(import.meta.dirname, "notification-click.m");
  system("xcrun", [
    "clang",
    "-dynamiclib",
    "-fobjc-arc",
    "-framework",
    "AppKit",
    "-framework",
    "UserNotifications",
    "-o",
    library,
    source,
  ]);
  // The app posts under the identifier compiled into it, so the copy carries another of the same length there too.
  const [own, other] = ["com.rokartur.agent", "com.rokartur.t3e2e"];
  const { copy, remove } = copyMacBundle(other, "Agent notification test", (bundle) => {
    const program = join(bundle, "Contents", "MacOS", basename(process.env.ADE_APP!));
    // In place: a debug build is longer than a string can be.
    const bytes = readFileSync(program);
    for (let at = bytes.indexOf(own); at >= 0; at = bytes.indexOf(own, at + own.length))
      bytes.write(other, at, "latin1");
    writeFileSync(program, bytes);
  });
  // The center takes notifications of an app that LaunchServices knows.
  system(LSREGISTER, ["-f", copy]);
  const titles = join(home, "titles");
  return {
    env: { DYLD_INSERT_LIBRARIES: library, ADE_TEST_NOTICES: home },
    shown: () => {
      rmSync(titles, { force: true });
      writeFileSync(join(home, "list"), "");
      for (let i = 0; i < 50 && !existsSync(titles); i++) spawnSync("sleep", ["0.1"]);
      return JSON.parse(readFileSync(titles, "utf8")) as string[];
    },
    click: (title) => writeFileSync(join(home, "click"), title),
    stop: remove,
  };
}

/** The windows of a macOS app that are minimized. */
const minimized = (pid: number) =>
  (JSON.parse(system(helper!, [String(pid), "windows"])) as { minimized: boolean }[]).filter((one) => one.minimized)
    .length;

async function postTo(page: Page) {
  const setting = (name: string, value: unknown) =>
    invoke(page, "set_setting", { project: null, path: ["notifications", name], value });
  await setting("inAppNotificationsEnabled", false);
  await setting("notificationMode", "notifications");
  return (id: string) => invoke(page, "send_prompt", { id, text: "Check this", attachments: [] });
}

const center = { darwin: macCenter, linux: linuxCenter, win32: windowsCenter }[process.platform as string]!;

for (const change of ["move", "lane", "popup", "delete"] as const) {
  test(`NTF-05: a click on the system's notification finds the session after a ${change}`, async ({ launch }) => {
    const title = `Notice ${change} ${process.pid}`;
    const home = desktopHome([
      { id: "target", title },
      { id: "active", title: "Active" },
    ]);
    const notices = center(home);
    try {
      const app = await launch(home, { ...FAST, ...notices.env });
      const { page } = app;
      await front(page, "active");
      const finish = await postTo(page);
      // A browser tab is a second web view of the window, which has to come back from the Dock too.
      if (change === "move") await openBrowser(page);
      notices.leave?.(app.process.pid!);
      await finish("target");
      await expect.poll(notices.shown, SOON).toContain(title);
      const target = page.locator('[data-session="target"]');
      if (change === "move") {
        await invoke(page, "file_sessions", { ids: ["target"], section: "pinned", archived: false });
        if (helper) {
          system(helper, [String(app.process.pid), "activate"]);
          await expect(async () => {
            await menuAction(page, "minimize");
            expect(minimized(app.process.pid!)).toBe(1);
          }).toPass(SOON);
        }
        notices.click(title);
        await front(page, "target");
        if (helper) await expect.poll(() => minimized(app.process.pid!)).toBe(0);
      } else if (change === "lane") {
        await target.click({ button: "right" });
        await page.getByRole("menuitem", { name: "Open in new lane" }).click();
        const lane = page.getByTestId("lane-target");
        const message = (panel: Locator) => panel.getByRole("textbox", { name: "Message", exact: true });
        await expect(lane).toBeVisible();
        // A person in Agent has no toast left to click.
        if (process.platform !== "win32") {
          await message(chat(page)).fill("main draft");
          notices.click(title);
          await expect(message(lane)).toBeFocused();
          await front(page, "active");
          await expect(message(chat(page))).toHaveValue("main draft");
        }
      } else if (change === "popup") {
        const main = process.platform === "linux" ? system("xdotool", ["getwindowfocus", "-f"]) : "";
        await enableThreadWindows(page);
        await target.click({ button: "right" });
        await page.getByRole("menuitem", { name: "Pop out into window" }).click();
        const popupId = async () => (await pageTargets(app.port)).find(({ url }) => url.includes("#/pop-out?"))?.id;
        await expect.poll(popupId).toBeTruthy();
        if (process.platform !== "win32")
          await withPopup(
            app.port,
            (await popupId())!,
            async (popup) => {
              await expect(popup.locator('[data-thread="target"]').first()).toBeVisible();
              if (helper) {
                system(helper, [String(app.process.pid), "minimize-focused"]);
                await expect.poll(() => minimized(app.process.pid!)).toBe(1);
              } else {
                await page.bringToFront();
                // Without a window manager Chromium's own request moves no focus.
                if (process.platform === "linux") system("xdotool", ["windowfocus", main]);
              }
              notices.click(title);
              if (helper) await expect.poll(() => minimized(app.process.pid!)).toBe(0);
              await expect.poll(() => popup.evaluate(() => document.hasFocus()), SOON).toBe(true);
              await front(page, "active");
            },
            false,
          );
      } else {
        await invoke(page, "sidebar_views_delete", { ids: ["target"] });
        await expect.poll(async () => (await sessions(page)).map(({ id }) => id)).toEqual(["active"]);
        notices.click(title);
        await expect(page.getByText("This session is no longer available.", { exact: true })).toBeVisible(SOON);
        await front(page, "active");
      }
      await expect.poll(notices.shown, SOON).not.toContain(title);
      await app.quit();
    } finally {
      notices.stop();
    }
  });
}

test("NTF-05: Windows keeps a toast on screen until the user is back in Agent", async ({ launch }) => {
  test.skip(process.platform !== "win32", "macOS and Linux decide how long a notification stays");
  const away = `Away ${process.pid}`;
  const here = ["one", "two", "three"].map((id) => ({ id, title: `Here ${id} ${process.pid}` }));
  const home = desktopHome([{ id: "away", title: away }, ...here, { id: "active", title: "Active" }]);
  const notices = center(home);
  try {
    const app = await launch(home, { ...FAST, ...notices.env });
    const { page } = app;
    await front(page, "active");
    const finish = await postTo(page);
    notices.leave!(app.process.pid!);
    await finish("away");
    await expect.poll(notices.shown, SOON).toContain(away);
    // Longer than Windows shows a toast that leaves on its own.
    await page.waitForTimeout(15_000);
    expect(notices.shown()).toContain(away);
    notices.comeBack!(app.process.pid!);
    await expect.poll(notices.shown, SOON).not.toContain(away);
    await front(page, "active");
    // Those that come while the user is here show one after another and leave without an answer, also after a click on the
    // text of one that stays: Windows then takes none away by itself.
    for (const clicked of [false, true]) {
      if (clicked) {
        notices.leave!(app.process.pid!);
        await finish("away");
        await expect.poll(notices.shown, SOON).toContain(away);
        notices.click(away);
        await front(page, "away");
      }
      for (const { id } of here) await finish(id);
      const onScreen = () => {
        const texts = notices.shown();
        return here.map(({ title }) => title).filter((title) => texts.includes(title));
      };
      const seen = new Set<string>();
      const all = () => {
        for (const title of onScreen()) seen.add(title);
        return seen.size;
      };
      // Each stays for ten seconds at most.
      await expect.poll(all, { timeout: 45_000 }).toBe(here.length);
      await expect.poll(onScreen, SOON).toEqual([]);
    }
    await app.quit();
  } finally {
    notices.stop();
  }
});

test("NTF-05: a toast Windows holds back waits in its notification center", async ({ launch }) => {
  test.skip(process.platform !== "win32", "macOS and Linux keep what they hold back themselves");
  const held = `Held ${process.pid}`;
  const home = desktopHome([
    { id: "held", title: held },
    { id: "active", title: "Active" },
  ]);
  const notices = center(home);
  try {
    const app = await launch(home, { ...FAST, ...notices.env });
    const { page } = app;
    await front(page, "active");
    const finish = await postTo(page);
    notices.quiet!(true);
    notices.comeBack!(app.process.pid!);
    await finish("held");
    // Longer than Agent leaves one on screen.
    await page.waitForTimeout(15_000);
    expect(notices.shown()).not.toContain(held);
    expect(notices.center!()).toContain(held);
    await app.quit();
  } finally {
    notices.quiet!(false);
    notices.stop();
  }
});
