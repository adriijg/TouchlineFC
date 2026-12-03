param(
    [string]$LeScriptsDir = $env:FC25_LE_SCRIPTS_DIR,
    [string]$BridgeDir = (Join-Path ([Environment]::GetFolderPath('MyDocuments')) "TouchlineFC\bridge")
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($LeScriptsDir)) {
    $candidates = @(
        "C:\FC 25 Live Editor\lua\scripts",
        "C:\Program Files\FC 25 Live Editor\lua\scripts",
        "D:\Programas\FC 25 LE v25.4.1\lua\scripts"
    )
    foreach ($c in $candidates) {
        if (Test-Path $c) {
            $LeScriptsDir = $c
            break
        }
    }
}

if ([string]::IsNullOrWhiteSpace($LeScriptsDir) -or -not (Test-Path $LeScriptsDir)) {
    throw "No se encontró la carpeta lua\scripts de EA FC 25 Live Editor. Pásala con -LeScriptsDir 'C:\ruta\a\Live Editor\lua\scripts' o define la variable FC25_LE_SCRIPTS_DIR."
}

$RepoRoot = Split-Path -Parent $PSScriptRoot
$ProbesSrc = Join-Path $RepoRoot "bridge-lua\probes"
$TestSetupSrc = Join-Path $RepoRoot "bridge-lua\schemas\match_setup.test.json"
$ProbesOutDir = Join-Path $BridgeDir "probes"
$SetupDest = Join-Path $BridgeDir "match_setup.json"

New-Item -ItemType Directory -Force -Path $ProbesOutDir | Out-Null
Write-Host "Directorio bridge listo: $ProbesOutDir"

$luaFiles = Get-ChildItem -Path $ProbesSrc -Filter "touchline_*.lua"
foreach ($file in $luaFiles) {
    $dest = Join-Path $LeScriptsDir $file.Name
    Copy-Item -Path $file.FullName -Destination $dest -Force
    Write-Host "Copiado: $($file.Name) -> $dest"
}

if (-not (Test-Path $SetupDest)) {
    Copy-Item -Path $TestSetupSrc -Destination $SetupDest
    Write-Host "Creado match_setup.json de prueba en: $SetupDest"
} else {
    Write-Host "match_setup.json ya existe (no sobrescrito): $SetupDest"
}
