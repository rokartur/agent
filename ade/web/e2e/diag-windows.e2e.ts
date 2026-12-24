import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { closeWindow, invoke, newHome, seedIndex, test } from "./app";

test("diag: windows of the process around a close", async ({ launch }) => {
  test.setTimeout(150_000);
  const home = newHome();
  const app = await launch(home);
  const pid = app.process.pid!;
  const script = join(home, "list.ps1");
  writeFileSync(
    script,
    `param($id)
Add-Type @"
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public class W {
  public delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(P p, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr h, uint c);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int i);
  public struct R { public int l, t, r, b; }
  public static string All(uint id) { var o = new StringBuilder(); EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p != id) return true;
    var c = new StringBuilder(200); var t = new StringBuilder(200); GetClassName(h, c, 200); GetWindowText(h, t, 200); R r; GetWindowRect(h, out r);
    o.AppendLine(h + " visible=" + IsWindowVisible(h) + " owner=" + GetWindow(h, 4) + " class=" + c + " title=" + t + " rect=" + r.l + "," + r.t + "," + r.r + "," + r.b + " ex=" + GetWindowLong(h, -20).ToString("x")); return true; }, IntPtr.Zero); return o.ToString(); }
}
"@
[W]::All($id)
"main=" + (Get-Process -Id $id).MainWindowHandle
`,
  );
  const list = (at: string) =>
    console.log(
      `DIAG ${at}\n` +
        execFileSync("powershell.exe", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", script, String(pid)], {
          encoding: "utf8",
        }),
    );
  list("start");
  await invoke(app.page, "background_set_stay", { enabled: true }).catch((error: unknown) => console.log("DIAG", error));
  console.log("DIAG stay", JSON.stringify(await invoke(app.page, "background_state").catch((error: unknown) => String(error))));
  await closeWindow(app.page, pid);
  await app.page.waitForTimeout(3000);
  list("3 s after close");
  await app.page.waitForTimeout(5000);
  list("8 s after close");
  void seedIndex;
});
