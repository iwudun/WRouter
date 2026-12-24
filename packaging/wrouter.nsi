; WRouter Windows 安装脚本（方案 20261219_02 §5.1 / D12）。
;
; CPUI 桌面壳的 NSIS 脚本：`cargo build --release` + `makensis` 出包。
;
; 由 scripts/build-desktop.mjs 调用（必须带 `-INPUTCHARSET UTF8`）：
;   makensis /INPUTCHARSET UTF8 /DWR_VERSION=0.2.6 \
;     /DEXE_FILE=<abs wrouter-desktop.exe> /DCAP_FILE=<abs wrouter-capabilities.json> \
;     /DICON_FILE=<abs icon.ico> /DOUT_FILE=<abs 输出安装包> packaging/wrouter.nsi
;
; 要点：
;   - per-user 安装（不写 HKLM、不需要管理员），默认装到 %LOCALAPPDATA%\WRouter；
;   - SimpChinese / English 语言选择；
;   - 开始菜单（WRouter 文件夹）与桌面快捷方式；
;   - 卸载项字段与 0.2.6（旧版 NSIS 安装器）现值一致，从 0.2.6 可原地升级；
;   - 读取旧 InstallLocation 作为默认安装位置（显式 /D= 优先）；
;   - 升级时结束运行中的旧进程，清理旧 frontend\、10 个 VC 运行库 DLL 与
;     %LOCALAPPDATA%\com.wrouter.desktop\EBWebView 残留；安装包不携带运行库；
;   - 自启项：旧版已启用自启（HKCU Run 值存在）时迁移为带引号的新 exe 路径；
;     未启用时不主动创建（自启以配置 launchAtLogin 为准，由壳启动对账）。

Unicode true

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"

!ifndef WR_VERSION
  !define WR_VERSION "0.0.0-dev"
!endif
!ifndef EXE_FILE
  !error "EXE_FILE 未定义：请用 scripts/build-desktop.mjs 调用"
!endif
!ifndef CAP_FILE
  !error "CAP_FILE 未定义：请用 scripts/build-desktop.mjs 调用"
!endif
!ifndef ICON_FILE
  !define ICON_FILE "..\desktop\assets\icons\icon.ico"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "wrouter-desktop-${WR_VERSION}-x64-setup.exe"
!endif

!define PRODUCT_NAME "WRouter"
!define MAIN_EXE "wrouter-desktop.exe"
!define CAPABILITIES "wrouter-capabilities.json"
; 卸载项键名必须与 0.2.6 完全一致，升级后不会出现两个卸载项。
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\WRouter"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define RUN_VALUE "WRouter"

Name "${PRODUCT_NAME}"
OutFile "${OUT_FILE}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\${PRODUCT_NAME}"
SetCompressor /SOLID lzma
BrandingText "${PRODUCT_NAME} ${WR_VERSION}"

!define MUI_ICON "${ICON_FILE}"
!define MUI_UNICON "${ICON_FILE}"
!define MUI_ABORTWARNING

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_RESERVEFILE_LANGDLL

; 空字符串：安装/卸载完成后不自动启动程序（避免静默安装拉起窗口）。
!define MUI_FINISHPAGE_NOAUTOCLOSE

Function .onInit
  SetShellVarContext current
  ; 显式 /D= 优先：仅当 $INSTDIR 仍是默认值时，才用旧安装位置（去引号）覆盖。
  StrCpy $R4 "$LOCALAPPDATA\${PRODUCT_NAME}"
  ${If} $INSTDIR == $R4
    ReadRegStr $R0 HKCU "${UNINST_KEY}" "InstallLocation"
    ${If} $R0 != ""
      StrLen $R2 $R0
      ${If} $R2 > 1
        StrCpy $R1 $R0 1          ; 首字符
        IntOp $R5 $R2 - 1
        StrCpy $R3 $R0 1 $R5      ; 末字符
        ${If} $R1 == '"'
        ${AndIf} $R3 == '"'
          IntOp $R2 $R2 - 2
          StrCpy $R0 $R0 $R2 1    ; 去掉首尾引号
        ${EndIf}
      ${EndIf}
      ${If} $R0 != ""
        StrCpy $INSTDIR $R0
      ${EndIf}
    ${EndIf}
  ${EndIf}
  !insertmacro MUI_LANGDLL_DISPLAY
