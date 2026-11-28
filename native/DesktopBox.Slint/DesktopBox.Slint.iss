; Build with package.ps1. This preview deliberately has a separate install identity.
#ifndef AppSource
  #error AppSource must point to the validated package payload.
#endif
#ifndef ReleaseDir
  #error ReleaseDir must point to the output directory.
#endif
#ifndef AppVersion
  #define AppVersion "0.3.9"
#endif
#define AppExe "DesktopBox-Slint-Preview.exe"

[Setup]
AppId={{F180359B-636C-4371-8564-AEA11AA12933}
AppName=DesktopBox Slint Preview
AppVersion={#AppVersion}
AppVerName=DesktopBox Slint Preview {#AppVersion}
AppPublisher=DesktopBox
AppPublisherURL=https://github.com/accoutmissing/desktopbox-windows11
DefaultDirName={localappdata}\Programs\DesktopBox Slint Preview
DefaultGroupName=DesktopBox Slint Preview
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
WizardStyle=modern
CloseApplications=yes
CloseApplicationsFilter={#AppExe}
RestartApplications=no
UninstallDisplayIcon={app}\{#AppExe}
Uninstallable=not IsPackageTest
OutputDir={#ReleaseDir}
OutputBaseFilename=DesktopBox-Slint-Preview-{#AppVersion}-Setup-x64
Compression=lzma2/ultra64
SolidCompression=yes
LZMAUseSeparateProcess=yes
SetupLogging=yes
LicenseFile=..\..\LICENSE
InfoBeforeFile=INSTALL-NOTES.txt
SetupIconFile=..\DesktopBox.Native\assets\desktopbox.ico

[Languages]
Name: "chinesesimp"; MessagesFile: "..\..\installer\ChineseSimplified.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked; Check: not IsPackageTest

[Files]
Source: "{#AppSource}\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#AppSource}\vcruntime140.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#AppSource}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#AppSource}\INSTALL-NOTES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#AppSource}\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#AppSource}\THIRD-PARTY-LICENSES\*"; DestDir: "{app}\THIRD-PARTY-LICENSES"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\DesktopBox Slint Preview"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"; Check: not IsPackageTest
Name: "{group}\卸载 DesktopBox Slint Preview"; Filename: "{uninstallexe}"; Check: not IsPackageTest
Name: "{autodesktop}\DesktopBox Slint Preview"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "运行 DesktopBox Slint Preview"; Flags: nowait postinstall skipifsilent; Check: not IsPackageTest

[Code]
function IsPackageTest: Boolean;
begin
  // Explicit QA mode: extract to an empty workspace directory without writing
  // uninstall registration, shortcuts, startup entries, or launching the app.
  Result := ExpandConstant('{param:PACKAGETEST|0}') = '1';
end;

function InitializeSetup: Boolean;
var
  TestDir: String;
begin
  Result := True;
  if IsPackageTest then
  begin
    TestDir := ExpandConstant('{param:DIR|}');
    if (TestDir = '') or (ExtractFileDrive(TestDir) = '') or DirExists(TestDir) then
    begin
      SuppressibleMsgBox('PACKAGETEST requires an explicit absolute, nonexistent destination directory.', mbError, MB_OK, IDOK);
      Result := False;
    end;
  end;
end;
