// The system's own folder chooser of a running app, pressed as a person does: through macOS Accessibility with
// desktop-native.swift, which ADE_TEST_NATIVE_MENU names compiled, through UI Automation on Windows and with xdotool on
// Linux.
import { execFileSync, spawnSync } from "node:child_process";
import { join } from "node:path";

export const POWERSHELL = [
  "-NoProfile",
  "-ExecutionPolicy",
  "Bypass",
  "-File",
  join(import.meta.dirname, "windows-native.ps1"),
];

/** Whether this machine lets the tests press the chooser. On Linux that takes a display no one looks at. */
export const chooserReady =
  process.platform === "win32" ||
  !!process.env.ADE_TEST_NATIVE_MENU ||
  (process.env.ADE_TEST_ISOLATED_X11 === "1" && spawnSync("sh", ["-c", "command -v xdotool"]).status === 0);

/** An open chooser: its buttons and the folder it shows, by name on macOS and by path on Windows. */
type Chooser = { folder?: string; buttons: string[] };

const xdotool = (...args: string[]) => spawnSync("xdotool", args, { encoding: "utf8", timeout: 20_000 }).stdout;
/** Visible X windows by name, then what `then` prints of them. A window that closes meanwhile ends xdotool with an X error. */
function search(name: string, ...then: string[]) {
  for (let i = 0; ; i++) {
    const args = ["search", "--onlyvisible", "--name", name, ...then];
    const { stdout, stderr } = spawnSync("xdotool", args, { encoding: "utf8", timeout: 20_000 });
    if (!stderr.includes("X Error") || i === 20) return stdout;
  }
}
const gtkChoosers = () => search("^Select a Folder$").split("\n").filter(Boolean);
/** Moves the pointer in GTK's chooser, `right` from its right edge and `y` from its top, or from its bottom below zero. */
function moveGtk(right: number, y: number) {
  const shown = search("^Select a Folder$", "getwindowgeometry", "--shell");
  const [window, width, height] = ["WINDOW", "WIDTH", "HEIGHT"].map((name) =>
    Number(new RegExp(`^${name}=(\\d+)$`, "m").exec(shown)?.[1]),
  );
  if (!window) throw new Error(`GTK's chooser is not on the screen: ${JSON.stringify(shown)}`);
  xdotool("mousemove", "--window", `${window}`, `${width! - right}`, `${y < 0 ? height! + y : y}`);
}

/** Presses until GTK did what `done` looks for: what comes before the chooser is drawn and has the focus is lost. */
function press(act: () => void, done: () => boolean, failed: string) {
  for (let i = 0; !done(); i++) {
    if (i === 60) throw new Error(failed);
    if (i % 20 === 0) act();
    spawnSync("sleep", ["0.2"]);
  }
}

/** GTK's chooser takes the X server's keys and clicks; the folder it shows is not told. */
const linux = {
  open: (): Chooser[] => gtkChoosers().map(() => ({ buttons: [] })),
  choose: () =>
    press(
      () => {
        moveGtk(34, -24);
        xdotool("click", "1");
      },
      () => !gtkChoosers().length,
      "GTK's chooser did not take the folder.",
    ),
  cancel: () =>
    press(
      () => xdotool("key", "Escape"),
      () => !gtkChoosers().length,
      "GTK's chooser did not close.",
    ),
  newFolder: (name: string) => {
    // A chooser that is drawn says what the button under the pointer does, in an X window of its own. The name is asked in a
    // popover, which is no window of X in some versions of GTK.
    const windows = () => search(".*").split("\n").filter(Boolean).length;
    const before = windows();
    press(
      () => {
        moveGtk(300, 300);
        moveGtk(26, 23);
      },
      () => windows() > before,
      "GTK's chooser did not say what its button does.",
    );
    xdotool("click", "1");
    // Nothing tells when the popover has the keyboard, and what is typed before that is lost.
    spawnSync("sleep", ["3"]);
    xdotool("type", name);
    xdotool("key", "Return");
  },
};

export function nativeChooser(pid: number) {
  if (process.platform === "linux") return linux;
  const windows = process.platform === "win32";
  const run = (mac: string, win: string, ...text: string[]) =>
    windows
      ? execFileSync("powershell.exe", [...POWERSHELL, win, String(pid), ...text], {
          encoding: "utf8",
          timeout: 60_000,
        })
      : execFileSync(process.env.ADE_TEST_NATIVE_MENU!, [String(pid), mac, ...text], {
          encoding: "utf8",
          timeout: 20_000,
        });
  return {
    open: () => JSON.parse(run("panels", "choosers")) as Chooser[],
    choose: () => void (windows ? run("", "choose") : run("panel-press", "", "Open")),
    cancel: () => void (windows ? run("", "cancel") : run("panel-press", "", "Cancel")),
    /** Makes a folder in the one shown, which the chooser then answers with. */
    newFolder: (name: string) => {
      if (windows) return void run("", "new-folder", name);
      run("panel-press", "", "New Folder");
      run("panel-name", "", name);
      run("panel-press", "", "Create");
    },
  };
}
