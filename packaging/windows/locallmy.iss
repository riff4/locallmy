; Inno Setup 6 script for building the Windows installer of locallmy.
; Usage: iscc packaging\windows\locallmy.iss

#define MyAppName "locallmy"
#define MyAppVersion "1.0.0"
#define MyAppPublisher "locallmy"
#define MyAppURL "https://github.com/riff4/locallmy"
#define MyAppExeName "locallmy.exe"

[Setup]
AppId={{9A3E5D2B-4F18-4D9C-8B72-3C1E2F5A8D10}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}/releases
DefaultDirName={localappdata}\Programs\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=..\..\dist
OutputBaseFilename=locallmy-windows-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Optional Authenticode signing when SIGNTOOL env command is configured:
; SignTool=signtool sign /f $q{#GetEnv('WINDOWS_CERT_PFX')}$q /p $q{#GetEnv('WINDOWS_CERT_PASSWORD')}$q /tr http://timestamp.digicert.com /td sha256 /fd sha256 $f

[Languages]
Name: "french"; MessagesFile: "compiler:Languages\French.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
