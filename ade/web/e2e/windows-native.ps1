# What the end to end tests press outside the page on Windows: the system's folder chooser of one app, by its process id,
# and the toasts on screen. The tests start it with Windows PowerShell; nothing else on the machine is touched.
#
#   windows-native.ps1 choosers <pid>             prints the open choosers as JSON: the address and the button names
#   windows-native.ps1 choose <pid>               presses the button that takes the folder
#   windows-native.ps1 cancel <pid>               presses Cancel
#   windows-native.ps1 new-folder <pid> <name>    makes a folder there and leaves it selected
#   windows-native.ps1 toasts                     prints the texts of the toasts on screen as JSON
#   windows-native.ps1 click-toast <title>        clicks the toast with that title
param([Parameter(Mandatory)][string]$Command, [string]$Target, [string]$Text)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms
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

function Press([string]$id) {
    $button = (Find (OnlyChooser) Children @{ AutomationId = $id; ClassName = 'Button' })[0]
    if (-not $button) { throw "The chooser has no button $id." }
    $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}

function ToastTexts {
    $texts = Find $ui::RootElement Children @{ Name = 'New notification' } | ForEach-Object { $_ } | ForEach-Object {
        Find $_ Descendants @{ ControlType = [System.Windows.Automation.ControlType]::Text } | ForEach-Object { $_ }
    }
    , @($texts)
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
        $chooser.SetFocus()
        [System.Windows.Forms.SendKeys]::SendWait('^+n')
        Start-Sleep -Milliseconds 1500
        [System.Windows.Forms.SendKeys]::SendWait($Text + '{ENTER}')
        # The field under the list names the selected folder, which the button then takes.
        $field = (Find $chooser Children @{ AutomationId = '1152' })[0]
        for ($i = 0; $i -lt 50; $i++) {
            $value = $field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value
            if ($value -eq $Text) { exit 0 }
            Start-Sleep -Milliseconds 100
        }
        throw "The chooser selected '$value' and not the new folder."
    }
    'toasts' { ConvertTo-Json -Compress -InputObject @(ToastTexts | ForEach-Object { $_ } | ForEach-Object { $_.Current.Name }) }
    'click-toast' {
        $title = ToastTexts | ForEach-Object { $_ } | Where-Object { $_.Current.Name -eq $Target } | Select-Object -First 1
        if (-not $title) { throw "No toast on screen has the title $Target." }
        $box = $title.Current.BoundingRectangle
        Add-Type -Namespace Native -Name Mouse -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint x, uint y, uint data, System.UIntPtr extra);
'@
        [void][Native.Mouse]::SetCursorPos([int]($box.X + $box.Width / 2), [int]($box.Y + $box.Height / 2))
        Start-Sleep -Milliseconds 300
        [Native.Mouse]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
        [Native.Mouse]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    }
    default { throw "unknown command $Command" }
}
