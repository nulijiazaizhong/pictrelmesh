#requires -Version 7.3
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = (Resolve-Path "$PSScriptRoot/../../..").Path
$version = (Select-String -Path "$root/client/pubspec.yaml" -Pattern '^version: (\d+\.\d+\.\d+)$').Matches.Groups[1].Value
$source = "$root/client/build/windows/x64/runner/Release"
$icon = "$root/client/windows/runner/resources/app_icon.ico"
$base = "$root/dist/vpk/PictrelMesh-$version-Windows-x64"
if (!$version -or (Get-Item "$source/pictrelmesh.exe").VersionInfo.ProductVersion -ne $version) {
    throw 'Build the matching Flutter Windows release first'
}
if ((vpk --help | Out-String) -notmatch 'Velopack CLI 1\.2\.161,') {
    throw 'Install vpk 1.2.161 with dotnet tool install -g vpk --version 1.2.161'
}
foreach ($file in 'flutter_windows.dll', 'pictrelmesh_core.dll', 'msvcp140.dll', 'vcruntime140.dll', 'data/app.so', 'data/icudtl.dat', 'data/flutter_assets', 'LICENSE') {
    if (!(Test-Path "$source/$file")) { throw "Missing $file" }
}
$work = New-Item -ItemType Directory -Path "$root/client/build/pack-$([guid]::NewGuid())"
try {
    $payload = New-Item -ItemType Directory -Path "$work/payload"
    Copy-Item "$source/*", "$root/NOTICE", "$root/licenses" -Destination $payload -Recurse
    vpk pack --skip-updates --packId PictrelMesh --packVersion $version --packDir $payload `
        --runtime win-x64 --mainExe pictrelmesh.exe --packAuthors 'PictrelMesh contributors' `
        --icon $icon --shortcuts StartMenuRoot --instLocation PerUser --msi --noPortable `
        --skipVeloAppCheck --outputDir "$work/releases"
    $msi = "$work/releases/PictrelMesh-win.msi"
    pwsh -NoProfile -File "$PSScriptRoot/Customize-Msi.ps1" $msi
    Set-Content "$work/Version.cs" "[assembly: System.Reflection.AssemblyVersion(`"$version.0`")]"
    & "$env:WINDIR/Microsoft.NET/Framework64/v4.0.30319/csc.exe" /nologo /target:winexe /platform:x64 `
        "/win32icon:$(Resolve-Path $icon)" "/resource:$(Resolve-Path $msi),PictrelMesh.msi" `
        "/out:$work\Setup.exe" "$PSScriptRoot\Setup.cs" "$work\Version.cs"
    New-Item -ItemType Directory -Path "$root/dist/vpk" -Force | Out-Null
    Compress-Archive -Path "$payload/*" -DestinationPath "$base.zip" -Force
    Copy-Item $msi "$base.msi" -Force
    Copy-Item "$work/Setup.exe" "$base-Setup.exe" -Force
} finally {
    Remove-Item -LiteralPath $work.FullName -Recurse -Force
}
