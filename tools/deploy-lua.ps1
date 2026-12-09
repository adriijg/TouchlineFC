param(
    [string]$LeScriptsDir = $env:FC25_LE_SCRIPTS_DIR,
    [string]$BridgeDir = (Join-Path ([Environment]::GetFolderPath('MyDocuments')) "TouchlineFC\bridge")
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($LeScriptsDir)) {
    $candidates = @(
        "F:\Programas\FC 25 LE v25.4.1\lua\scripts",
        "D:\Programas\FC 25 LE v25.4.1\lua\scripts",
        "C:\FC 25 Live Editor\lua\scripts",
        "C:\Program Files\FC 25 Live Editor\lua\scripts"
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
$BridgeLuaDir = Join-Path $RepoRoot "bridge-lua"
$ProbesSrc = Join-Path $BridgeLuaDir "probes"
$TestSetupSrc = Join-Path $BridgeLuaDir "schemas\match_setup.test.json"
$ProbesOutDir = Join-Path $BridgeDir "probes"
$SetupDest = Join-Path $BridgeDir "match_setup.json"

$LeLuaRoot = Split-Path -Parent $LeScriptsDir
$LeAutorunDir = Join-Path $LeLuaRoot "autorun"

New-Item -ItemType Directory -Force -Path $ProbesOutDir | Out-Null
New-Item -ItemType Directory -Force -Path $LeAutorunDir | Out-Null
Write-Host "Directorio bridge listo: $ProbesOutDir"

# 1. Scripts principales (touchline_bridge.lua + autorun)
$mainBridgeSrc = Join-Path $BridgeLuaDir "touchline_bridge.lua"
$mainBridgeDest = Join-Path $LeScriptsDir "touchline_bridge.lua"
Copy-Item -Path $mainBridgeSrc -Destination $mainBridgeDest -Force
Write-Host "Copiado: touchline_bridge.lua -> $mainBridgeDest"

$autorunSrc = Join-Path $BridgeLuaDir "touchline_autorun.lua"
$autorunDest = Join-Path $LeAutorunDir "touchline_autorun.lua"
Copy-Item -Path $autorunSrc -Destination $autorunDest -Force
Write-Host "Copiado: touchline_autorun.lua -> $autorunDest"

$leDataAutorun = "C:\FC 25 Live Editor\lua\autorun"
if (Test-Path "C:\FC 25 Live Editor") {
    New-Item -ItemType Directory -Force -Path $leDataAutorun | Out-Null
    $leDataAutorunDest = Join-Path $leDataAutorun "touchline_autorun.lua"
    Copy-Item -Path $autorunSrc -Destination $leDataAutorunDest -Force
    Write-Host "Copiado: touchline_autorun.lua -> $leDataAutorunDest"
}

$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText((Join-Path $BridgeDir "bridge_script_path.txt"), $mainBridgeDest, $utf8NoBom)

# 2. Scripts de sonda / utilidades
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
