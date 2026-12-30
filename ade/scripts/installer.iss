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
