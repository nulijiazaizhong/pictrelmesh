#ifndef MyAppVersion
#error MyAppVersion must be provided with /DMyAppVersion=<version>
#endif
#ifndef PayloadDir
#error PayloadDir must be provided with /DPayloadDir=<path>
#endif
#ifndef OutputDir
#error OutputDir must be provided with /DOutputDir=<path>
#endif

#define AppIconFile "..\\runner\\resources\\app_icon.ico"

[Setup]
AppId={{A7D0F8F4-6E47-4E08-9E40-1E4C4D9D7D1C}
AppName=PictrelMesh
AppVersion={#MyAppVersion}
AppPublisher=PictrelMesh contributors
AppPublisherURL=https://github.com/nulijiazaizhong/pictrelmesh
DefaultDirName={localappdata}\PictrelMesh
DisableDirPage=no
AppendDefaultDirName=yes
Uninstallable=yes
CreateUninstallRegKey=yes
DirExistsWarning=no
DefaultGroupName=PictrelMesh
DisableProgramGroupPage=yes
VersionInfoVersion={#MyAppVersion}.0
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile={#AppIconFile}
UninstallDisplayIcon={app}\pictrelmesh.exe
UninstallDisplayName=PictrelMesh
OutputDir={#OutputDir}
OutputBaseFilename=PictrelMesh-{#MyAppVersion}-Windows-x64-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "{#PayloadDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\PictrelMesh"; Filename: "{app}\pictrelmesh.exe"; WorkingDir: "{app}"; IconFilename: "{app}\pictrelmesh.exe"
Name: "{group}\卸载 PictrelMesh"; Filename: "{uninstallexe}"
Name: "{app}\卸载 PictrelMesh"; Filename: "{uninstallexe}"

[Code]
function HasPictrelMeshSuffix(const Path: String): Boolean;
var
  NormalizedPath: String;
begin
  NormalizedPath := RemoveBackslashUnlessRoot(Path);
  Result := CompareText(ExtractFileName(NormalizedPath), 'PictrelMesh') = 0;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  if CurPageID = wpSelectDir then
  begin
    if not HasPictrelMeshSuffix(WizardDirValue) then
      WizardForm.DirEdit.Text := AddBackslash(WizardDirValue) + 'PictrelMesh'
    else if HasPictrelMeshSuffix(ExtractFileDir(WizardDirValue)) then
      WizardForm.DirEdit.Text := ExtractFileDir(WizardDirValue);
  end;
  Result := True;
end;

function GetFileAttributes(Path: String): LongWord;
  external 'GetFileAttributesW@kernel32.dll stdcall';

function IsEmptyDirectory(const Path: String): Boolean;
var
  Entry: TFindRec;
begin
  Result := False;
  if FindFirst(AddBackslash(Path) + '*', Entry) then
  try
    repeat
      if (Entry.Name <> '.') and (Entry.Name <> '..') then Exit;
    until not FindNext(Entry);
    Result := True;
  finally
    FindClose(Entry);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Path, Previous, Key: String;
begin
  Path := RemoveBackslashUnlessRoot(ExpandConstant('{app}'));
  Result := '请选择独立的 PictrelMesh 安装目录。';
  if not HasPictrelMeshSuffix(Path) then Exit;
  Key := 'Software\Microsoft\Windows\CurrentVersion\Uninstall\' +
    ExpandConstant('{#SetupSetting("AppId")}') + '_is1';
  if RegQueryStringValue(HKCU, Key, 'InstallLocation', Previous) and
     (CompareText(RemoveBackslashUnlessRoot(Previous), Path) <> 0) then
  begin
    Result := '请在原目录升级，或先卸载已安装的 PictrelMesh。';
    Exit;
  end;
  if DirExists(Path) then
  begin
    Result := '该文件夹已被占用，请选择空目录或原安装目录。';
    if (GetFileAttributes(Path) and $400) <> 0 then Exit;
    if not IsEmptyDirectory(Path) then
    begin
      if (Previous = '') or not FileExists(Path + '\pictrelmesh.exe') or
         not FileExists(Path + '\unins000.exe') or not FileExists(Path + '\unins000.dat') then Exit;
    end;
  end;
  Result := '';
end;

function ShouldDeleteConfig: Boolean;
var
  I: Integer;
begin
  Result := True;
  for I := 1 to ParamCount do
    if (CompareText(ParamStr(I), '/DELETECONFIG') = 0) or
       (CompareText(ParamStr(I), '/DELETECONFIG=1') = 0) then
      Exit;
  Result := False;
end;

procedure DeleteOptionalConfig;
var
  ConfigDir: String;
begin
  ConfigDir := ExpandConstant('{userappdata}\PictrelMesh');
  DeleteFile(AddBackslash(ConfigDir) + 'server.json');
  DeleteFile(AddBackslash(ConfigDir) + 'share.json');
  DeleteFile(AddBackslash(ConfigDir) + 'theme.txt');
  RemoveDir(ConfigDir);
end;

procedure CurUninstallStepChanged(UninstallStep: TUninstallStep);
begin
  if (UninstallStep = usPostUninstall) and ShouldDeleteConfig then
    DeleteOptionalConfig;
end;
