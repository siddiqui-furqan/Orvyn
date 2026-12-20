; Inno Setup 6 script for Orvyn V2 (per-user install, no administrator required)
#define MyAppName "Orvyn"
#define MyAppVersion "2.0.0"
#define MyAppPublisher "Orvyn"
#define MyAppExeName "orvyn.exe"

[Setup]
AppId={{8D4F5A2E-1C3B-4A7D-9E6F-2B0A7C4D5E11}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={localappdata}\Programs\Orvyn
DefaultGroupName={#MyAppName}
PrivilegesRequired=lowest
OutputDir=..\..\Releases\V2\Latest
OutputBaseFilename=Orvyn-Setup-V2
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\{#MyAppExeName}
SetupIconFile=..\assets\branding\Orvyn-Brand-Assets\Windows\orvyn.ico

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Additional icons:"; Flags: unchecked

[Files]
Source: "..\..\Releases\V2\Latest\Orvyn-V2-Portable\orvyn.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\Releases\V2\Latest\Orvyn-V2-Portable\THIRD_PARTY_NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\Releases\V2\Latest\Orvyn-V2-Portable\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\..\Releases\V2\Latest\Orvyn-V2-Portable\data\file_tools\engines\*"; DestDir: "{app}\engines"; Flags: ignoreversion recursesubdirs createallsubdirs skipifsourcedoesntexist

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{group}\Orvyn File Tools"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--studio"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Parameters: "--settings"; Description: "Launch {#MyAppName}"; Flags: nowait postinstall skipifsilent
