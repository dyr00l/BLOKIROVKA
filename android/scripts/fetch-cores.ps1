$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
$LibsDir = Join-Path $Root "engine\vpn\libs"
$JniDir = Join-Path $Root "engine\vpn\src\main\jniLibs"
$TmpDir = Join-Path $env:TEMP "blokirovka-android-cores"

New-Item -ItemType Directory -Force -Path $LibsDir | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $JniDir "arm64-v8a") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $JniDir "x86_64") | Out-Null
New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null

[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

# XHTTP для телефонов ARM64. Модули проверяются стандартной базой контрольных сумм Go.
$xrayPath = Join-Path $JniDir "arm64-v8a\libxray.so"
if (-not (Test-Path -LiteralPath $xrayPath)) {
    $oldGoOS = $env:GOOS
    $oldGoArch = $env:GOARCH
    $oldCgo = $env:CGO_ENABLED
    try {
        $env:GOOS = "android"
        $env:GOARCH = "arm64"
        $env:CGO_ENABLED = "0"
        go install -trimpath -ldflags="-s -w" github.com/xtls/xray-core/main@v1.260327.0
        if ($LASTEXITCODE) { throw "Не удалось собрать Xray для Android" }
        $goRoot = (go env GOPATH).Split([IO.Path]::PathSeparator)[0]
        Copy-Item -LiteralPath (Join-Path $goRoot "bin\android_arm64\main") -Destination $xrayPath
    } finally {
        $env:GOOS = $oldGoOS
        $env:GOARCH = $oldGoArch
        $env:CGO_ENABLED = $oldCgo
    }
}

$HevUrl = "https://github.com/heiher/hev-socks5-tunnel/releases/download/2.21.0/hev-socks5-tunnel.aar"
$HevDst = Join-Path $LibsDir "hev-socks5-tunnel.aar"
if (-not (Test-Path $HevDst) -or (Get-Item $HevDst).Length -lt 50000) {
    Write-Host "== Скачиваю hev-socks5-tunnel.aar 2.21.0..."
    Invoke-WebRequest -Uri $HevUrl -OutFile $HevDst -UseBasicParsing
}

function Fetch-SingBox($Url, $Abi) {
    $Dst = Join-Path $JniDir "$Abi\libsingbox.so"
    if ((Test-Path $Dst) -and (Get-Item $Dst).Length -gt 10MB) {
        Write-Host "== libsingbox.so ($Abi) уже скачан"
        return
    }
    $Archive = Join-Path $TmpDir "sing-box-$Abi.tar.gz"
    $Extract = Join-Path $TmpDir "extract-$Abi"
    if (Test-Path $Extract) { Remove-Item $Extract -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $Extract | Out-Null

    Write-Host "== Скачиваю sing-box 1.14.9 ($Abi)..."
    Invoke-WebRequest -Uri $Url -OutFile $Archive -UseBasicParsing
    tar -xzf $Archive -C $Extract
    if ($LASTEXITCODE -ne 0) { throw "Не удалось распаковать $Archive" }

    $Bin = Get-ChildItem -Path $Extract -Recurse -Filter "sing-box" | Select-Object -First 1
    if (-not $Bin) { throw "Бинарник sing-box не найден в $Archive" }
    Copy-Item -Path $Bin.FullName -Destination $Dst -Force
    Write-Host "== Установлен $Dst ($([math]::Round((Get-Item $Dst).Length / 1MB, 2)) МБ)"
}

Fetch-SingBox "https://github.com/SagerNet/sing-box/releases/download/v1.14.9/sing-box-1.14.9-android-arm64.tar.gz" "arm64-v8a"
Fetch-SingBox "https://github.com/SagerNet/sing-box/releases/download/v1.14.9/sing-box-1.14.9-android-amd64.tar.gz" "x86_64"

function Fetch-ByeDpi($Url, $Abi) {
    $Dst = Join-Path $JniDir "$Abi\libciadpi.so"
    if ((Test-Path $Dst) -and (Get-Item $Dst).Length -gt 50KB) {
        Write-Host "== libciadpi.so ($Abi) уже скачан"
        return
    }
    $Archive = Join-Path $TmpDir "byedpi-$Abi.tar.gz"
    $Extract = Join-Path $TmpDir "extract-byedpi-$Abi"
    if (Test-Path $Extract) { Remove-Item $Extract -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $Extract | Out-Null

    Write-Host "== Скачиваю ByeDPI 0.17.3 ($Abi)..."
    Invoke-WebRequest -Uri $Url -OutFile $Archive -UseBasicParsing
    tar -xzf $Archive -C $Extract
    if ($LASTEXITCODE -ne 0) { throw "Не удалось распаковать $Archive" }

    $Bin = Get-ChildItem -Path $Extract -Recurse -Filter "ciadpi*" | Select-Object -First 1
    if (-not $Bin) { throw "Бинарник ciadpi не найден в $Archive" }
    Copy-Item -Path $Bin.FullName -Destination $Dst -Force
    Write-Host "== Установлен $Dst ($([math]::Round((Get-Item $Dst).Length / 1KB, 1)) КБ)"
}

Fetch-ByeDpi "https://github.com/hufrea/byedpi/releases/download/v0.17.3/byedpi-17.3-aarch64.tar.gz" "arm64-v8a"
Fetch-ByeDpi "https://github.com/hufrea/byedpi/releases/download/v0.17.3/byedpi-17.3-x86_64.tar.gz" "x86_64"

Write-Host "== Проверка hev-socks5-tunnel.aar..."
$HevZip = Join-Path $TmpDir "hev-inspect"
if (Test-Path $HevZip) { Remove-Item $HevZip -Recurse -Force }
New-Item -ItemType Directory -Force -Path $HevZip | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::ExtractToDirectory($HevDst, $HevZip)

$ClassesJar = Join-Path $HevZip "classes.jar"
$SoFiles = Get-ChildItem -Path (Join-Path $HevZip "jni") -Recurse -Filter "*.so" -ErrorAction SilentlyContinue
if (-not (Test-Path $ClassesJar)) { throw "В hev-socks5-tunnel.aar отсутствует classes.jar" }
if (-not $SoFiles -or $SoFiles.Count -eq 0) { throw "В hev-socks5-tunnel.aar отсутствуют .so библиотеки" }
Write-Host "== Найденные .so в AAR: $($SoFiles.FullName -join ', ')"

Write-Host "== Сигнатуры hev.htproxy.TProxyService:"
$Javap = "C:\Program Files\Android\Android Studio\jbr\bin\javap.exe"
if (-not (Test-Path $Javap)) { $Javap = "javap" }
& $Javap -cp $ClassesJar hev.htproxy.TProxyService

foreach ($abi in @("arm64-v8a", "x86_64")) {
    $so = Join-Path $JniDir "$abi\libsingbox.so"
    if ((Get-Item $so).Length -le 10MB) {
        throw "libsingbox.so для $abi меньше 10 МБ"
    }
    $dpi = Join-Path $JniDir "$abi\libciadpi.so"
    if (-not (Test-Path $dpi) -or (Get-Item $dpi).Length -le 50KB) {
        throw "libciadpi.so для $abi отсутствует или меньше 50 КБ"
    }
}
Write-Host "== Все ядра готовы."
