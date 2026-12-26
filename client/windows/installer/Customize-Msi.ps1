param([Parameter(Mandatory)][string]$Path)

$ErrorActionPreference = 'Stop'
$installer = New-Object -ComObject WindowsInstaller.Installer
$db = $installer.OpenDatabase((Resolve-Path $Path).Path, 1)

function Invoke-MsiSql([string]$Sql) {
    try {
        $view = $db.OpenView(($Sql -replace '\r?\n\s*', ' '))
        $view.Execute()
        $view.Close()
    } catch {
        throw "MSI query failed: $Sql ($_)"
    }
}

# Velopack's recursive cleanup is unsafe in a user-selected folder. MSI owns the files.
# Flutter also has no Velopack lifecycle handlers, so skip those launches.
foreach ($action in 'RustCleanup', 'SetRustCleanupData', 'InstallHookDeferred', 'SetInstallHookData', 'UninstallHookDeferred', 'SetUninstallHookData') {
    Invoke-MsiSql "DELETE FROM InstallExecuteSequence WHERE ``Action`` = '$action'"
    Invoke-MsiSql "DELETE FROM CustomAction WHERE ``Action`` = '$action'"
}

# /x skips the maintenance wizard. Route Settings through the full UI.
Invoke-MsiSql "UPDATE Registry SET ``Value`` = 'msiexec.exe /i [ProductCode]' WHERE ``Name`` = 'UninstallString'"
Invoke-MsiSql "UPDATE Control SET Control_Next = 'InstallPath' WHERE Dialog_ = 'VerifyReadyDlg' AND Control = 'BannerBitmap'"
function Add-ReadyControl($Id, $Type, $X, $Y, $Width, $Property, $Text, $Next, $Condition) {
    Invoke-MsiSql "INSERT INTO Control (Dialog_, Control, ``Type``, X, Y, Width, Height, Attributes, Property, ``Text``, Control_Next)
        VALUES ('VerifyReadyDlg', '$Id', '$Type', $X, $Y, $Width, 18, 2, '$Property', '$Text', '$Next')"
    Invoke-MsiSql "INSERT INTO ControlCondition (Dialog_, Control_, ``Action``, ``Condition``)
        VALUES ('VerifyReadyDlg', '$Id', 'Show', '$Condition')"
}
Add-ReadyControl 'PathLabel' 'Text' 25 152 320 '' '安装位置（自动创建缺少的目录）' '' 'NOT Installed'
Add-ReadyControl 'InstallPath' 'PathEdit' 25 172 254 'INSTALLFOLDER' '' 'Browse' 'NOT Installed'
Add-ReadyControl 'Browse' 'PushButton' 285 172 60 '' '浏览(&R)...' 'DeleteConfig' 'NOT Installed'
Add-ReadyControl 'DeleteConfig' 'CheckBox' 25 164 320 'DELETECONFIG' '同时删除当前用户的服务器、分享和主题配置(&D)' 'Install' 'WixUI_InstallMode = "Remove"'
Invoke-MsiSql "INSERT INTO CheckBox (Property, ``Value``) VALUES ('DELETECONFIG', '1')"
Invoke-MsiSql "INSERT INTO Property (Property, ``Value``) VALUES ('_BrowseProperty', 'INSTALLFOLDER')"
Invoke-MsiSql "INSERT INTO ControlEvent (Dialog_, Control_, Event, Argument, ``Condition``, Ordering)
    VALUES ('VerifyReadyDlg', 'Browse', 'SpawnDialog', 'BrowseDlg', '1', 1)"
# Velopack 1.2.161 validates WIXUI_INSTALLDIR as a path, not a property name.
Invoke-MsiSql "INSERT INTO ControlEvent (Dialog_, Control_, Event, Argument, ``Condition``, Ordering)
    VALUES ('BrowseDlg', 'OK', '[WIXUI_INSTALLDIR]', '[INSTALLFOLDER]', '1', 2)"
Invoke-MsiSql "DELETE FROM ControlEvent WHERE Dialog_ = 'BrowseDlg' AND Control_ = 'OK' AND Event = 'EndDialog'"
Invoke-MsiSql 'INSERT INTO ControlEvent (Dialog_, Control_, Event, Argument, `Condition`, Ordering)
    VALUES (''BrowseDlg'', ''OK'', ''EndDialog'', ''Return'', ''WIXUI_INSTALLDIR_VALID="1"'', 5)'
Invoke-MsiSql "INSERT INTO ControlEvent (Dialog_, Control_, Event, Argument, ``Condition``, Ordering)
    VALUES ('VerifyReadyDlg', 'InstallNoShield', 'SetTargetPath', 'INSTALLFOLDER', '1', 0)"

# Only resolve this private directory on explicit removal. RemoveFile participates in rollback.
Invoke-MsiSql "INSERT INTO CustomAction (``Action``, ``Type``, Source, Target)
    VALUES ('SetConfigFolder', 51, 'ConfigFolder', '[AppDataFolder]PictrelMesh\')"
Invoke-MsiSql 'INSERT INTO InstallExecuteSequence (`Action`, `Condition`, Sequence)
    VALUES (''SetConfigFolder'', ''REMOVE="ALL" AND NOT UPGRADINGPRODUCTCODE AND DELETECONFIG="1"'', 3400)'
Invoke-MsiSql 'CREATE TABLE `RemoveFile` (`FileKey` CHAR(72) NOT NULL, `Component_` CHAR(72) NOT NULL,
    `FileName` CHAR(255) LOCALIZABLE, `DirProperty` CHAR(72) NOT NULL, `InstallMode` SHORT NOT NULL PRIMARY KEY `FileKey`)'
foreach ($file in 'server.json', 'share.json', 'theme.txt') {
    Invoke-MsiSql "INSERT INTO RemoveFile (FileKey, Component_, FileName, DirProperty, InstallMode)
        VALUES ('$file', 'ArpRegistration', '$file', 'ConfigFolder', 2)"
}
Invoke-MsiSql "INSERT INTO RemoveFile (FileKey, Component_, DirProperty, InstallMode)
    VALUES ('EmptyConfigFolder', 'ArpRegistration', 'ConfigFolder', 2)"
$db.Commit()
