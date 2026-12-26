#requires -Version 7.3
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/../../..").Path
$version = (Select-String -Path "$root/client/pubspec.yaml" -Pattern '^version: (\d+\.\d+\.\d+)$').Matches.Groups[1].Value
$base = "$root\dist\vpk\PictrelMesh-$version-Windows-x64"
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\MSI:PictrelMesh'
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'PictrelMesh.lnk'
$uninstallLink = Join-Path ([Environment]::GetFolderPath('Programs')) '卸载 PictrelMesh.lnk'
$config = Join-Path ([Environment]::GetFolderPath('ApplicationData')) 'PictrelMesh'
if ((Test-Path $key) -or (Test-Path $link) -or (Test-Path $uninstallLink) -or (Test-Path $config) -or (Get-Process pictrelmesh -ErrorAction SilentlyContinue)) {
    throw 'Run installer tests on a clean account without PictrelMesh or its settings'
}
function Invoke-Installer($File, $Arguments) {
    $process = Start-Process $File -ArgumentList $Arguments -Wait -PassThru
    if ($process.ExitCode) { throw "$File failed: $($process.ExitCode)" }
}

$test = New-Item -ItemType Directory -Path "$root/client/build/install-$([guid]::NewGuid())"
$source = "$test\portable"
Expand-Archive "$base.zip" $source
$settings = 'server.json', 'share.json', 'theme.txt'
New-Item -ItemType Directory -Path $config | Out-Null
foreach ($file in $settings + 'unrelated.txt') { Set-Content "$config/$file" $test.Name -NoNewline }
foreach ($format in 'exe', 'msi') {
    $parent = "$test\新目录 $format\tooks"
    $dir = "$parent\PictrelMesh"
    if ($format -eq 'exe') {
        Invoke-Installer "$base-Setup.exe" "--silent --installto `"$parent`""
    } else {
        Invoke-Installer msiexec.exe "/i `"$base.msi`" /qn /norestart VELOPACK_INSTALLDIR=`"$dir`""
    }
    $app = Get-ItemProperty $key
    $localLink = "$dir\卸载 PictrelMesh.lnk"
    $shell = New-Object -ComObject Shell.Application
    foreach ($path in $uninstallLink, $localLink) {
        if (!(Test-Path -LiteralPath $path)) { throw "Missing uninstall shortcut: $path" }
        $folder = $shell.NameSpace((Split-Path $path -Parent))
        $shortcut = $folder.ParseName((Split-Path $path -Leaf)).GetLink()
        if ([IO.Path]::GetFileName($shortcut.Path) -ne 'msiexec.exe' -or
            $shortcut.Arguments -ne (($app.UninstallString -replace '^msiexec.exe ', '') + ' PM_UNINSTALL=1')) {
            throw "Incorrect uninstall command: $path"
        }
    }
    if ($app.DisplayVersion -ne $version -or $app.InstallLocation.TrimEnd('\') -ne $dir -or
        $app.UninstallString -notmatch '^msiexec.exe /i \{[0-9A-F-]+\}$' -or !(Test-Path $link) -or
        !(Test-Path "$dir/.msi-installed") -or !(Test-Path "$dir/PictrelMesh.exe")) { throw 'Registration failed' }
    Get-ChildItem $source -Recurse -File -Force | ForEach-Object {
        $installed = Join-Path "$dir/current" ([IO.Path]::GetRelativePath($source, $_.FullName))
        if ((Get-FileHash -LiteralPath $installed).Hash -ne (Get-FileHash -LiteralPath $_.FullName).Hash) {
            throw "File mismatch: $installed"
        }
    }
    $options = $app.QuietUninstallString -replace '^msiexec.exe ', ''
    if ($format -eq 'msi') {
        Set-Content "$dir/unrelated.txt" $test.Name -NoNewline
        $options += ' DELETECONFIG=1'
    }
    Invoke-Installer msiexec.exe "$options /norestart"
    if ((Test-Path $key) -or (Test-Path $link) -or (Test-Path $uninstallLink) -or (Test-Path $localLink) -or
        (Test-Path "$dir/current") -or (Test-Path "$dir/PictrelMesh.exe")) {
        throw 'Uninstall left files or registration behind'
    }
    if ($format -eq 'exe' -and (Test-Path $dir)) { throw 'Empty installation directory left behind' }
    if ($format -eq 'msi' -and (Get-Content "$dir/unrelated.txt" -Raw) -ne $test.Name) { throw 'Lost unrelated file' }
    foreach ($file in $settings) {
        if ($format -eq 'exe' -and (Get-Content "$config/$file" -Raw) -ne $test.Name) { throw "Lost $file" }
        if ($format -eq 'msi' -and (Test-Path "$config/$file")) { throw "Failed to delete $file" }
    }
    if ((Get-Content "$config/unrelated.txt" -Raw) -ne $test.Name) { throw 'Lost unrelated configuration file' }
    Write-Host "$format installation and removal passed"
}
Remove-Item "$config/unrelated.txt"
[IO.Directory]::Delete($config)
Remove-Item -LiteralPath $test.FullName -Recurse -Force
