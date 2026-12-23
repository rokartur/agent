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
const gtkChoosers = () => xdotool("search", "--onlyvisible", "--name", "^Select a Folder$").split("\n").filter(Boolean);
/** Clicks in GTK's chooser, `right` from its right edge and `y` from its top, or from its bottom below zero. */
function clickGtk(right: number, y: number) {
  const [window] = gtkChoosers();
  const size = xdotool("getwindowgeometry", "--shell", window!);
  const [width, height] = ["WIDTH", "HEIGHT"].map((name) => Number(new RegExp(`^${name}=(\\d+)$`, "m").exec(size)![1]));
  xdotool("mousemove", "--window", window!, `${width! - right}`, `${y < 0 ? height! + y : y}`, "click", "1");
}

/** GTK's chooser takes the X server's keys and clicks; the folder it shows is not told. */
const linux = {
  open: (): Chooser[] => gtkChoosers().map(() => ({ buttons: [] })),
  choose: () => clickGtk(34, -24),
  cancel: () => void xdotool("key", "Escape"),
  newFolder: (name: string) => {
    // The name is asked in a popover, which GTK puts in an X window of its own. The chooser may not be drawn yet.
    const windows = () => xdotool("search", "--onlyvisible", "--name", ".*").split("\n").length;
    const before = windows();
    for (let i = 0; windows() === before; i++) {
      if (i === 60) throw new Error("GTK's chooser did not ask for the new folder's name.");
      if (i % 20 === 0) clickGtk(26, 23);
      spawnSync("sleep", ["0.2"]);
    }
    spawnSync("sleep", ["0.5"]);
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
