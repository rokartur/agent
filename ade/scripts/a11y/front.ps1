Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public static class W {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, IntPtr x);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
}
"@
$h = (Get-Process -Id $args[0]).MainWindowHandle
# Windows lets a process take the foreground only right after a key press of its own.
[W]::keybd_event(0x7E, 0, 0, [IntPtr]::Zero); [W]::keybd_event(0x7E, 0, 2, [IntPtr]::Zero)
[W]::SetForegroundWindow($h) | Out-Null
Start-Sleep 1
$s = New-Object Text.StringBuilder 300
[W]::GetWindowText([W]::GetForegroundWindow(), $s, 300) | Out-Null
"wanted $h, in front $([W]::GetForegroundWindow()) '$s'"
