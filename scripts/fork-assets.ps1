# Prepares the fork's assets next to the shell and, with -Package, a portable
# build in dist\StremioFork (and dist\StremioFork-portable.zip).
#
#   web\              the stremio-web fork build (pnpm run build in stremio-web)
#   shaders\anime4k\  the official Anime4K GLSL shaders (MIT, bloc97/Anime4K v4.0.1)
#
# Usage: .\scripts\fork-assets.ps1 [-WebBuild ..\stremio-web\build] [-Package]
param(
    [string]$WebBuild = (Join-Path $PSScriptRoot "..\..\stremio-web\build"),
    [switch]$Package
)
$ErrorActionPreference = "Stop"
$root = Resolve-Path (Join-Path $PSScriptRoot "..")

# Web UI
if (-not (Test-Path (Join-Path $WebBuild "index.html"))) {
    throw "No Web UI build in $WebBuild (run 'pnpm run build' in stremio-web)"
}
$web = Join-Path $root "web"
if (Test-Path $web) { Remove-Item -Recurse -Force $web }
Copy-Item -Recurse $WebBuild $web
Get-ChildItem $web -Recurse -Filter *.map | Remove-Item -Force

# Anime4K shaders
$shaders = Join-Path $root "shaders\anime4k"
if (-not (Test-Path (Join-Path $shaders "Anime4K_Clamp_Highlights.glsl"))) {
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("anime4k-" + [guid]::NewGuid())
    New-Item -ItemType Directory -Force $tmp | Out-Null
    $zip = Join-Path $tmp "Anime4K_v4.0.zip"
    Invoke-WebRequest "https://github.com/bloc97/Anime4K/releases/download/v4.0.1/Anime4K_v4.0.zip" -OutFile $zip
    Expand-Archive $zip (Join-Path $tmp "x")
    New-Item -ItemType Directory -Force $shaders | Out-Null
    Get-ChildItem (Join-Path $tmp "x") -Recurse -Filter "Anime4K_*.glsl" | Copy-Item -Destination $shaders
    Remove-Item -Recurse -Force $tmp
}
Write-Host "web: $web"
Write-Host "shaders: $shaders ($((Get-ChildItem $shaders -Filter *.glsl).Count) files)"

if ($Package) {
    $exe = Join-Path $root "target\release\stremio-shell-ng.exe"
    if (-not (Test-Path $exe)) { throw "Build first: cargo build --release" }
    $dist = Join-Path $root "dist\StremioFork"
    if (Test-Path $dist) { Remove-Item -Recurse -Force $dist }
    New-Item -ItemType Directory -Force $dist | Out-Null
    Copy-Item $exe, (Join-Path $root "libmpv-2.dll"), (Join-Path $root "server.js"), (Join-Path $root "server-tuning.js") $dist
    Copy-Item (Join-Path $root "bin\*") $dist
    Copy-Item -Recurse $web (Join-Path $dist "web")
    Copy-Item -Recurse (Join-Path $root "shaders") (Join-Path $dist "shaders")
    $zipOut = Join-Path $root "dist\StremioFork-portable.zip"
    if (Test-Path $zipOut) { Remove-Item -Force $zipOut }
    Compress-Archive -Path $dist -DestinationPath $zipOut
    Write-Host "portable: $zipOut"
}
