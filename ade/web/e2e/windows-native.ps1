# What the end to end tests press outside the page on Windows: the system's folder chooser of one app, by its process id,
# its window and the toasts on screen. The tests start it with Windows PowerShell; nothing else on the machine is touched.
#
#   windows-native.ps1 choosers <pid>             prints the open choosers as JSON: the address and the button names
#   windows-native.ps1 choose <pid>               presses the button that takes the folder
#   windows-native.ps1 cancel <pid>               presses Cancel
#   windows-native.ps1 new-folder <pid> <name>    makes a folder there and leaves it selected
#   windows-native.ps1 step-back <pid>            leaves the app's window on screen, with the user somewhere else
#   windows-native.ps1 come-back <pid>            brings the window up and clicks its middle
#   windows-native.ps1 allow-toasts               ends the first hour of a new Windows, which holds toasts back
#   windows-native.ps1 quiet <On|Off>             sets Do not disturb, which holds toasts back, with its button
#   windows-native.ps1 toasts                     prints the texts of the toasts on screen as JSON
#   windows-native.ps1 center                     prints the texts of the notification center as JSON
#   windows-native.ps1 click-toast <title>        clicks the toast with that title
#   windows-native.ps1 hold <path>                lets no one else open the file or folder until the input ends
param([Parameter(Mandatory)][string]$Command, [string]$Target, [string]$Text)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms
Add-Type -Namespace Native -Name User -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint x, uint y, uint data, UIntPtr extra);
[DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int command);
[DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string kind, string title);
[DllImport("shell32.dll")] public static extern int SHQueryUserNotificationState(out int state);
[DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] public static extern IntPtr CreateFileW(string path, uint access, uint share, IntPtr security, uint how, uint flags, IntPtr template);
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr first, IntPtr second);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessageW(IntPtr window, uint message, IntPtr size, System.Text.StringBuilder text);
'@
$ui = [System.Windows.Automation.AutomationElement]

function Find($from, [string]$scope, [hashtable]$wanted) {
    $rules = @($wanted.GetEnumerator() | ForEach-Object {
        New-Object System.Windows.Automation.PropertyCondition($ui::($_.Key + 'Property'), $_.Value)
    })
    $rule = if ($rules.Count -gt 1) { New-Object System.Windows.Automation.AndCondition($rules) } else { $rules[0] }
    , @($from.FindAll([System.Windows.Automation.TreeScope]$scope, $rule))
}

# A dialog shows as a child of the window it belongs to.
function Choosers {
    $windows = Find $ui::RootElement Children @{ ProcessId = [int]$Target }
    , @($windows | ForEach-Object { if ($_.Current.ClassName -eq '#32770') { $_ } else { Find $_ Children @{ ClassName = '#32770' } } } | ForEach-Object { $_ })
}

function OnlyChooser {
    $open = Choosers
    if ($open.Count -ne 1) { throw "Expected one open chooser, found $($open.Count)." }
    $open[0]
}

# UI Automation in PowerShell sees the chooser's buttons and field as bare windows, with nothing to press or read. A
# message does that: 0xF5 is a click (BM_CLICK) and 0x0D asks for the text (WM_GETTEXT).
function Press([string]$id) {
    $button = (Find (OnlyChooser) Children @{ AutomationId = $id; ClassName = 'Button' })[0]
    if (-not $button) { throw "The chooser has no button $id." }
    [void][Native.User]::PostMessageW([IntPtr]$button.Current.NativeWindowHandle, 0xF5, [IntPtr]::Zero, [IntPtr]::Zero)
}

function ClickMiddle($element) {
    $box = $element.Current.BoundingRectangle
    [void][Native.User]::SetCursorPos([int]($box.X + $box.Width / 2), [int]($box.Y + $box.Height / 2))
    Start-Sleep -Milliseconds 300
    [Native.User]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
    [Native.User]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
}

function MainWindow {
    $window = (Get-Process -Id ([int]$Target)).MainWindowHandle
    if ($window -eq [IntPtr]::Zero) { throw "Process $Target has no window." }
    $window
}

