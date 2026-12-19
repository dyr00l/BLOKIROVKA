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

Write-Host "== сборка Xray для XHTTP" -ForegroundColor Cyan
$previousCgo = $env:CGO_ENABLED
$previousGoBin = $env:GOBIN
try {
    $env:CGO_ENABLED = "0"
    $env:GOBIN = Join-Path $PSScriptRoot "target\xray"
    go install -trimpath '-ldflags=-s -w' github.com/xtls/xray-core/main@v1.260327.0
    if ($LASTEXITCODE -ne 0) { throw "сборка Xray не удалась" }
    Copy-Item -LiteralPath (Join-Path $env:GOBIN "main.exe") -Destination "target\release\xray.exe" -Force
    $moduleCache = go env GOMODCACHE
    Copy-Item -LiteralPath (Join-Path $moduleCache "github.com\xtls\xray-core@v1.260327.0\LICENSE") -Destination "target\release\Xray-LICENSE.txt" -Force
} finally {
    $env:CGO_ENABLED = $previousCgo
    $env:GOBIN = $previousGoBin
}

Write-Host "== сборка установщика (blokirovka-setup)" -ForegroundColor Cyan
cargo build --release --bin blokirovka-setup --features installer
if ($LASTEXITCODE -ne 0) { throw "сборка установщика не удалась" }
$setupSrc = Join-Path $PSScriptRoot "target\release\blokirovka-setup.exe"
$setupSize = [math]::Round((Get-Item $setupSrc).Length / 1MB, 2)
Write-Host "== установщик: $setupSrc ($setupSize МБ)" -ForegroundColor Green

if ($Check) {
    Write-Host "== самодиагностика (--check)" -ForegroundColor Cyan
    & $exe --check
    if ($LASTEXITCODE -ne 0) { Write-Warning "самодиагностика вернула код $LASTEXITCODE" }
}

if ($Dist) {
    $distDir = Join-Path $PSScriptRoot "dist"
    New-Item -ItemType Directory -Force -Path $distDir | Out-Null
    Copy-Item $exe $distDir -Force
    Copy-Item $setupSrc (Join-Path $distDir "BLOKIROVKA-Setup.exe") -Force
    # Встроенный обход DPI грузит WinDivert.dll и драйвер из каталога exe.
    foreach ($name in @("WinDivert.dll", "WinDivert64.sys")) {
        $src = Join-Path $PSScriptRoot "vendor\windivert\x64\$name"
        if (Test-Path $src) {
            Copy-Item $src $distDir -Force
        } else {
            Write-Warning "нет $src — обход DPI не запустится"
        }
    }
    Copy-Item (Join-Path $PSScriptRoot "README.md") $distDir -Force
    Copy-Item (Join-Path $PSScriptRoot "docs") $distDir -Recurse -Force

    # Собираем portable-архив BLOKIROVKA-Portable.zip (exe + WinDivert).
    $portableStage = Join-Path $distDir "portable_tmp"
    $portableZip = Join-Path $distDir "BLOKIROVKA-Portable.zip"
    Remove-Item -Recurse -Force $portableStage -ErrorAction SilentlyContinue
    Remove-Item -Force $portableZip -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force -Path $portableStage | Out-Null
    Copy-Item $exe (Join-Path $portableStage "BLOKIROVKA.exe") -Force
    Copy-Item "target\release\xray.exe","target\release\Xray-LICENSE.txt" $portableStage -Force
    foreach ($name in @("WinDivert.dll", "WinDivert64.sys")) {
        $src = Join-Path $PSScriptRoot "vendor\windivert\x64\$name"
        if (Test-Path $src) {
            Copy-Item $src $portableStage -Force
        }
    }
    Compress-Archive -Path (Join-Path $portableStage "*") -DestinationPath $portableZip -Force
    Remove-Item -Recurse -Force $portableStage -ErrorAction SilentlyContinue
    $zipSize = [math]::Round((Get-Item $portableZip).Length / 1MB, 2)
    Write-Host "== portable: $portableZip ($zipSize МБ)" -ForegroundColor Green
    Write-Host "== dist: $distDir" -ForegroundColor Green
}
