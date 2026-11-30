; DesktopBox WinUI 3 (Windows 11 x64) Installer Script
#ifndef AppSource
  #define AppSource "..\..\release\winui-x64"
#endif
#ifndef ReleaseDir
  #define ReleaseDir "..\..\release\winui-dist"
#endif
#ifndef AppVersion
  #define AppVersion "0.6.0"
#endif
#define AppExe "DesktopBox.WinUI.exe"

[Setup]
AppId={{B4E7C91D-2A63-4F88-9C51-7E3A8D60B214}
AppName=DesktopBox
AppVersion={#AppVersion}
AppVerName=DesktopBox {#AppVersion} (WinUI 3)
AppPublisher=DesktopBox
AppPublisherURL=https://github.com/accoutmissing/desktopbox-windows11
DefaultDirName={localappdata}\Programs\DesktopBox WinUI
DefaultGroupName=DesktopBox
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
WizardStyle=modern
CloseApplications=yes
CloseApplicationsFilter={#AppExe}
RestartApplications=no
UninstallDisplayIcon={app}\{#AppExe}
OutputDir={#ReleaseDir}
OutputBaseFilename=DesktopBox-WinUI-{#AppVersion}-Setup-x64
Compression=lzma2/fast
SolidCompression=yes
LZMAUseSeparateProcess=yes
LicenseFile=..\..\LICENSE
SetupIconFile=..\..\native\DesktopBox.Native\assets\desktopbox.ico

[Languages]
Name: "chinesesimp"; MessagesFile: "..\..\installer\ChineseSimplified.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#AppSource}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\DesktopBox"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"
Name: "{group}\卸载 DesktopBox"; Filename: "{uninstallexe}"
Name: "{autodesktop}\DesktopBox"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "立即运行 DesktopBox"; Flags: nowait postinstall skipifsilent
