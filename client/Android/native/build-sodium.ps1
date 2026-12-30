param(
    [Parameter(Mandatory)][ValidateSet('aarch64-linux-android', 'x86_64-linux-android')][string]$Target,
    [Parameter(Mandatory)][string]$OutputDir
)
$ErrorActionPreference = 'Stop'
$tools = Join-Path $env:ANDROID_NDK_HOME 'toolchains/llvm/prebuilt/windows-x86_64/bin'
$metadata = cargo metadata --locked --format-version 1 --filter-platform $Target | ConvertFrom-Json -AsHashtable
if ($LASTEXITCODE) { throw 'Unable to resolve Cargo dependencies' }
$package = $metadata.packages | Where-Object { $_.name -eq 'libsodium-sys' -and $_.version -eq '0.2.7' }
if (!$package) { throw 'Check the Android build against the new libsodium-sys source layout' }
$root = Join-Path (Split-Path $package.manifest_path) 'libsodium'
$source = Join-Path $root 'src/libsodium'
$dir = New-Item -ItemType Directory -Force $OutputDir
$lib = Join-Path $dir.FullName 'liblibsodium.a'
if (Test-Path -LiteralPath $lib -PathType Leaf) { return }

# libsodium-sys runs an MSVC host build script. Use the portable source list with the Android toolchain.
$makefile = Get-Content -Raw (Join-Path $source 'Makefile.am')
$common = ($makefile -split 'if HAVE_TI_MODE')[0]
$files = [regex]::Matches($common, '[\w/-]+\.c\b').Value + @(
    'crypto_stream/salsa20/ref/salsa20_ref.c',
    'randombytes/internal/randombytes_internal_random.c',
    'randombytes/sysrandom/randombytes_sysrandom.c'
)
$flags = @("--target=${Target}31", '-O2', '-fPIC', '-fvisibility=hidden', '-ffunction-sections', '-fdata-sections',
    '-DSODIUM_STATIC', '-DSODIUM_LIBRARY_MINIMAL', '-DCONFIGURED=1', '-DNATIVE_LITTLE_ENDIAN', '-DHAVE_TI_MODE',
    '-DHAVE_PTHREAD', '-DHAVE_SYS_RANDOM_H', '-DHAVE_GETRANDOM', '-DHAVE_SYS_MMAN_H', '-DHAVE_MMAP', '-DHAVE_MLOCK', '-DHAVE_MPROTECT',
    "-I$source/include/sodium", "-I$root/builds/msvc")
Push-Location $dir.FullName
try {
    $inputs = $files | ForEach-Object { Join-Path $source $_ }
    & "$tools/clang.exe" @flags -c @inputs
    if ($LASTEXITCODE) { throw "Compiling libsodium for $Target failed" }
    $objects = $files | ForEach-Object { [IO.Path]::GetFileNameWithoutExtension($_) + '.o' }
    & "$tools/llvm-ar.exe" rcs 'sodium.tmp.a' @objects
    if ($LASTEXITCODE) { throw "Archiving libsodium for $Target failed" }
    Move-Item 'sodium.tmp.a' $lib -Force
} finally {
    Pop-Location
}