# Puts $window in the corner of the screen, away from the toasts, above all other windows (-1) or back among them (-2). It
# keeps its size and gets no keyboard.
function SetPlace([IntPtr]$window, [int]$place) {
    [void][Native.User]::SetWindowPos($window, [IntPtr]$place, 0, 0, 0, 0, 0x11)
}

# Whether the window with the user is $window, for up to five seconds the one $wanted.
function WaitFront([IntPtr]$window, [bool]$wanted) {
    for ($i = 0; $i -lt 50; $i++) {
        if (([Native.User]::GetForegroundWindow() -eq $window) -eq $wanted) { return }
        Start-Sleep -Milliseconds 100
    }
    throw "The window's place in front is not $wanted."
}

function ToastState {
    $state = 0
    [void][Native.User]::SHQueryUserNotificationState([ref]$state)
    $state
}

# A toast is a window above all others, which UI Automation leaves out of the desktop's own list.
function ToastTexts {
    $texts = for ($window = [IntPtr]::Zero; ; ) {
        $window = [Native.User]::FindWindowExW([IntPtr]::Zero, $window, 'Windows.UI.Core.CoreWindow', 'New notification')
        if ($window -eq [IntPtr]::Zero) { break }
        Find ($ui::FromHandle($window)) Descendants @{ ControlType = [System.Windows.Automation.ControlType]::Text } | ForEach-Object { $_ }
    }
    , @($texts)
}

# Presses the keys together and lets them go.
function PressKeys([byte[]]$keys) {
    foreach ($key in $keys) { [Native.User]::keybd_event($key, 0, 0, [UIntPtr]::Zero) }
    foreach ($key in $keys) { [Native.User]::keybd_event($key, 0, 2, [UIntPtr]::Zero) }
}

# Opens the notification center with Win+N, runs $use on it and closes it with Escape. The ids of its parts are the same in
# every language, unlike the title of its window.
function InCenter([scriptblock]$use) {
    PressKeys 0x5B, 0x4E
    for ($i = 0; $i -lt 50; $i++) {
        Start-Sleep -Milliseconds 200
        for ($window = [IntPtr]::Zero; ; ) {
            $window = [Native.User]::FindWindowExW([IntPtr]::Zero, $window, 'Windows.UI.Core.CoreWindow', [NullString]::Value)
            if ($window -eq [IntPtr]::Zero) { break }
            $center = (Find ($ui::FromHandle($window)) Descendants @{ AutomationId = 'NotificationCenterGrid' })[0]
            if (-not $center) { continue }
            Start-Sleep -Seconds 1
            & $use $center
            PressKeys 0x1B
            return
        }
    }
    throw 'The notification center did not open.'
}

