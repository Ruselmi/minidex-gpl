# MiniDeX launcher (Windows): crosvm WHPX + Android 17 ultralight.
$ErrorActionPreference = "Stop"
$DataDir = Join-Path $env:LOCALAPPDATA "MiniDeX"
New-Item -ItemType Directory -Force -Path $DataDir | Out-Null
$Here = Split-Path -Parent $MyInvocation.MyCommand.Path
$Crosvm = Get-ChildItem -Path $Here -Recurse -Filter "crosvm*.exe" | Select-Object -First 1

if ($args -contains "--check") {
  Write-Host "crosvm: $($Crosvm.FullName)"
  $whpx = Get-WindowsOptionalFeature -Online -FeatureName HypervisorPlatform -ErrorAction SilentlyContinue
  Write-Host "Windows Hypervisor Platform: $($whpx.State)"
  Write-Host "data: $DataDir"
  exit 0
}
if (-not $Crosvm) { Write-Error "crosvm.exe tidak ditemukan di folder instalasi."; exit 1 }

$ImgZst = Join-Path $DataDir "super-slim-ultralight.img.zst"
$Img = Join-Path $DataDir "super-slim-ultralight.img"
$ReleaseBase = if ($env:MINIDEX_RELEASE_BASE) { $env:MINIDEX_RELEASE_BASE } else { "https://github.com/Ruselmi/minidex-gpl/releases/download/v0.2.0-packaging" }
if (-not (Test-Path $Img)) {
  if (-not (Test-Path $ImgZst)) {
    Write-Host "Mengunduh image Android 17 ultralight ..."
    Invoke-WebRequest -Uri "$ReleaseBase/super-slim-ultralight.img.zst" -OutFile "$ImgZst.part"
    Move-Item "$ImgZst.part" $ImgZst
  }
  $zstd = Get-Command zstd -ErrorAction SilentlyContinue
  if ($zstd) { & zstd -d -f $ImgZst -o $Img }
  else { Write-Warning "zstd tidak terpasang (winget install Meta.Zstandard), image belum didekompresi." }
}

$Disk = Join-Path $DataDir "disk.img"
$Kernel = Join-Path $DataDir "kernel"
$Initrd = Join-Path $DataDir "initrd.img"
if ((Test-Path $Disk) -and (Test-Path $Kernel) -and (Test-Path $Initrd)) {
  Write-Host "Menjalankan Android 17 ultralight via crosvm (WHPX) ..."
  & $Crosvm.FullName run --cpus 4 --mem 6144 --block "path=$Disk" `
    --gpu "displays=[{width=1280,height=720}]" `
    --input "multi-touch[path=$DataDir\touch.sock,width=1280,height=720]" `
    --input "keyboard[path=$DataDir\keyboard.sock]" `
    --input "mouse[path=$DataDir\mouse.sock]" `
    $Kernel --initrd $Initrd
  exit $LASTEXITCODE
}

Write-Host "Image siap di: $Img"
Write-Host "crosvm siap di: $($Crosvm.FullName)"
Write-Host "Catatan jujur: disk boot rakitan (disk.img + kernel + initrd.img) belum dibundel paket ini;"
Write-Host "rakitannya dibuat workflow Boot test di GitHub Actions (boot_completed terbukti run 52790270040)."
Write-Host "Letakkan ketiga file itu di $DataDir lalu jalankan MiniDeX lagi."
Read-Host "Tekan Enter untuk keluar"
