; DesktopBox Windows x64 installer
; Build: ISCC.exe DesktopBox.iss

#define MyAppName "DesktopBox"
#define MyAppExeName "DesktopBox.exe"
#define MyAppSource "publish-installer\DesktopBox.exe"
#define MyAppVersion GetVersionNumbersString(MyAppSource)

[Setup]
AppId={{18B23221-60F1-47B9-9FC5-EDE7AA06A398}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher=DesktopBox
DefaultDirName={localappdata}\Programs\DesktopBox
DefaultGroupName=DesktopBox
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
UninstallDisplayIcon={app}\{#MyAppExeName}
OutputDir=release
OutputBaseFilename=DesktopBox-{#MyAppVersion}-Setup-x64
Compression=lzma2/ultra64
SolidCompression=yes
LZMAUseSeparateProcess=yes
CompressionThreads=auto
SetupLogging=yes
LicenseFile=LICENSE

[Languages]
Name: "chinesesimp"; MessagesFile: "installer\ChineseSimplified.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#MyAppSource}"; DestDir: "{app}"; Flags: ignoreversion
Source: "使用说明.md"; DestDir: "{app}"; Flags: ignoreversion
; 首次安装时迁移当前盒子布局与整理记录。已有配置永不覆盖，卸载也保留用户数据。
Source: "installer\seed\boxes.json"; DestDir: "{app}"; Flags: onlyifdoesntexist uninsneveruninstall
Source: "installer\seed\organize.json"; DestDir: "{app}"; Flags: onlyifdoesntexist uninsneveruninstall

[Icons]
Name: "{group}\DesktopBox"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"
Name: "{group}\卸载 DesktopBox"; Filename: "{uninstallexe}"
Name: "{autodesktop}\DesktopBox"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "运行 DesktopBox"; Flags: nowait postinstall skipifsilent