switch ($Command) {
    'choosers' {
        $states = @(Choosers | ForEach-Object { $_ } | ForEach-Object {
            $address = Find $_ Descendants @{ ClassName = 'ToolbarWindow32' } | ForEach-Object { $_ } |
                Where-Object { $_.Current.Name -like 'Address: *' } | Select-Object -First 1
            @{
                folder  = if ($address) { $address.Current.Name.Substring(9) } else { '' }
                buttons = @(Find $_ Children @{ ClassName = 'Button' } | ForEach-Object { $_ } | ForEach-Object { $_.Current.Name })
            }
        })
        ConvertTo-Json -Compress -Depth 4 -InputObject $states
    }
    'choose' { Press '1' }
    'cancel' { Press '2' }
    'new-folder' {
        $chooser = OnlyChooser
        # The keys go to the list, which has them after a click.
        ClickMiddle $chooser
        [System.Windows.Forms.SendKeys]::SendWait('^+n')
        Start-Sleep -Milliseconds 1500
        [System.Windows.Forms.SendKeys]::SendWait($Text + '{ENTER}')
        # The field under the list names the selected folder, which the button then takes.
        $field = (Find $chooser Children @{ AutomationId = '1152' })[0]
        for ($i = 0; $i -lt 50; $i++) {
            $value = New-Object System.Text.StringBuilder 512
            [void][Native.User]::SendMessageW([IntPtr]$field.Current.NativeWindowHandle, 0x0D, [IntPtr]$value.Capacity, $value)
            if ($value.ToString() -eq $Text) { exit 0 }
            Start-Sleep -Milliseconds 100
        }
        throw "The chooser selected '$value' and not the new folder."
    }
    'step-back' {
        # Windows gives the front to another window when this one is minimized, and it comes back without taking it.
        $window = MainWindow
        [void][Native.User]::ShowWindow($window, 6)
        WaitFront $window $false
        [void][Native.User]::ShowWindow($window, 4)
        WaitFront $window $false
    }
    'come-back' {
        $window = MainWindow
        # Above the other windows for the click, without the keyboard, which only the click may bring.
        SetPlace $window -1
        ClickMiddle ($ui::FromHandle($window))
        WaitFront $window $true
        SetPlace $window -2
    }
    'allow-toasts' {
        # 6 is the hour of quiet after the first sign-in to a new Windows, 5 is no reason to hold toasts back.
        if ((ToastState) -ne 6) { exit 0 }
        $toasts = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
        $shell = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
[ComImport, Guid("6bff4732-81ec-4ffb-ae67-b6c1bc29631f"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IQuietHoursSettings {
    [return: MarshalAs(UnmanagedType.LPWStr)] string GetUserSelectedProfile();
    void SetUserSelectedProfile([MarshalAs(UnmanagedType.LPWStr)] string id);
}
public static class QuietHours {
    public static void End() {
        var settings = Type.GetTypeFromCLSID(new Guid("f53321fa-34f8-4b7f-b9a3-361877cb94cf"));
        ((IQuietHoursSettings)Activator.CreateInstance(settings)).SetUserSelectedProfile("Microsoft.QuietHoursProfile.Unrestricted");
    }
}
'@
        [QuietHours]::End()
        # The shell goes on holding toasts back until it starts again, which Windows does by itself.
        Stop-Process -Name explorer, ShellExperienceHost -Force -ErrorAction SilentlyContinue
        for ($i = 0; $i -lt 60; $i++) {
            Start-Sleep -Milliseconds 500
            if ((ToastState) -ne 5) { continue }
            try { $toasts::CreateToastNotifier($shell).Setting | Out-Null; exit 0 } catch { }
        }
        throw "Windows still holds toasts back: state $(ToastState)."
    }
    'toasts' { ConvertTo-Json -Compress -InputObject @(ToastTexts | ForEach-Object { $_ } | ForEach-Object { $_.Current.Name }) }
    'quiet' {
        InCenter {
            param($center)
            $button = (Find $center Descendants @{ AutomationId = 'DoNotDisturbButton' })[0].GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern)
            if ("$($button.Current.ToggleState)" -ne $Target) { $button.Toggle() }
            Start-Sleep -Milliseconds 500
            if ("$($button.Current.ToggleState)" -ne $Target) { throw "Do not disturb is not $Target." }
        }
    }
    'center' {
        InCenter {
            param($center)
            ConvertTo-Json -Compress -InputObject @(Find $center Descendants @{ ControlType = [System.Windows.Automation.ControlType]::Text } | ForEach-Object { $_ } | ForEach-Object { $_.Current.Name })
        }
    }
    'click-toast' {
        $title = ToastTexts | ForEach-Object { $_ } | Where-Object { $_.Current.Name -eq $Target } | Select-Object -First 1
        if (-not $title) { throw "No toast on screen has the title $Target." }
        ClickMiddle $title
    }
    'hold' {
        # To read or list what is there, sharing nothing, with the flag that opens a folder too.
        $handle = [Native.User]::CreateFileW($Target, 1, 0, [IntPtr]::Zero, 3, 0x02000000, [IntPtr]::Zero)
        if ($handle -eq [IntPtr]-1) { throw "Cannot hold ${Target}: error $([Runtime.InteropServices.Marshal]::GetLastWin32Error())." }
        'held'
        [void][Console]::In.ReadLine()
    }
    default { throw "unknown command $Command" }
}
