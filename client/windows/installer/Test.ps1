#requires -Version 7.3
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/../../..").Path
$version = (Select-String -Path "$root/client/pubspec.yaml" -Pattern '^version: (\d+\.\d+\.\d+)$').Matches.Groups[1].Value
$base = "$root\dist\vpk\PictrelMesh-$version-Windows-x64"
$uninstallRoot = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$menuDir = Join-Path ([Environment]::GetFolderPath('Programs')) 'PictrelMesh'
$config = Join-Path ([Environment]::GetFolderPath('ApplicationData')) 'PictrelMesh'

function Get-AppEntry {
    Get-ChildItem $uninstallRoot -ErrorAction SilentlyContinue | ForEach-Object {
        try {
            $entry = Get-ItemProperty $_.PSPath
            if ($entry.DisplayName -eq 'PictrelMesh') { $entry }
        } catch {
        }
    } | Select-Object -First 1
}

function Invoke-Installer($File, $Arguments) {
    $process = Start-Process -FilePath $File -ArgumentList $Arguments -Wait -PassThru
    if ($process.ExitCode) { throw "$File failed: $($process.ExitCode)" }
}

function Get-UninstallerPath($Entry, $InstallDirectory) {
    if ($Entry.UninstallString -match '^"([^"]+)"') { return $Matches[1] }
    if ($Entry.UninstallString) { return $Entry.UninstallString.Split(' ')[0] }
    return Join-Path $InstallDirectory 'unins000.exe'
}

function Assert-PayloadMatches($PayloadDirectory, $InstallDirectory) {
    Get-ChildItem $PayloadDirectory -Recurse -File -Force | ForEach-Object {
        $relative = [IO.Path]::GetRelativePath($PayloadDirectory, $_.FullName)
        $installed = Join-Path $InstallDirectory $relative
        if (!(Test-Path -LiteralPath $installed) -or
            (Get-FileHash -LiteralPath $installed).Hash -ne (Get-FileHash -LiteralPath $_.FullName).Hash) {
            throw "File mismatch: $installed"
        }
    }
}

if (!(Test-Path "$base-Setup.exe") -or !(Test-Path "$base.zip")) {
    throw 'Build the Inno Setup installer and portable ZIP first'
}
if ((Get-AppEntry) -or (Test-Path (Join-Path $menuDir 'PictrelMesh.lnk')) -or
    (Test-Path (Join-Path $menuDir '卸载 PictrelMesh.lnk')) -or (Test-Path $config) -or
    (Get-Process pictrelmesh -ErrorAction SilentlyContinue)) {
    throw 'Run installer tests on a clean account without PictrelMesh or its settings'
}

$test = New-Item -ItemType Directory -Path "$root/client/build/install-$([guid]::NewGuid())"
$source = "$test\portable"
Expand-Archive "$base.zip" $source
$settings = 'server.json', 'share.json', 'theme.txt'
try {
    $occupied = New-Item -ItemType Directory -Path "$test\occupied\PictrelMesh" -Force
    Set-Content "$occupied\LICENSE" $test.Name -NoNewline
    $blocked = Start-Process "$base-Setup.exe" -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR=`"$occupied`"" -Wait -PassThru
    if (!$blocked.ExitCode -or (Get-AppEntry) -or (Get-Content "$occupied\LICENSE" -Raw) -cne $test.Name) {
        throw 'Installer accepted an unrelated non-empty directory'
    }
    foreach ($deleteConfig in $false, $true) {
        New-Item -ItemType Directory -Path $config -Force | Out-Null
        foreach ($file in $settings + 'unrelated.txt') { Set-Content "$config/$file" $test.Name -NoNewline }

        $parent = if ($deleteConfig) {
            "$test\新目录 tools\PictrelMesh"
        } else {
            "$test\新目录 tools"
        }
        $dir = if ($parent -match '\\PictrelMesh$') { $parent } else { "$parent\PictrelMesh" }
        New-Item -ItemType Directory -Path $parent -Force | Out-Null
        if (!$deleteConfig) { Set-Content "$parent/LICENSE" $test.Name -NoNewline }
        Invoke-Installer "$base-Setup.exe" "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR=`"$parent`""
        if (!$deleteConfig -and (Get-Content "$parent/LICENSE" -Raw) -cne $test.Name) { throw 'Overwrote parent file' }

        $app = Get-AppEntry
        if (!$app) { throw 'Inno Setup uninstall registration is missing' }
        $uninstaller = Get-UninstallerPath $app $dir
        $link = Join-Path $menuDir 'PictrelMesh.lnk'
        $uninstallLink = Join-Path $menuDir '卸载 PictrelMesh.lnk'
        if ($app.DisplayVersion -ne $version -or $app.InstallLocation.TrimEnd('\') -ne $dir -or
            !(Test-Path -LiteralPath $link) -or !(Test-Path -LiteralPath $uninstallLink) -or
            !(Test-Path -LiteralPath $uninstaller) -or !(Test-Path "$dir/pictrelmesh.exe")) {
            throw 'Inno Setup registration or shortcuts are incorrect'
        }
        Assert-PayloadMatches $source $dir
        if (!(Test-Path "$dir/卸载 PictrelMesh.lnk")) { throw 'Missing local uninstall shortcut' }
        Set-Content "$dir/unrelated.txt" $test.Name -NoNewline
        Invoke-Installer "$base-Setup.exe" "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR=`"$dir`""
        Assert-PayloadMatches $source $dir

        $arguments = '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
        if ($deleteConfig) { $arguments += ' /DELETECONFIG=1' }
        Invoke-Installer $uninstaller $arguments
        if ((Get-Content "$dir/unrelated.txt" -Raw) -cne $test.Name) { throw 'Lost unrelated file' }
        Remove-Item "$dir/unrelated.txt"
        if (!(Get-ChildItem $dir -Force)) { [IO.Directory]::Delete($dir) }
        if ((Get-AppEntry) -or (Test-Path $link) -or (Test-Path $uninstallLink) -or (Test-Path $dir)) {
            throw 'Uninstall left files, shortcuts, or registration behind'
        }
        if ($deleteConfig) {
            foreach ($file in $settings) {
                if (Test-Path "$config/$file") { throw "Failed to delete $file" }
            }
            if ((Get-Content "$config/unrelated.txt" -Raw) -ne $test.Name) { throw 'Lost unrelated configuration file' }
            Write-Host 'Inno Setup uninstall with configuration removal passed'
        } else {
            foreach ($file in $settings + 'unrelated.txt') {
                if ((Get-Content "$config/$file" -Raw) -ne $test.Name) { throw "Lost configuration file: $file" }
            }
            Write-Host 'Inno Setup uninstall preserving configuration passed'
        }
    }
} finally {
    foreach ($file in $settings + 'unrelated.txt') {
        $path = Join-Path $config $file
        if ((Test-Path -LiteralPath $path) -and (Get-Content -LiteralPath $path -Raw) -ceq $test.Name) {
            Remove-Item -LiteralPath $path
        }
    }
    if ((Test-Path $config) -and !(Get-ChildItem -LiteralPath $config -Force)) { [IO.Directory]::Delete($config) }
    if (!(Get-AppEntry)) { Remove-Item -LiteralPath $test.FullName -Recurse -Force }
}
