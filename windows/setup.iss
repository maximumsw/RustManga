; The installer for Windows, made with Inno Setup 6 from the program and the
; texts in RustManga-windows:
;     ISCC.exe /DVersion=1.2.3 windows\setup.iss
; It needs no administrator: everything goes to the user's own folders. What
; the app keeps, in %LOCALAPPDATA%\rustmanga, is left alone, also on removal.
#ifndef Version
  #error Give the version: /DVersion=1.2.3
#endif

[Setup]
; Tells Windows which program this is: never change it.
AppId={{6E0B5D0C-3E0B-4B36-9C1B-7A5E2F4C8D11}
AppName=RustManga
AppVersion={#Version}
AppVerName=RustManga {#Version}
AppPublisher=RustManga
AppPublisherURL=https://github.com/maximumsw/RustManga
AppUpdatesURL=https://github.com/maximumsw/RustManga/releases
VersionInfoVersion={#Version}
PrivilegesRequired=lowest
DefaultDirName={autopf}\RustManga
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
SetupIconFile=rustmanga.ico
UninstallDisplayIcon={app}\rustmanga.exe
UninstallDisplayName=RustManga
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\dist
OutputBaseFilename=RustManga-{#Version}-windows-x64-setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "uk"; MessagesFile: "compiler:Languages\Ukrainian.isl"

[CustomMessages]
en.StartMenu=Add to the Start menu
uk.StartMenu=Додати в меню «Пуск»

[Tasks]
Name: "desktop"; Description: "{cm:CreateDesktopIcon}"
Name: "startmenu"; Description: "{cm:StartMenu}"

[Files]
Source: "..\RustManga-windows\*"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autodesktop}\RustManga"; Filename: "{app}\rustmanga.exe"; Tasks: desktop
Name: "{autoprograms}\RustManga"; Filename: "{app}\rustmanga.exe"; Tasks: startmenu

[Run]
Filename: "{app}\rustmanga.exe"; Description: "{cm:LaunchProgram,RustManga}"; Flags: nowait postinstall skipifsilent
; After an update from within the app, which asks for this with /relaunch=1.
Filename: "{app}\rustmanga.exe"; Flags: nowait; Check: Relaunch

[Code]
function Relaunch: Boolean;
begin
  Result := ExpandConstant('{param:relaunch|0}') = '1';
end;
