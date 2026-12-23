; Nester installer (PLAN §15.4, T7.2, ADR-090). Built by tools/package/package.ps1, which stages the
; files in dist\app and passes the version from Cargo.toml.
#ifndef AppVersion
  #error Pass the version: ISCC /DAppVersion=x.y.z (see tools\package\package.ps1)
#endif
#define AppName "Nester"
#define AppExe "Nester.exe"

[Setup]
; AppId identifies the program for upgrades and uninstall: never change it, even on a rename.
AppId={{6B0E6C7A-3F0B-4B8E-9C55-2E1D9A7F4C31}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Abdallah
DefaultDirName={autopf}\{#AppName}
DisableProgramGroupPage=yes
; Program Files by default; a user without administrator rights can install for themselves only.
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\dist
OutputBaseFilename=Nester-Setup-{#AppVersion}-x64
SetupIconFile=..\crates\nest-app\assets\icon\nester.ico
UninstallDisplayIcon={app}\{#AppExe}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
#if FileExists(CompilerPath + "Languages\Arabic.isl")
Name: "ar"; MessagesFile: "compiler:Languages\Arabic.isl"
#endif

[CustomMessages]
en.RemoveData=Also delete your Nester data (settings, library, recovery files and backups)?%n%n%1%n%nChoose No to keep it for a later installation.
#if FileExists(CompilerPath + "Languages\Arabic.isl")
ar.RemoveData=بدك تحذف كمان بيانات Nester (الإعدادات والمكتبة وملفات الاسترجاع والنسخ الاحتياطية)؟%n%n%1%n%nاختار "لا" إذا بدك تحتفظ فيها لتنصيب لاحق.
#endif

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "..\dist\app\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[Code]
// User data lives in %APPDATA%\Nest (PLAN D10). It is kept unless the user asks to remove it;
// a silent uninstall always keeps it.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Data: String;
begin
  if (CurUninstallStep = usPostUninstall) and not UninstallSilent then
  begin
    Data := ExpandConstant('{userappdata}\Nest');
    if DirExists(Data) then
      if MsgBox(FmtMessage(CustomMessage('RemoveData'), [Data]), mbConfirmation,
                MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DelTree(Data, True, True, True);
  end;
end;
