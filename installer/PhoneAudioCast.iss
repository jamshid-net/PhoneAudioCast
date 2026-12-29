; One installer for x64 and ARM64. Needs Inno Setup 6.7+ and, in ..\dist:
;   PhoneAudioCast-x64.exe and (optionally, for local tests) PhoneAudioCast-arm64.exe
#define App "PhoneAudioCast"
#define X64 "..\dist\PhoneAudioCast-x64.exe"
#define Arm64 "..\dist\PhoneAudioCast-arm64.exe"
#define Version GetStringFileInfo(X64, "ProductVersion")

[Setup]
AppId={{6F0B7C52-3B0E-4C0C-9B5E-6A1D7C0F2E94}
AppName={#App}
AppVersion={#Version}
VersionInfoVersion={#Version}
AppPublisher=jamshid-net
; For the current user only: no administrator rights, no UAC prompt.
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#App}
DisableProgramGroupPage=yes
; Windows 10 2004, the first version with AudioPlaybackConnection.
MinVersion=10.0.19041
#ifexist Arm64
ArchitecturesAllowed=x64compatible or arm64
ArchitecturesInstallIn64BitMode=x64compatible or arm64
#else
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif
; Always ask; the language of Windows is preselected.
ShowLanguageDialog=yes
UsePreviousLanguage=no
; PrepareToInstall closes the running app itself.
CloseApplications=no
OutputDir=..\dist
OutputBaseFilename={#App}-Setup-{#Version}
SetupIconFile=..\assets\app.ico
UninstallDisplayIcon={app}\{#App}.exe
WizardStyle=modern dynamic
WizardSmallImageFile=..\assets\logo.png
WizardSmallImageFileDynamicDark=..\assets\logo.png
Compression=lzma2/max
SolidCompression=yes

[Languages]
Name: "uz"; MessagesFile: "compiler:Default.isl,Uzbek.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Messages]
en.SelectLanguageLabel=Select the language for the installation and the app.
ru.SelectLanguageLabel=Выберите язык установки и программы.

[CustomMessages]
uz.AutoStart=Windows bilan birga ishga tushirish
ru.AutoStart=Запускать вместе с Windows
en.AutoStart=Start with Windows

[Tasks]
Name: "autostart"; Description: "{cm:AutoStart}"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
#ifexist Arm64
Source: "{#X64}"; DestDir: "{app}"; DestName: "{#App}.exe"; Check: not IsArm64; Flags: ignoreversion
Source: "{#Arm64}"; DestDir: "{app}"; DestName: "{#App}.exe"; Check: IsArm64; Flags: ignoreversion
#else
Source: "{#X64}"; DestDir: "{app}"; DestName: "{#App}.exe"; Flags: ignoreversion
#endif

[Icons]
Name: "{autoprograms}\{#App}"; Filename: "{app}\{#App}.exe"
Name: "{autodesktop}\{#App}"; Filename: "{app}\{#App}.exe"; Tasks: desktopicon

[Registry]
; The app reads the language from here (src/i18n.rs).
Root: HKCU; Subkey: "Software\{#App}"; ValueType: string; ValueName: "Language"; ValueData: "{language}"; Flags: uninsdeletekey
; Same value as "Start with Windows" in the app (src/autostart.rs).
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#App}"; ValueData: """{app}\{#App}.exe"""; Tasks: autostart
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "{#App}"; Flags: deletevalue; Tasks: not autostart
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "{#App}"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\{#App}.exe"; Description: "{cm:LaunchProgram,{#App}}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\{#App}.exe"; Parameters: "--quit"; RunOnceId: "Quit"

[UninstallDelete]
Type: filesandordirs; Name: "{localappdata}\{#App}"
Type: filesandordirs; Name: "{userappdata}\{#App}"

[Code]
{ Closes the installed copy before its exe is replaced. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Exe: String;
  Code: Integer;
begin
  Exe := ExpandConstant('{app}\{#App}.exe');
  if FileExists(Exe) then
    Exec(Exe, '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Result := '';
end;
