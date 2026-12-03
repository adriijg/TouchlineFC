param(
    [Parameter(Mandatory = $true)][string]$A,
    [Parameter(Mandatory = $true)][string]$B
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $A)) { throw "No existe el snapshot A: $A" }
if (-not (Test-Path $B)) { throw "No existe el snapshot B: $B" }

$snapA = Get-Content -Path $A -Raw -Encoding UTF8 | ConvertFrom-Json
$snapB = Get-Content -Path $B -Raw -Encoding UTF8 | ConvertFrom-Json

$tablesA = $snapA.tables
$tablesB = $snapB.tables

$namesA = @($tablesA.PSObject.Properties.Name)
$namesB = @($tablesB.PSObject.Properties.Name)
$allNames = ($namesA + $namesB) | Sort-Object -Unique

$changes = 0
foreach ($name in $allNames) {
    $ta = if ($namesA -contains $name) { $tablesA.$name } else { $null }
    $tb = if ($namesB -contains $name) { $tablesB.$name } else { $null }

    $skipA = ($null -ne $ta) -and ($ta.PSObject.Properties.Name -contains "skipped") -and ($ta.skipped -eq $true)
    $skipB = ($null -ne $tb) -and ($tb.PSObject.Properties.Name -contains "skipped") -and ($tb.skipped -eq $true)
    if ($skipA -or $skipB) {
        continue
    }

    if ($null -eq $ta) {
        $changes++
        $hashStr = if ($tb.PSObject.Properties.Name -contains "hash") { ", hash=$($tb.hash)" } else { "" }
        Write-Host "[+] Tabla nueva en B: $name (filas=$($tb.row_count)$hashStr)"
        continue
    }
    if ($null -eq $tb) {
        $changes++
        $hashStr = if ($ta.PSObject.Properties.Name -contains "hash") { ", hash=$($ta.hash)" } else { "" }
        Write-Host "[-] Tabla eliminada en B: $name (filas=$($ta.row_count)$hashStr)"
        continue
    }

    $hasRowsA = ($ta.PSObject.Properties.Name -contains "rows") -and ($null -ne $ta.rows)
    $hasRowsB = ($tb.PSObject.Properties.Name -contains "rows") -and ($null -ne $tb.rows)

    $countDiff = ($ta.row_count -ne $tb.row_count)
    $hasHashA = ($ta.PSObject.Properties.Name -contains "hash")
    $hasHashB = ($tb.PSObject.Properties.Name -contains "hash")
    $hashDiff = ($hasHashA -or $hasHashB) -and ($ta.hash -ne $tb.hash)

    $rowsA = @()
    $rowsB = @()
    $rowsDiff = $false
    if ($hasRowsA -and $hasRowsB) {
        $rowsA = @($ta.rows | ForEach-Object { $_ | ConvertTo-Json -Compress -Depth 5 })
        $rowsB = @($tb.rows | ForEach-Object { $_ | ConvertTo-Json -Compress -Depth 5 })
        if ($rowsA.Count -ne $rowsB.Count) {
            $rowsDiff = $true
        } else {
            for ($i = 0; $i -lt $rowsA.Count; $i++) {
                if ($rowsA[$i] -ne $rowsB[$i]) {
                    $rowsDiff = $true
                    break
                }
            }
        }
    }

    if ($countDiff -or $hashDiff -or $rowsDiff) {
        $changes++
        $hashInfo = if ($hasHashA -or $hasHashB) { " | hash: $($ta.hash) -> $($tb.hash)" } else { "" }
        Write-Host "[*] Cambio en tabla: $name | filas: $($ta.row_count) -> $($tb.row_count)$hashInfo"

        if ($hasRowsA -and $hasRowsB) {
            $maxLen = [Math]::Max($rowsA.Count, $rowsB.Count)
            for ($i = 0; $i -lt $maxLen; $i++) {
                $ra = if ($i -lt $rowsA.Count) { $rowsA[$i] } else { "<ausente>" }
                $rb = if ($i -lt $rowsB.Count) { $rowsB[$i] } else { "<ausente>" }
                if ($ra -ne $rb) {
                    Write-Host "    fila[$i]:"
                    Write-Host "      A: $ra"
                    Write-Host "      B: $rb"
                }
            }
        } elseif ($ta.error -or $tb.error) {
            Write-Host "    error A=$($ta.error) | error B=$($tb.error)"
        } else {
            Write-Host "    (tabla sin volcado de filas completo)"
        }
    }
}

if ($changes -eq 0) {
    Write-Host "Sin diferencias entre $A y $B."
} else {
    Write-Host "`nTotal de tablas con cambios: $changes"
}
