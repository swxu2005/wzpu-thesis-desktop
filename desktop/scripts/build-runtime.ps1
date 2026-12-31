param(
    [switch]$SkipMvn
)

$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$DesktopDir = Split-Path -Parent $ScriptDir
$RootDir = Split-Path -Parent $DesktopDir

if (-not $SkipMvn) {
    Write-Host "[1/4] Building desktop/exporter..."
    & mvn -f (Join-Path $RootDir "pom.xml") -pl desktop/exporter -am package
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} else {
    Write-Host "[1/4] Skipping Maven build (-SkipMvn)..."
}

$ExporterJar = Join-Path $DesktopDir "exporter\target\thesis-exporter.jar"
$ResourcesDir = Join-Path $DesktopDir "resources"
$ConfigPath = Join-Path $ResourcesDir "config\app.json"
$RuntimeDir = Join-Path $ResourcesDir "runtime"
$TemplatesDir = Join-Path $ResourcesDir "templates"
$JreDir = Join-Path $RuntimeDir "jre"

if (-not (Test-Path $ExporterJar)) { throw "Missing $ExporterJar" }
if (-not (Test-Path $ConfigPath)) { throw "Missing $ConfigPath" }

$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)
$AppConfig = [System.IO.File]::ReadAllText($ConfigPath, $Utf8NoBom) | ConvertFrom-Json
$DefaultTemplate = $AppConfig.templates | Where-Object { $_.id -eq $AppConfig.defaultTemplateId } | Select-Object -First 1
if (-not $DefaultTemplate) { throw "Cannot find defaultTemplateId in app.json" }

$TemplateFileName = Split-Path -Leaf $DefaultTemplate.path
$TemplateSrc = Join-Path (Join-Path $RootDir "refs") $TemplateFileName
if (-not (Test-Path $TemplateSrc)) { throw "Missing baseline template: $TemplateSrc" }

Write-Host "[2/4] Copying template and exporter JAR into desktop/resources/..."
New-Item -ItemType Directory -Force -Path $TemplatesDir, $RuntimeDir | Out-Null
Copy-Item -Force $TemplateSrc (Join-Path $TemplatesDir $TemplateFileName)
Copy-Item -Force $ExporterJar (Join-Path $RuntimeDir "thesis-exporter.jar")

Write-Host "[3/4] Detecting JDK modules with jdeps..."
$JdepsOutput = & jdeps --ignore-missing-deps --multi-release 21 --print-module-deps $ExporterJar
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$Modules = ($JdepsOutput | Where-Object { $_ -and $_.Trim() } | Select-Object -Last 1).Trim()
if (-not $Modules) { throw "jdeps returned empty module list" }
$Modules = "$Modules,jdk.charsets"
Write-Host "Resolved modules: $Modules"

Write-Host "[4/4] Building trimmed JRE with jlink..."
if (Test-Path $JreDir) {
    Get-ChildItem -Path $JreDir -Recurse -File | ForEach-Object { $_.IsReadOnly = $false }
    Remove-Item -Recurse -Force $JreDir
}
& jlink `
    --add-modules $Modules `
    --strip-debug `
    --no-man-pages `
    --no-header-files `
    --compress=zip-6 `
    --output $JreDir
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Get-ChildItem -Path $JreDir -Recurse -File | ForEach-Object { $_.IsReadOnly = $false }

Write-Host "Done. Trimmed runtime ready at $RuntimeDir"