FunctionEnd

Section "-WRouter install" SecInstall
  SetShellVarContext current

  ; 结束运行中的旧进程（升级覆盖 / 卸载前文件占用）。
  nsExec::ExecToLog 'taskkill /F /IM ${MAIN_EXE} /T'

  SetOutPath "$INSTDIR"
  File "/oname=${MAIN_EXE}" "${EXE_FILE}"
  File "/oname=${CAPABILITIES}" "${CAP_FILE}"

  ; 清理旧版壳的静态前端与 10 个 VC 运行库 DLL（新包不携带运行库，只依赖系统 DLL）。
  RMDir /r "$INSTDIR\frontend"
  Delete "$INSTDIR\concrt140.dll"
  Delete "$INSTDIR\msvcp140.dll"
  Delete "$INSTDIR\msvcp140_1.dll"
  Delete "$INSTDIR\msvcp140_2.dll"
  Delete "$INSTDIR\msvcp140_atomic_wait.dll"
  Delete "$INSTDIR\msvcp140_codecvt_ids.dll"
  Delete "$INSTDIR\vccorlib140.dll"
  Delete "$INSTDIR\vcruntime140.dll"
  Delete "$INSTDIR\vcruntime140_1.dll"
  Delete "$INSTDIR\vcruntime140_threads.dll"

  ; 清理 WebView2 用户数据残留（旧壳卸载/升级都不清，本机实测可达数百 MB）。
  RMDir /r "$LOCALAPPDATA\com.wrouter.desktop\EBWebView"
  RMDir "$LOCALAPPDATA\com.wrouter.desktop"

  ; 快捷方式：开始菜单文件夹 + 桌面。
  CreateDirectory "$SMPROGRAMS\${PRODUCT_NAME}"
  CreateShortCut "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk" "$INSTDIR\${MAIN_EXE}"
  CreateShortCut "$DESKTOP\${PRODUCT_NAME}.lnk" "$INSTDIR\${MAIN_EXE}"

  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; 卸载项：字段与 0.2.6 现值一致（InstallLocation / UninstallString / DisplayIcon 带引号）。
  WriteRegStr HKCU "${UNINST_KEY}" "MainBinaryName" "${MAIN_EXE}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${PRODUCT_NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" '"$INSTDIR\${MAIN_EXE}"'
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${WR_VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "wrouter"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" '"$INSTDIR"'
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" $0

  ; 自启项迁移：旧版已启用（Run 值存在）才改写为带引号的新路径；
  ; 未启用时不创建（配置 launchAtLogin 默认关闭，由壳启动对账维护）。
  ReadRegStr $0 HKCU "${RUN_KEY}" "${RUN_VALUE}"
  ${If} $0 != ""
    WriteRegStr HKCU "${RUN_KEY}" "${RUN_VALUE}" '"$INSTDIR\${MAIN_EXE}"'
  ${EndIf}
SectionEnd

Function un.onInit
  SetShellVarContext current
FunctionEnd

Section "Uninstall"
  SetShellVarContext current

  nsExec::ExecToLog 'taskkill /F /IM ${MAIN_EXE} /T'

  Delete "$INSTDIR\${MAIN_EXE}"
  Delete "$INSTDIR\${CAPABILITIES}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir /r "$INSTDIR\frontend"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk"
  RMDir "$SMPROGRAMS\${PRODUCT_NAME}"
  Delete "$DESKTOP\${PRODUCT_NAME}.lnk"

  ; 清掉升级后不会再产生的 WebView2 残留与自启项。
  RMDir /r "$LOCALAPPDATA\com.wrouter.desktop\EBWebView"
  RMDir "$LOCALAPPDATA\com.wrouter.desktop"
  DeleteRegValue HKCU "${RUN_KEY}" "${RUN_VALUE}"

  DeleteRegKey HKCU "${UNINST_KEY}"
SectionEnd
