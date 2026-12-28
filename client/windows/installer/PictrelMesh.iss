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
AppendDefaultDirName=no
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
  if (CurPageID = wpSelectDir) and not HasPictrelMeshSuffix(WizardDirValue) then
    WizardForm.DirEdit.Text := AddBackslash(WizardDirValue) + 'PictrelMesh';
  Result := True;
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
