param(
    [Parameter(Mandatory)][string]$Ndk,
    [Parameter(Mandatory)][string]$OutputDir,
    [Parameter(Mandatory)][ValidateSet('debug', 'release')][string]$Variant
)
$ErrorActionPreference = 'Stop'
$env:ANDROID_NDK_HOME = $Ndk
$tools = Join-Path $Ndk 'toolchains/llvm/prebuilt/windows-x86_64/bin'
if (!(Test-Path "$tools/clang.exe")) { throw "Install Android NDK 29.0.14206865 in Android Studio" }
$targets = @('aarch64-linux-android')
if ($Variant -eq 'debug') { $targets += 'x86_64-linux-android' }
$env:CARGO_TARGET_DIR = [IO.Path]::GetFullPath("$PSScriptRoot/../app/build/rust/$Variant")
# Cargo tracks SODIUM_LIB_DIR by value, so the path must identify the archive inputs.
$sodiumScript = Join-Path $PSScriptRoot 'build-sodium.ps1'
$hashes = (Get-FileHash -LiteralPath $sodiumScript, "$PSScriptRoot/../../../Cargo.lock", "$Ndk/source.properties").Hash
$digest = [Security.Cryptography.SHA256]::HashData([Text.Encoding]::ASCII.GetBytes($hashes -join ''))
$sodiumKey = [Convert]::ToHexString($digest, 0, 8)
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS = '-C link-arg=-Wl,-z,max-page-size=16384'
$env:CARGO_TARGET_X86_64_LINUX_ANDROID_RUSTFLAGS = $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS
Push-Location $PSScriptRoot
try {
    foreach ($target in $targets) {
        $env:SODIUM_LIB_DIR = Join-Path $env:CARGO_TARGET_DIR "sodium/$target/$sodiumKey"
        & $sodiumScript -Target $target -OutputDir $env:SODIUM_LIB_DIR
        cargo ndk --platform 31 -t $target -o $OutputDir build --lib --locked --release -p android-native
        if ($LASTEXITCODE) { throw "Rust build failed for $target" }
    }
} finally {
    Pop-Location
}
