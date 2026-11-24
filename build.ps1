# Сборка релиза BLOKIROVKA.
#   .\build.ps1              — собрать target\release\blokirovka.exe
#   .\build.ps1 -Check       — собрать и прогнать самодиагностику (--check)
#   .\build.ps1 -Dist        — дополнительно сложить exe + docs в .\dist
param(
    [switch]$Check,
    [switch]$Dist
)

$ErrorActionPreference = "Stop"
Set-Location -Path $PSScriptRoot

Write-Host "== cargo build --release" -ForegroundColor Cyan
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "сборка не удалась" }

$exe = Join-Path $PSScriptRoot "target\release\blokirovka.exe"
if (-not (Test-Path $exe)) { throw "не найден $exe" }

$size = [math]::Round((Get-Item $exe).Length / 1MB, 2)
Write-Host "== готово: $exe ($size МБ)" -ForegroundColor Green

if ($Check) {
    Write-Host "== самодиагностика (--check)" -ForegroundColor Cyan
    & $exe --check
    if ($LASTEXITCODE -ne 0) { Write-Warning "самодиагностика вернула код $LASTEXITCODE" }
}

if ($Dist) {
    $dist = Join-Path $PSScriptRoot "dist"
    New-Item -ItemType Directory -Force -Path $dist | Out-Null
    Copy-Item $exe $dist -Force
    # Встроенный обход DPI грузит WinDivert.dll и драйвер из каталога exe.
    foreach ($name in @("WinDivert.dll", "WinDivert64.sys")) {
        $src = Join-Path $PSScriptRoot "vendor\windivert\x64\$name"
        if (Test-Path $src) {
            Copy-Item $src $dist -Force
        } else {
            Write-Warning "нет $src — обход DPI не запустится"
        }
    }
    Copy-Item (Join-Path $PSScriptRoot "README.md") $dist -Force
    Copy-Item (Join-Path $PSScriptRoot "docs") $dist -Recurse -Force
    Write-Host "== dist: $dist" -ForegroundColor Green
}
