# Bouwt md-view.exe en target\installer\md-view.msi.
#
#   .\installer\build.ps1             # exe en msi
#   .\installer\build.ps1 -SkipCargo  # alleen de msi, de exe staat al in target\release
#
# Vereist: Rust (MSVC) en de .NET SDK. WiX wordt als dotnet-tool geïnstalleerd.

param([switch]$SkipCargo)

$ErrorActionPreference = "Stop"
$WixVersion = "5.0.2"
$root = Split-Path $PSScriptRoot -Parent
$out = Join-Path $root "target\installer"
$bin = Join-Path $root "target\release"
$msi = Join-Path $out "md-view.msi"
New-Item -ItemType Directory -Force $out | Out-Null

function Invoke-Checked {
    param([string]$Exe, [string[]]$Arguments)
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Exe $($Arguments -join ' ') faalde (exitcode $LASTEXITCODE)" }
}

$version = (Select-String -Path (Join-Path $root "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
Write-Host "md-view $version"

$env:PATH += ";$env:USERPROFILE\.dotnet\tools"
if (-not (Get-Command wix -ErrorAction SilentlyContinue)) {
    Invoke-Checked dotnet @("tool", "install", "--global", "wix", "--version", $WixVersion)
}

if (-not $SkipCargo) {
    Invoke-Checked cargo @("build", "--release", "--manifest-path", (Join-Path $root "Cargo.toml"))
}
Invoke-Checked wix @("build", "-arch", "x64",
    "-d", "Version=$version", "-d", "BinDir=$bin", "-d", "RootDir=$root",
    "-o", $msi, (Join-Path $PSScriptRoot "md-view.wxs"))
Write-Host "Gemaakt: $msi"
