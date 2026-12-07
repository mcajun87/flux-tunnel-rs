# Fetches the clash-rs engine used by FluxTunnel (Windows x86_64).
# Usage: powershell -ExecutionPolicy Bypass -File scripts/fetch-engine.ps1
$ErrorActionPreference = "Stop"
$version = "v0.11.0"
$root = Split-Path -Parent $PSScriptRoot
$target = Join-Path $root "crates\flux-app\resources\engine"
New-Item -ItemType Directory -Force -Path $target | Out-Null
$url = "https://github.com/Watfaq/clash-rs/releases/download/$version/clash-rs-x86_64-pc-windows-msvc.exe"
Write-Host "Downloading $url"
Invoke-WebRequest -Uri $url -OutFile (Join-Path $target "clash-rs.exe")
Write-Host "Engine written to $target\clash-rs.exe"
