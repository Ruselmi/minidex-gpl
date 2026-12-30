param(
    [string]$Tag = "android-15.0.0_r36",
    [switch]$SkipJdkDownload
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $RepoRoot

$DroiduinRoot = if ($env:DROIDUIN_ROOT) { $env:DROIDUIN_ROOT } else { Join-Path $env:LOCALAPPDATA "Droiduin" }
$JdkBase = Join-Path $DroiduinRoot "jdk25"
$OutDir = Join-Path $RepoRoot "target\framework"
$AospDir = Join-Path $RepoRoot "target\aosp"
$SysFwDir = Join-Path $DroiduinRoot "system\framework"

function Find-JdkHome {
    param([string]$Candidate)
    if (-not $Candidate -or -not (Test-Path $Candidate)) { return $null }
    if (Test-Path (Join-Path $Candidate "bin\javac.exe")) { return $Candidate }
    $nested = Get-ChildItem $Candidate -Directory -ErrorAction SilentlyContinue |
        Where-Object { Test-Path (Join-Path $_.FullName "bin\javac.exe") } |
        Select-Object -First 1
    if ($nested) { return $nested.FullName }
    return $null
}

function Get-JdkMajor {
    param([string]$HomeDir)
    $rel = Join-Path $HomeDir "release"
    if (-not (Test-Path $rel)) { return 0 }
    $line = Get-Content $rel | Where-Object { $_ -like "JAVA_VERSION=*" } | Select-Object -First 1
    if (-not $line) { return 0 }
    $ver = ($line -replace '^JAVA_VERSION=', '').Trim('"')
    $major = ($ver -split '[\.\-\+]')[0]
    $n = 0
    if ([int]::TryParse($major, [ref]$n)) { return $n }
    return 0
}

$JdkHome = $null
foreach ($cand in @($env:DROIDUIN_JAVA_HOME, $JdkBase, $env:JAVA_HOME)) {
    $found = Find-JdkHome $cand
    if ($found -and (Get-JdkMajor $found) -ge 21) {
        $JdkHome = $found
        break
    }
}

if (-not $JdkHome) {
    if ($SkipJdkDownload) {
        throw "JDK >= 21 not found and -SkipJdkDownload set."
    }
    New-Item -ItemType Directory -Force -Path $JdkBase | Out-Null
    $zipPath = Join-Path $DroiduinRoot "jdk25.zip"
    $jdkUrl = "https://api.adoptium.net/v3/binary/latest/25/ga/windows/x64/jdk/hotspot/normal/eclipse"
    Write-Host "[fw] Downloading Adoptium Temurin 25 JDK portable -> $zipPath"
    curl.exe -sSL --retry 3 -o $zipPath $jdkUrl
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path $zipPath)) {
        throw "Failed to download JDK 25 from $jdkUrl"
    }
    Write-Host "[fw] Extracting JDK 25 -> $JdkBase"
    & "$env:SystemRoot\System32\tar.exe" -xf $zipPath -C $JdkBase
    if ($LASTEXITCODE -ne 0) {
        throw "Failed to extract $zipPath"
    }
    Remove-Item $zipPath -Force -ErrorAction SilentlyContinue
    $JdkHome = Find-JdkHome $JdkBase
    if (-not $JdkHome) {
        throw "javac.exe not found inside extracted $JdkBase"
    }
}

$Major = Get-JdkMajor $JdkHome
Write-Host "[fw] Using JDK $Major at $JdkHome"
$Javac = Join-Path $JdkHome "bin\javac.exe"
$Jar = Join-Path $JdkHome "bin\jar.exe"

$Apis = @(
    @("platform/frameworks/base", "core/api/current.txt"),
    @("platform/frameworks/base", "location/api/current.txt"),
    @("platform/frameworks/base", "nfc/api/current.txt"),
    @("platform/libcore", "api/current.txt"),
    @("platform/external/icu", "android_icu4j/api/public/current.txt"),
    @("platform/external/conscrypt", "api/public/current.txt"),
    @("platform/packages/modules/IPsec", "api/current.txt"),
    @("platform/packages/modules/AdServices", "adservices/framework/api/current.txt"),
    @("platform/packages/modules/AdServices", "sdksandbox/framework/api/current.txt"),
    @("platform/packages/modules/AppSearch", "framework/api/current.txt"),
    @("platform/packages/modules/Bluetooth", "framework/api/current.txt"),
    @("platform/packages/modules/ConfigInfrastructure", "framework/api/current.txt"),
    @("platform/packages/modules/Connectivity", "framework/api/current.txt"),
    @("platform/packages/modules/Connectivity", "framework-t/api/current.txt"),
    @("platform/packages/modules/Connectivity", "Tethering/common/TetheringLib/api/current.txt"),
    @("platform/packages/modules/DeviceLock", "framework/api/current.txt"),
    @("platform/packages/modules/HealthFitness", "framework/api/current.txt"),
    @("platform/packages/modules/Media", "apex/framework/api/current.txt"),
    @("platform/packages/modules/OnDevicePersonalization", "framework/api/current.txt"),
    @("platform/packages/modules/Permission", "framework-s/api/current.txt"),
    @("platform/packages/modules/Profiling", "framework/api/current.txt"),
    @("platform/packages/modules/SdkExtensions", "java/android/os/ext/api/current.txt"),
    @("platform/packages/modules/StatsD", "framework/api/current.txt"),
    @("platform/packages/modules/Wifi", "framework/api/current.txt"),
    @("platform/packages/providers/MediaProvider", "apex/framework/api/current.txt"),
    @("platform/packages/providers/MediaProvider", "pdf/framework/api/current.txt"),
    @("platform/packages/providers/MediaProvider", "pdf/framework-v/api/current.txt"),
    @("platform/packages/providers/MediaProvider", "photopicker/framework/api/current.txt"),
    @("platform/prebuilts/sdk", "35/public/api/framework-graphics.txt")
)

