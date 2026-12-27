; Keep AppId stable for in-place upgrades. All destinations are per user.
#define ProjectUrl "https://github.com/LingYiCode/WinOrdo"
#define UserDir "{localappdata}\Programs\WinOrdo"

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
DefaultDirName={#UserDir}
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
DisableProgramGroupPage=yes
UsePreviousAppDir=yes
DisableDirPage=no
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

[Messages]
en.SelectDirLabel3=Install [name] for the current user only.
zh.SelectDirLabel3=仅为当前用户安装 [name]。
en.SelectDirBrowseLabel=Choose a folder you can write to. To upgrade in place, keep the previous folder.
zh.SelectDirBrowseLabel=请选择当前账户可写入的文件夹。要在原位置升级，请保留上次的安装目录。

[CustomMessages]
en.UseUserDir=Use my &default folder
zh.UseUserDir=使用当前用户默认目录(&D)
en.UnwritableDir=Setup cannot write to this folder. Use your default folder or browse to another writable location.
zh.UnwritableDir=安装程序无法写入此文件夹。请使用当前用户默认目录，或点击“浏览”选择其他可写入的位置。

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
Filename: "{app}\WinOrdo.exe"; Description: "{cm:LaunchProgram,WinOrdo}"; Flags: nowait postinstall runasoriginaluser skipifsilent

[Code]
procedure UseUserDir(Sender: TObject);
begin
  WizardForm.DirEdit.Text := ExpandConstant('{#UserDir}');
end;

procedure InitializeWizard;
var
  Button: TNewButton;
begin
  Button := TNewButton.Create(WizardForm);
  Button.Parent := WizardForm.SelectDirPage;
  Button.Caption := CustomMessage('UseUserDir');
  Button.Left := WizardForm.DirEdit.Left;
  Button.Top := WizardForm.DirBrowseButton.Top + WizardForm.DirBrowseButton.Height + ScaleY(8);
  Button.Width := WizardForm.CalculateButtonWidth([Button.Caption]);
  Button.Height := WizardForm.DirBrowseButton.Height;
  Button.OnClick := @UseUserDir;
end;

function OpenDirectory(Path: String; Access, Share: Cardinal; Security: THandle;
  Disposition, Flags: Cardinal; Template: THandle): THandle;
  external 'CreateFileW@kernel32.dll stdcall setuponly';
function CloseHandle(Handle: THandle): Boolean;
  external 'CloseHandle@kernel32.dll stdcall setuponly';

const
  AddFile = $0002;
  AddSubdirectory = $0004;
  ShareAll = $0007;
  OpenExisting = 3;
  DirectoryFlag = $02000000;  // FILE_FLAG_BACKUP_SEMANTICS opens a directory handle

// Check the current token without creating files or changing permissions.
function CanInstallTo(Dir: String): Boolean;
var
  Parent: String;
  Access: Cardinal;
  Handle: THandle;
begin
  Result := False;
  Access := AddFile;
  while not DirExists(Dir) do begin
    Parent := ExtractFileDir(Dir);
    if FileExists(Dir) or (Parent = '') or (Parent = Dir) then
      Exit;
    Dir := Parent;
    Access := AddSubdirectory;
  end;
  Handle := OpenDirectory(Dir, Access, ShareAll, 0, OpenExisting, DirectoryFlag, 0);
  Result := Handle <> THandle(-1);
  if Result then
    CloseHandle(Handle);
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  Dir: String;
begin
  Result := True;
  if CurPageID <> wpSelectDir then
    Exit;
  Dir := WizardDirValue;
  Result := CanInstallTo(Dir);
  if Result then begin
    Dir := AddBackslash(Dir) + 'notices';
    Result := CanInstallTo(Dir);
  end;
  if not Result then begin
    Log('Cannot write to installation directory: ' + Dir);
    if not WizardSilent then
      SuppressibleMsgBox(CustomMessage('UnwritableDir') + #13#10#13#10 + Dir,
        mbError, MB_OK, IDOK);
  end;
end;
