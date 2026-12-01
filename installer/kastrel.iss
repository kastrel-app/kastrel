; Windows installer for Kastrel (Inno Setup 6).
;
; Installs for the current user only, into %LOCALAPPDATA%\Programs\Kastrel. That folder is writable
; without admin rights, so the built-in updater can replace Kastrel.exe in place, exactly like the
; portable build. Profiles and settings live in %APPDATA%\Kastrel and are left alone on uninstall.
;
; Build (the release workflow passes these):
;   iscc /DAppVersion=0.1.0 /DSourceExe=..\target\release\Kastrel.exe /DOutputDir=..\dist installer\kastrel.iss

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceExe
  #define SourceExe "..\target\release\Kastrel.exe"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif
#ifndef RepoUrl
  #define RepoUrl "https://github.com/kastrel-app/kastrel"
#endif

[Setup]
; Never change the AppId: it ties updates and the uninstall entry to earlier installs.
; The updater writes DisplayVersion under ...\Uninstall\{9CD104E7-8660-4B18-9CAC-F11EC59025C8}_is1.
AppId={{9CD104E7-8660-4B18-9CAC-F11EC59025C8}
AppName=Kastrel
AppVersion={#AppVersion}
AppVerName=Kastrel {#AppVersion}
AppPublisher=Kastrel
AppPublisherURL={#RepoUrl}
AppSupportURL={#RepoUrl}/issues
AppUpdatesURL={#RepoUrl}/releases
; product name and version as in Kastrel.exe (code signing checks they match across builds)
VersionInfoVersion={#AppVersion}
VersionInfoProductName=Kastrel
VersionInfoProductVersion={#AppVersion}
VersionInfoDescription=Kastrel Setup
VersionInfoCopyright=Kastrel contributors, GPL-3.0
DefaultDirName={autopf}\Kastrel
DefaultGroupName=Kastrel
DisableProgramGroupPage=yes
; per user, no admin prompt; {autopf} resolves to %LOCALAPPDATA%\Programs
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; same mutex the app uses for its single instance check
AppMutex=Local\Kastrel-SingleInstance
CloseApplications=yes
RestartApplications=no
OutputDir={#OutputDir}
OutputBaseFilename=kastrel-windows-x86_64-setup
SetupIconFile=kastrel.ico
UninstallDisplayIcon={app}\Kastrel.exe
UninstallDisplayName=Kastrel
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "Kastrel.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Kastrel"; Filename: "{app}\Kastrel.exe"
Name: "{autodesktop}\Kastrel"; Filename: "{app}\Kastrel.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Kastrel.exe"; Description: "{cm:LaunchProgram,Kastrel}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; left behind by the updater (Kastrel.exe is renamed to Kastrel.old while it runs)
Type: files; Name: "{app}\Kastrel.old"
Type: files; Name: "{app}\Kastrel.new"

[Code]
// Kastrel registers itself for ror2mm:// links on start. Remove that registration on uninstall,
// but only if it still points to this install (r2modman uses the same key).
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Cmd: String;
begin
  if CurUninstallStep = usPostUninstall then
    if RegQueryStringValue(HKCU, 'Software\Classes\ror2mm\shell\open\command', '', Cmd) then
      if Pos(Lowercase(ExpandConstant('{app}\Kastrel.exe')), Lowercase(Cmd)) > 0 then
        RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Classes\ror2mm');
end;
