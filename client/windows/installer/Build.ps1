#requires -Version 7.3
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = (Resolve-Path "$PSScriptRoot/../../..").Path
$version = (Select-String -Path "$root/client/pubspec.yaml" -Pattern '^version: (\d+\.\d+\.\d+)$').Matches.Groups[1].Value
$source = "$root/client/build/windows/x64/runner/Release"
$output = "$root/dist/vpk"
$name = "PictrelMesh-$version-Windows-x64"
$compiler = (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source
if (!$compiler) {
    $keys = 'HKCU:\Software', 'HKLM:\Software', 'HKLM:\Software\WOW6432Node' | ForEach-Object {
        "$_\Microsoft\Windows\CurrentVersion\Uninstall\Inno Setup [67]_is1"
    }
    $compiler = Get-ItemProperty -Path $keys -ErrorAction SilentlyContinue |
        Where-Object InstallLocation | ForEach-Object { Join-Path $_.InstallLocation 'ISCC.exe' } |
        Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
}
if (!$compiler) { throw 'Install Inno Setup 6 or 7 or add ISCC.exe to PATH' }
if (!$version -or !(Test-Path "$source/pictrelmesh.exe") -or
    (Get-Item "$source/pictrelmesh.exe").VersionInfo.ProductVersion -ne $version) {
    throw 'Build the matching Flutter Windows release first'
}
foreach ($file in 'flutter_windows.dll', 'pictrelmesh_core.dll', 'msvcp140.dll', 'vcruntime140.dll', 'data/app.so', 'data/icudtl.dat', 'data/flutter_assets', 'LICENSE') {
    if (!(Test-Path "$source/$file")) { throw "Missing $file" }
}
$work = New-Item -ItemType Directory -Path "$root/client/build/pack-$([guid]::NewGuid())"
try {
    $payload = New-Item -ItemType Directory -Path "$work/payload"
    Copy-Item "$source/*", "$root/NOTICE", "$root/licenses" -Destination $payload -Recurse
    & $compiler "/DMyAppVersion=$version" "/DPayloadDir=$payload" "/DOutputDir=$work" "$PSScriptRoot/PictrelMesh.iss"
    Compress-Archive -Path "$payload/*" -DestinationPath "$work/$name.zip"
    New-Item -ItemType Directory -Path $output -Force | Out-Null
    Copy-Item "$work/$name-Setup.exe", "$work/$name.zip" -Destination $output -Force
} finally {
    Remove-Item -LiteralPath $work.FullName -Recurse -Force
}
