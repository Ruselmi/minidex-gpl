; MiniDeX Windows installer (NSIS): launcher + crosvm WHPX.
; Dibangun workflow packaging.yml di runner Windows.
Unicode True
Name "MiniDeX"
OutFile "..\..\packaging\out\MiniDeX-Setup.exe"
InstallDir "$LOCALAPPDATA\MiniDeX"
RequestExecutionLevel user
SetCompressor /SOLID lzma

Page directory
Page instfiles
UninstPage instfiles

Section "MiniDeX" SecMain
  SetOutPath "$INSTDIR"
  File /r "..\..\packaging\dist-win\*.*"
  File "minidex-launcher.ps1"
  File "..\README.md"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$DESKTOP\MiniDeX.lnk" "powershell.exe" \
    "-ExecutionPolicy Bypass -File $\"$INSTDIR\minidex-launcher.ps1$\"" "$INSTDIR"
  CreateDirectory "$SMPROGRAMS\MiniDeX"
  CreateShortcut "$SMPROGRAMS\MiniDeX\MiniDeX.lnk" "powershell.exe" \
    "-ExecutionPolicy Bypass -File $\"$INSTDIR\minidex-launcher.ps1$\"" "$INSTDIR"
SectionEnd

Section "Uninstall"
  Delete "$DESKTOP\MiniDeX.lnk"
  RMDir /r "$SMPROGRAMS\MiniDeX"
  RMDir /r "$INSTDIR"
SectionEnd
