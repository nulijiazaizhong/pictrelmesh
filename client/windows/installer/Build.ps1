#requires -Version 7.3
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = (Resolve-Path "$PSScriptRoot/../../..").Path
$version = (Select-String -Path "$root/client/pubspec.yaml" -Pattern '^version: (\d+\.\d+\.\d+)$').Matches.Groups[1].Value
$source = "$root/client/build/windows/x64/runner/Release"
$output = "$root/dist/vpk"
$base = "$output/PictrelMesh-$version-Windows-x64"
$compiler = $null
$command = Get-Command ISCC.exe -ErrorAction SilentlyContinue
if ($command) {
    $compiler = $command.Source
} else {
    foreach ($candidate in "${env:ProgramFiles(x86)}/Inno Setup 6/ISCC.exe", "$env:ProgramFiles/Inno Setup 6/ISCC.exe") {
        if (Test-Path $candidate) {
            $compiler = $candidate
            break
        }
    }
}
if (!$version -or !(Test-Path "$source/pictrelmesh.exe")) {
    throw 'Build the matching Flutter Windows release first'
}
if (!$compiler) {
    throw 'Install Inno Setup 6 and make ISCC.exe available on PATH'
}
if ((Get-Item "$source/pictrelmesh.exe").VersionInfo.ProductVersion -ne $version) {
    throw 'Build the matching Flutter Windows release first'
}
foreach ($file in 'flutter_windows.dll', 'pictrelmesh_core.dll', 'msvcp140.dll', 'vcruntime140.dll', 'data/app.so', 'data/icudtl.dat', 'data/flutter_assets', 'LICENSE') {
    if (!(Test-Path "$source/$file")) { throw "Missing $file" }
}
$work = New-Item -ItemType Directory -Path "$root/client/build/pack-$([guid]::NewGuid())"
try {
    $payload = New-Item -ItemType Directory -Path "$work/payload"
    Copy-Item "$source/*", "$root/NOTICE", "$root/licenses" -Destination $payload -Recurse
    New-Item -ItemType Directory -Path $output -Force | Out-Null
    Remove-Item "$output/*" -Recurse -Force -ErrorAction SilentlyContinue
    Compress-Archive -Path "$payload/*" -DestinationPath "$base.zip" -Force
    & $compiler "/DMyAppVersion=$version" "/DPayloadDir=$($payload.FullName)" "/DOutputDir=$output" "$PSScriptRoot/PictrelMesh.iss"
    if ($LASTEXITCODE) { throw "Inno Setup compilation failed with exit code $LASTEXITCODE" }
    $artifacts = @(Get-ChildItem $output -File)
    if ($artifacts.Count -ne 2 -or
        !(Test-Path "$base.zip") -or !(Test-Path "$base-Setup.exe")) {
        throw 'Packaging must produce exactly the versioned Setup.exe and ZIP artifacts'
    }
} finally {
    Remove-Item -LiteralPath $work.FullName -Recurse -Force
}
