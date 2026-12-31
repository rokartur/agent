; Agent.exe: installs the ADE folder of dist for the current user, without administrator rights. Built by installer.sh.
[Setup]
AppId={{66ABD774-3A52-43C1-ABC5-E3D1F4DA0B4F}
AppName=Agent
AppVersion={#Version}
AppPublisher=Artur Rok
AppPublisherURL=https://agent.rokartur.com
DefaultDirName={autopf}\Agent
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\dist
OutputBaseFilename=Agent
SetupIconFile=..\Icon\export\windows.ico
UninstallDisplayIcon={app}\ADE\ade-tauri.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=force

[Files]
; An update swaps the whole ADE folder, so the uninstaller stays outside it.
Source: "..\dist\ADE\*"; DestDir: "{app}\ADE"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\Agent"; Filename: "{app}\ADE\ade-tauri.exe"

[Run]
Filename: "{app}\ADE\ade-tauri.exe"; Description: "{cm:LaunchProgram,Agent}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; What an update brought or left behind (updates/stage.rs, updates/install.rs).
Type: filesandordirs; Name: "{app}\ADE"
Type: filesandordirs; Name: "{app}\.Agent-*"

[Code]
// The window is a page in WebView2, which a Windows 10 may lack. The keys and the address are Microsoft's:
// https://learn.microsoft.com/microsoft-edge/webview2/concepts/distribution
const
  Clients = 'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';

function HasWebView2: Boolean;
var
  Version: String;
begin
  Result := (RegQueryStringValue(HKLM32, Clients, 'pv', Version) and (Version <> '') and (Version <> '0.0.0.0'))
    or (RegQueryStringValue(HKCU, Clients, 'pv', Version) and (Version <> '') and (Version <> '0.0.0.0'));
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Result := '';
  if HasWebView2 then
    Exit;
  try
    DownloadTemporaryFile('https://go.microsoft.com/fwlink/p/?LinkId=2124703', 'MicrosoftEdgeWebview2Setup.exe', '', nil);
    Exec(ExpandConstant('{tmp}\MicrosoftEdgeWebview2Setup.exe'), '/silent /install', '', SW_HIDE, ewWaitUntilTerminated, Code);
  except
    Log(GetExceptionMessage);
  end;
  if not HasWebView2 then
    Result := 'Agent needs the Microsoft Edge WebView2 Runtime, and it could not be installed. Check the internet connection and try again, or install it from https://developer.microsoft.com/microsoft-edge/webview2.';
end;
