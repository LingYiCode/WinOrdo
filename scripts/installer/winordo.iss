; Keep AppId stable for in-place upgrades. All destinations are per user.
#define ProjectUrl "https://github.com/LingYiCode/WinOrdo"

[Setup]
AppId={{3C249CD0-DE13-4B8C-97B1-894A78BD51E5}
AppName=WinOrdo
AppVersion={#AppVersion}
AppPublisher=LingYi
AppPublisherURL={#ProjectUrl}
AppSupportURL={#ProjectUrl}/issues
AppUpdatesURL={#ProjectUrl}/releases
VersionInfoCompany=LingYi
VersionInfoDescription=WinOrdo Setup
VersionInfoProductName=WinOrdo
VersionInfoVersion={#AppVersion}.0
VersionInfoProductTextVersion={#AppVersion}
VersionInfoTextVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\WinOrdo
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
DisableProgramGroupPage=yes
DisableDirPage=auto
UninstallDisplayIcon={app}\WinOrdo.exe
SetupIconFile=..\..\assets\winordo.ico
WizardStyle=modern dynamic windows11
Compression=lzma2
SolidCompression=yes
RestartApplications=no
OutputBaseFilename=WinOrdo-{#AppVersion}-setup-x64

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "zh"; MessagesFile: "ChineseSimplified.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#Payload}\WinOrdo.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\README.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\notices\*"; DestDir: "{app}\notices"; Flags: ignoreversion
Source: "LICENSE-ChineseSimplified"; DestDir: "{app}\notices"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\WinOrdo"; Filename: "{app}\WinOrdo.exe"; WorkingDir: "{app}"
Name: "{userdesktop}\WinOrdo"; Filename: "{app}\WinOrdo.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\WinOrdo.exe"; Description: "{cm:LaunchProgram,WinOrdo}"; Flags: nowait postinstall skipifsilent
