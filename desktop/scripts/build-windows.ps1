param(
    [switch]$SkipRuntime
)

$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$DesktopDir = Split-Path -Parent $ScriptDir
$FrontendDir = Join-Path $DesktopDir "frontend"
$TauriDir = Join-Path $DesktopDir "src-tauri"
$ResourcesDir = Join-Path $DesktopDir "resources"

if (-not $SkipRuntime) {
    & (Join-Path $ScriptDir "build-runtime.ps1")
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

Write-Host "[build-windows] Building Tauri Windows executable & NSIS installer..."
Push-Location $TauriDir
try {
    & (Join-Path $FrontendDir "node_modules\.bin\tauri.cmd") build --bundles nsis
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} finally {
    Pop-Location
}

$ExePath = Join-Path $TauriDir "target\release\wzpu-thesis-desktop.exe"
if (-not (Test-Path $ExePath)) { throw "Missing built executable: $ExePath" }

$PortableRoot = Join-Path $TauriDir "target\release\bundle\portable"
$PortableAppDir = Join-Path $PortableRoot "WZPU-Thesis-Editor"
$PortableZip = Join-Path $PortableRoot "WZPU-Thesis-Editor-win-x64-portable.zip"

if (Test-Path $PortableRoot) { Remove-Item -Recurse -Force $PortableRoot }
New-Item -ItemType Directory -Force -Path $PortableAppDir | Out-Null

Copy-Item -Force $ExePath (Join-Path $PortableAppDir "WZPU-Thesis-Editor.exe")
Copy-Item -Recurse -Force (Join-Path $ResourcesDir "config") (Join-Path $PortableAppDir "config")
Copy-Item -Recurse -Force (Join-Path $ResourcesDir "templates") (Join-Path $PortableAppDir "templates")
Copy-Item -Recurse -Force (Join-Path $ResourcesDir "runtime") (Join-Path $PortableAppDir "runtime")

Compress-Archive -Path $PortableAppDir -DestinationPath $PortableZip -Force
Write-Host "[build-windows] Portable package created: $PortableZip"
