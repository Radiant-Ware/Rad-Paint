# Build an MSI for Rad Paint.
#
#   cargo build --release
#   powershell -ExecutionPolicy Bypass -File packaging/make-msi.ps1
#
# Needs WiX 5 on PATH:
#   dotnet tool install --global wix --version 5.0.2
#
# WiX 7 is not used on purpose: it refuses to run until its Open Source
# Maintenance Fee EULA is accepted. -Version overrides the version read from
# Cargo.toml.

param(
    [string]$Version = "",
    [string]$Arch = "x64"
)

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root "target/release/rad_paint.exe"
if (-not (Test-Path $exe)) {
    throw "no binary at $exe; run: cargo build --release"
}

if (-not (Get-Command wix -ErrorAction SilentlyContinue)) {
    throw "WiX not found; install WiX 5: dotnet tool install --global wix --version 5.0.2"
}

if (-not $Version) {
    $line = Select-String -Path (Join-Path $root "Cargo.toml") -Pattern '^version = "([^"]+)"' | Select-Object -First 1
    if (-not $line) { throw "could not read the version from Cargo.toml" }
    $Version = $line.Matches[0].Groups[1].Value
}

$msi = Join-Path $root "target/release/RadPaint-$Version-$Arch.msi"
if (Test-Path $msi) { Remove-Item -Force $msi }

& wix build (Join-Path $root "packaging/rad-paint.wxs") `
    -arch $Arch `
    -d "Version=$Version" `
    -d "ExePath=$exe" `
    -d "RootDir=$root" `
    -o $msi
if ($LASTEXITCODE -ne 0) { throw "wix build failed with $LASTEXITCODE" }

Write-Output "wrote $msi"
