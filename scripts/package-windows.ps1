param(
    [string]$OutZip = ""
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $RepoRoot

$DroiduinRoot = if ($env:DROIDUIN_ROOT) { $env:DROIDUIN_ROOT } else { Join-Path $env:LOCALAPPDATA "Droiduin" }
$TargetRel = if ($env:CARGO_TARGET_DIR) { Join-Path $env:CARGO_TARGET_DIR "release" } else { Join-Path $RepoRoot "target\release" }
$DistDir = Join-Path $RepoRoot "target\dist"
$Stage = Join-Path $DistDir "droiduin-windows-x86_64"
if (-not $OutZip) {
    $OutZip = Join-Path $DistDir "droiduin-windows-x86_64.zip"
}

function Find-JdkHome {
    param([string]$Candidate)
    if (-not $Candidate -or -not (Test-Path $Candidate)) { return $null }
    if (Test-Path (Join-Path $Candidate "bin\jlink.exe")) { return $Candidate }
    $nested = Get-ChildItem $Candidate -Directory -ErrorAction SilentlyContinue |
        Where-Object { Test-Path (Join-Path $_.FullName "bin\jlink.exe") } |
        Select-Object -First 1
    if ($nested) { return $nested.FullName }
    return $null
}

$JdkHome = $null
foreach ($cand in @($env:DROIDUIN_JAVA_HOME, (Join-Path $DroiduinRoot "jdk25"), (Join-Path $DroiduinRoot "jdk21"), $env:JAVA_HOME)) {
    $found = Find-JdkHome $cand
    if ($found) { $JdkHome = $found; break }
}
if (-not $JdkHome) {
    throw "JDK with jlink.exe not found (checked DROIDUIN_JAVA_HOME, jdk25, jdk21, JAVA_HOME)."
}
$Jlink = Join-Path $JdkHome "bin\jlink.exe"

$ModulesFile = Join-Path $RepoRoot "packaging\jre-modules"
$Modules = (Get-Content $ModulesFile |
    ForEach-Object { $_.Trim() } |
    Where-Object { $_ -and -not $_.StartsWith("#") }) -join ","
if (-not $Modules) {
    throw "No modules found in $ModulesFile"
}

$FwJar = Join-Path $DroiduinRoot "system\framework\framework.jar"
if (-not (Test-Path $FwJar)) {
    $FwJar = Join-Path $RepoRoot "target\framework\framework.jar"
}
if (-not (Test-Path $FwJar)) {
    throw "framework.jar not found."
}
$FwRes = Join-Path (Split-Path -Parent $FwJar) "framework-res.apk"
if (-not (Test-Path $FwRes)) {
    $FwRes = Join-Path $DroiduinRoot "system\framework\framework-res.apk"
}
if (-not (Test-Path $FwRes)) {
    $FwRes = Join-Path $RepoRoot "target\framework\framework-res.apk"
}
if (-not (Test-Path $FwRes)) {
    throw "framework-res.apk not found."
}

if (Test-Path $Stage) { Remove-Item -LiteralPath $Stage -Recurse -Force }
if (Test-Path $OutZip) { Remove-Item -LiteralPath $OutZip -Force }
New-Item -ItemType Directory -Force -Path (Join-Path $Stage "bin"), (Join-Path $Stage "system\framework") | Out-Null

Write-Host "[pkg] Linking slim JRE with jlink ($Modules)"
& $Jlink `
    --add-modules $Modules `
    --strip-debug `
    --no-man-pages `
    --no-header-files `
    --compress=zip-6 `
    --output (Join-Path $Stage "jre")
if ($LASTEXITCODE -ne 0) {
    throw "jlink failed with exit code $LASTEXITCODE"
}

foreach ($exe in @("droiduin-win.exe", "droiduin-win32-host.exe", "apigen.exe")) {
    $src = Join-Path $TargetRel $exe
    if (-not (Test-Path $src)) {
        throw "Missing release binary: $src"
    }
    Copy-Item $src -Destination (Join-Path $Stage "bin\$exe") -Force
}
Copy-Item $FwJar -Destination (Join-Path $Stage "system\framework\framework.jar") -Force
Copy-Item $FwRes -Destination (Join-Path $Stage "system\framework\framework-res.apk") -Force
Set-Content -Path (Join-Path $Stage "packaged") -Value "windows-zip" -Encoding Ascii

$AssocScript = @'
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
$Cli = Join-Path $Root "bin\droiduin-win.exe"
$HostExe = Join-Path $Root "bin\droiduin-win32-host.exe"

# Per-user .apk association (no admin required)
New-Item -Path "HKCU:\Software\Classes\.apk" -Force | Set-ItemProperty -Name "(default)" -Value "Droiduin.APK"
New-Item -Path "HKCU:\Software\Classes\Droiduin.APK" -Force | Set-ItemProperty -Name "(default)" -Value "Android Application Package"
New-Item -Path "HKCU:\Software\Classes\Droiduin.APK\shell\open\command" -Force |
    Set-ItemProperty -Name "(default)" -Value "`"$Cli`" inspect `"%1`""

# Start Menu shortcut
$StartMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Droiduin Windows.lnk"
$ws = New-Object -ComObject WScript.Shell
$sc = $ws.CreateShortcut($StartMenu)
$sc.TargetPath = $HostExe
$sc.WorkingDirectory = $Root
$sc.Description = "Droiduin Windows Presentation Host"
$sc.Save()
Write-Host "Registered .apk association and Start Menu shortcut: $StartMenu"
'@
Set-Content -Path (Join-Path $Stage "register-apk-assoc.ps1") -Value $AssocScript -Encoding UTF8

Write-Host "[pkg] Archiving -> $OutZip"
& "$env:SystemRoot\System32\tar.exe" -a -cf $OutZip -C $DistDir "droiduin-windows-x86_64"
if ($LASTEXITCODE -ne 0) {
    throw "tar archive failed with exit code $LASTEXITCODE"
}

$JreBytes = (Get-ChildItem (Join-Path $Stage "jre") -Recurse -File | Measure-Object Length -Sum).Sum
$ZipBytes = (Get-Item $OutZip).Length
Write-Host ("[pkg] JRE size:  {0:N2} MB" -f ($JreBytes / 1MB))
Write-Host ("[pkg] ZIP size:  {0:N2} MB ({1})" -f ($ZipBytes / 1MB), $OutZip)
Write-Host "[pkg] Smoke test: staged bin\droiduin-win.exe doctor"
& (Join-Path $Stage "bin\droiduin-win.exe") doctor
