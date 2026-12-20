; WRouter P0 预研的安装冒烟脚本（方案 20261219_02 §4 验证项 8）。
; 目的：确认 NSIS 出的安装包在干净流程下能装、能起、能卸，不污染系统。
; 与正式安装包划清界限：安装到临时目录、注册表用独立的键、只装 wrouter-poc.exe。
; 用法：makensis /DP0_OUT=<目录> poc.nsi  （产物 P0SmokeSetup.exe）

!ifndef P0_OUT
  !define P0_OUT "dist"
!endif

!define P0_NAME "WRouter P0 Smoke"
!define P0_EXE "wrouter-poc.exe"
; 独立的卸载键，绝不碰 WRouter 正式安装的键。
!define P0_UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\WRouterP0Smoke"
!define P0_APPKEY "Software\WRouterP0Smoke"

Name "${P0_NAME}"
OutFile "${P0_OUT}\P0SmokeSetup.exe"
; 每用户安装：不写 HKLM、不需要管理员。
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\WRouterP0Smoke"
SetCompressor /SOLID lzma

; 冒烟只验证流程，静默安装。
SilentInstall silent

Page instfiles

Section "Install"
  SetOutPath "$INSTDIR"
  File "/oname=${P0_EXE}" "..\..\target\x86_64-pc-windows-msvc\release\wrouter-poc.exe"

  ; 每用户卸载信息。
  WriteRegStr HKCU "${P0_UNKEY}" "DisplayName" "${P0_NAME}"
  WriteRegStr HKCU "${P0_UNKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${P0_UNKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr HKCU "${P0_UNKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${P0_UNKEY}" "NoModify" 1
  WriteRegStr HKCU "${P0_UNKEY}" "NoRepair" 1

  WriteUninstaller "$INSTDIR\uninstall.exe"
SectionEnd

Section "un.Install"
  ; 只删自己目录与自己的键。
  Delete "$INSTDIR\${P0_EXE}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${P0_UNKEY}"
  DeleteRegKey HKCU "${P0_APPKEY}"
SectionEnd
