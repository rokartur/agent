# Narrator + Ctrl + X copies the last spoken phrase. Narrator's key is Caps Lock.
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class K {
  [StructLayout(LayoutKind.Sequential)] public struct KI { public ushort vk, scan; public uint flags, time; public IntPtr extra; public uint p1, p2; }
  [StructLayout(LayoutKind.Sequential)] public struct IN { public uint type; public KI ki; }
  [DllImport("user32.dll", SetLastError=true)] static extern uint SendInput(uint n, IN[] i, int size);
  [DllImport("user32.dll")] static extern uint MapVirtualKey(uint c, uint t);
  public static uint Key(ushort vk, bool up) {
    var i = new IN[1]; i[0].type = 1; i[0].ki.vk = vk; i[0].ki.scan = (ushort)MapVirtualKey(vk, 0); i[0].ki.flags = up ? 2u : 0u;
    return SendInput(1, i, Marshal.SizeOf(typeof(IN)));
  }
}
"@
[Windows.Forms.Clipboard]::SetText("nothing copied")
$sent = 0
foreach ($k in @(@(0x14, $false), @(0x11, $false), @(0x58, $false), @(0x58, $true), @(0x11, $true), @(0x14, $true))) {
  $sent += [K]::Key($k[0], $k[1]); Start-Sleep -Milliseconds 80
}
Start-Sleep -Milliseconds 1200
"[sent $sent] " + [Windows.Forms.Clipboard]::GetText()