$ApiFiles = New-Object System.Collections.Generic.List[string]
foreach ($item in $Apis) {
    $proj = $item[0]
    $entry = $item[1]
    $dest = Join-Path $AospDir ($proj + "/" + $entry).Replace("/", "\")
    $ApiFiles.Add($dest)
    if ((Test-Path $dest) -and ((Get-Item $dest).Length -gt 0)) {
        continue
    }
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $dest) | Out-Null
    $url = "https://android.googlesource.com/$proj/+/refs/tags/$Tag/$entry`?format=TEXT"
    $b64Path = "$dest.b64"
    Write-Host "[fw] Fetching $proj/$entry"
    curl.exe -sSfL --retry 5 -o $b64Path $url
    if ($LASTEXITCODE -ne 0) {
        throw "Failed to fetch $url"
    }
    $b64 = [System.IO.File]::ReadAllText($b64Path) -replace '\s+', ''
    $raw = [System.Convert]::FromBase64String($b64)
    [System.IO.File]::WriteAllBytes($dest, $raw)
    Remove-Item $b64Path -Force
}

$Apigen = if (Test-Path "D:\cargo\target\release\apigen.exe") {
    "D:\cargo\target\release\apigen.exe"
} else {
    Join-Path $RepoRoot "target\release\apigen.exe"
}
if (-not (Test-Path $Apigen)) {
    throw "apigen.exe not found at $Apigen. Run: cargo build --release -p apigen"
}

Write-Host "[fw] Generating stubs with $Apigen"
& $Apigen gen "framework/src" "framework/gen" @ApiFiles
if ($LASTEXITCODE -ne 0) {
    throw "apigen gen failed with exit code $LASTEXITCODE"
}

$ClassesDir = Join-Path $OutDir "classes"
$FwJar = Join-Path $OutDir "framework.jar"
if (Test-Path $ClassesDir) { Remove-Item -LiteralPath $ClassesDir -Recurse -Force }
if (Test-Path $FwJar) { Remove-Item -LiteralPath $FwJar -Force }
New-Item -ItemType Directory -Force -Path $ClassesDir | Out-Null

$SourcesFile = Join-Path $OutDir "sources.txt"
$JavaFiles = @(
    Get-ChildItem (Join-Path $RepoRoot "framework\src") -Filter "*.java" -Recurse -File
    Get-ChildItem (Join-Path $RepoRoot "framework\gen") -Filter "*.java" -Recurse -File
) | ForEach-Object { $_.FullName.Replace("\", "/") }

$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllLines($SourcesFile, $JavaFiles, $Utf8NoBom)
Write-Host "[fw] Compiling $($JavaFiles.Count) Java sources -> $ClassesDir"
$sw = [System.Diagnostics.Stopwatch]::StartNew()
& $Javac --release 21 -XDstringConcat=inline -encoding UTF-8 -implicit:none -Xmaxerrs 100000 -d $ClassesDir "@$SourcesFile"
if ($LASTEXITCODE -ne 0) {
    throw "javac framework compile failed with exit code $LASTEXITCODE"
}

$JdkHttpFiles = Get-ChildItem (Join-Path $RepoRoot "framework\jdk-http\src") -Filter "*.java" -Recurse -File |
    ForEach-Object { $_.FullName }
if ($JdkHttpFiles.Count -gt 0) {
    Write-Host "[fw] Compiling $($JdkHttpFiles.Count) jdk-http source(s)"
    & $Javac -encoding UTF-8 -implicit:none --add-exports java.base/sun.net.www.protocol.http=ALL-UNNAMED -cp $ClassesDir -d $ClassesDir @JdkHttpFiles
    if ($LASTEXITCODE -ne 0) {
        throw "javac jdk-http compile failed with exit code $LASTEXITCODE"
    }
}

$MetaInfSrc = Join-Path $RepoRoot "framework\src\META-INF"
if (Test-Path $MetaInfSrc) {
    Copy-Item -Path $MetaInfSrc -Destination (Join-Path $ClassesDir "META-INF") -Recurse -Force
}

Write-Host "[fw] Packaging $FwJar"
& $Jar --create --file $FwJar -C $ClassesDir .
if ($LASTEXITCODE -ne 0) {
    throw "jar creation failed with exit code $LASTEXITCODE"
}

New-Item -ItemType Directory -Force -Path $SysFwDir | Out-Null
$InstalledFw = Join-Path $SysFwDir "framework.jar"
Copy-Item -Path $FwJar -Destination $InstalledFw -Force

$sw.Stop()
$Bytes = (Get-Item $FwJar).Length
Write-Host ("[fw] DONE: {0} ({1:N0} bytes, {2:N2} MB) in {3:N1}s" -f $FwJar, $Bytes, ($Bytes / 1MB), $sw.Elapsed.TotalSeconds)
Write-Host "[fw] Installed to $InstalledFw"
