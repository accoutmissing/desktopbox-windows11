; DesktopBox Native Windows x64 installer
; Build: ISCC.exe DesktopBox.Native.iss

#define MyAppName "DesktopBox Native"
#define MyAppVersion "0.2.13"
#define MyAppExeName "DesktopBox.exe"
#define MyAppSource "..\..\publish-native"

[Setup]
AppId={{DA783EDC-D703-4A83-85FB-914324470B45}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher=DesktopBox
DefaultDirName={localappdata}\Programs\DesktopBox Native
DefaultGroupName=DesktopBox Native
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
UninstallDisplayIcon={app}\{#MyAppExeName}
OutputDir=..\..\release
OutputBaseFilename=DesktopBox-Native-{#MyAppVersion}-Setup-x64
Compression=lzma2/ultra64
SolidCompression=yes
LZMAUseSeparateProcess=yes
SetupLogging=yes
LicenseFile=..\..\LICENSE
SetupIconFile=assets\desktopbox.ico

[Languages]
Name: "chinesesimp"; MessagesFile: "..\..\installer\ChineseSimplified.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "startup"; Description: "开机时启动 DesktopBox Native"; GroupDescription: "其他选项："

[Files]
Source: "{#MyAppSource}\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#MyAppSource}\boxes.seed.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "README.md"; DestDir: "{app}"; DestName: "原生版使用说明.md"; Flags: ignoreversion

[Icons]
Name: "{group}\DesktopBox Native"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"
Name: "{group}\卸载 DesktopBox Native"; Filename: "{uninstallexe}"
Name: "{autodesktop}\DesktopBox Native"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; Tasks: desktopicon
Name: "{userstartup}\DesktopBox Native"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; Tasks: startup

[Registry]
; The WPF stable build used this Run value. Remove it during migration so only
; the native build starts after sign-in.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "DesktopBox"; Flags: deletevalue

[InstallDelete]
; Also clean up the exact legacy shortcut name if an older package created it.
Type: files; Name: "{userstartup}\DesktopBox.lnk"

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "运行 DesktopBox Native"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\boxes.seed.json"

[Code]
procedure CurStepChanged(CurStep: TSetupStep);
var
  TargetConfig: String;
  StableConfig: String;
  SeedConfig: String;
begin
  if CurStep <> ssPostInstall then
    exit;

  TargetConfig := ExpandConstant('{app}\boxes.json');
  StableConfig := ExpandConstant('{localappdata}\Programs\DesktopBox\boxes.json');
  SeedConfig := ExpandConstant('{app}\boxes.seed.json');
  if not FileExists(TargetConfig) then
  begin
    if FileExists(StableConfig) then
      CopyFile(StableConfig, TargetConfig, False)
    else
      CopyFile(SeedConfig, TargetConfig, False);
  end;
  DeleteFile(SeedConfig);
end;
