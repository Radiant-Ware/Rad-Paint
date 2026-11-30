# Build a portable Windows zip from the release binary.
#
#   cargo build --release
#   powershell -ExecutionPolicy Bypass -File packaging/make-zip.ps1
#
# The zip holds rad_paint.exe, LICENSE, README.md and CHANGELOG.md in a
# versioned folder. -Version and -Arch override the defaults.

param(
    [string]$Version = "",
    [string]$Arch = "x86_64"
)

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root "target/release/rad_paint.exe"
if (-not (Test-Path $exe)) {
    throw "no binary at $exe; run: cargo build --release"
}

if (-not $Version) {
    $line = Select-String -Path (Join-Path $root "Cargo.toml") -Pattern '^version = "([^"]+)"' | Select-Object -First 1
    if (-not $line) { throw "could not read the version from Cargo.toml" }
    $Version = $line.Matches[0].Groups[1].Value
}

$name = "RadPaint-$Version-windows-$Arch"
$stage = Join-Path $root "target/zip/$name"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force -Path $stage | Out-Null

Copy-Item $exe (Join-Path $stage "rad_paint.exe")
foreach ($file in "LICENSE", "README.md", "CHANGELOG.md") {
    Copy-Item (Join-Path $root $file) $stage
}

$zip = Join-Path $root "target/release/$name.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path $stage -DestinationPath $zip

Write-Output "wrote $zip"
