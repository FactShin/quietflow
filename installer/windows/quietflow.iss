; QuietFlow Windows installer (Inno Setup 6): one standalone installer per kind of PC.
; Everything needed to dictate is inside: the program (no Visual C++ Redistributable needed),
; the Whisper speech program with its runtime files, and the English speech model.
;
; Build with tools\windows-installer.cmd (arm64 | x64 | all), which runs:
;   ISCC.exe /DArch=arm64 /DExeDir=..\..\target\release installer\windows\quietflow.iss
;   ISCC.exe /DArch=x64   /DExeDir=..\..\target\x86_64-pc-windows-msvc\release installer\windows\quietflow.iss
; after tools\fetch-installer-payload.ps1 has gathered installer\windows\payload.
;
; Silent install:  QuietFlow-Setup-...exe /VERYSILENT /SUPPRESSMSGBOXES [/TASKS="desktopicon,startup,localai"]
; Just for one user, no administrator:  add /CURRENTUSER

#define AppName "QuietFlow"
#ifndef AppVersion
  #define AppVersion "1.3.0"
#endif
#define AppExe "quietflow.exe"
#ifndef Arch
  #define Arch "x64"
#endif
#ifndef ExeDir
  #define ExeDir "..\..\target\release"
#endif
#define Payload "payload"

[Setup]
AppId={{8C4C3F5E-7B21-4C8A-9E3E-5A1D0F6B2C11}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=QuietFlow
AppComments=Hold-to-talk dictation with the speech and AI services you choose.
VersionInfoVersion={#AppVersion}
VersionInfoProductName={#AppName}
VersionInfoDescription={#AppName} Setup ({#Arch})
VersionInfoCompany=QuietFlow
VersionInfoCopyright=Copyright (c) 2026 QuietFlow
; Installs for everyone on the PC (asks for an administrator once); "only for me" is offered too.
PrivilegesRequired=admin
PrivilegesRequiredOverridesAllowed=dialog commandline
DefaultDirName={autopf}\QuietFlow
DisableProgramGroupPage=yes
DisableDirPage=auto
DisableReadyPage=no
OutputDir=..\..\dist
OutputBaseFilename=QuietFlow-Setup-{#AppVersion}-windows-{#Arch}
SetupIconFile=..\..\assets\icons\quietflow.ico
WizardImageFile=..\..\assets\icons\wizard-large.bmp,..\..\assets\icons\wizard-large-2x.bmp
WizardSmallImageFile=..\..\assets\icons\wizard-small.bmp,..\..\assets\icons\wizard-small-2x.bmp
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
SetupLogging=yes
; Windows 10 version 1809 or newer, and Windows 11.
MinVersion=10.0.17763
#if Arch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#else
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif
; Close a running QuietFlow while updating it.
CloseApplications=force
RestartApplications=no

[Messages]
FinishedLabel=QuietFlow is installed.%n%nHold Win + Shift anywhere, talk, and let go: your words are typed where your cursor is. Speech recognition runs on this PC, with no download and no account.
WelcomeLabel2=This will install [name/ver] on your computer.%n%nEverything it needs is included: speech recognition works offline right after installing. You can connect your Claude or ChatGPT plan, a free AI on this PC, or any API key later in Settings.

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked
Name: "startup"; Description: "Start QuietFlow when I sign in to Windows (recommended)"
Name: "localai"; Description: "Also set up free AI cleanup on this PC (installs Ollama and downloads a 2 GB model; needs internet, runs in the background)"; Flags: unchecked

[Files]
Source: "{#ExeDir}\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\{#Arch}\whisper\bin\*"; DestDir: "{app}\whisper\bin"; Flags: ignoreversion
Source: "{#Payload}\models\ggml-base.en.bin"; DestDir: "{app}\whisper\models"; Flags: ignoreversion
Source: "..\..\INSTALL.md"; DestDir: "{app}"; Flags: ignoreversion
; QuietFlow's own license, and the notices and license texts of the software it is built from.
Source: "..\..\LICENSE.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\THIRD_PARTY_NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
; HKA = for everyone when installed for all users, else just for this user.
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#AppName}"; ValueData: """{app}\{#AppExe}"""; Flags: uninsdeletevalue; Tasks: startup

[Run]
; Post-install entries run as the signed-in user (not as administrator).
Filename: "{app}\{#AppExe}"; Parameters: "--setup-local-ai"; Description: "Open QuietFlow now"; Flags: nowait postinstall skipifsilent; Tasks: localai
Filename: "{app}\{#AppExe}"; Description: "Open QuietFlow now"; Flags: nowait postinstall skipifsilent; Tasks: not localai

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/IM {#AppExe} /F"; Flags: runhidden; RunOnceId: "StopQuietFlow"

[Code]
const
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{8C4C3F5E-7B21-4C8A-9E3E-5A1D0F6B2C11}_is1';

{ Older versions (1.0.x) installed just for the current user. When installing for everyone, remove
  that copy first so there's only one QuietFlow (settings and history are kept). }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Uninstaller: String;
  ResultCode: Integer;
begin
  Result := '';
  if IsAdminInstallMode and RegQueryStringValue(HKCU, UninstallKey, 'UninstallString', Uninstaller) then
  begin
    Log('Removing the earlier per-user QuietFlow: ' + Uninstaller);
    Exec(RemoveQuotes(Uninstaller), '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  end;
end;
