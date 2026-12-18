; 快键 QuickCaps 安装脚本（NSIS 3.13 / Unicode）
; 按用户安装到 %LOCALAPPDATA%\Programs\QuickCaps，不需要管理员权限
; 用法（由 installer\build.ps1 调用）: ..\..\tools\nsis\Bin\makensis.exe QuickCaps.nsi

Unicode true
SetCompressor /SOLID lzma
SetCompressorDictSize 64

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"

!define APP_NAME        "QuickCaps"
!define APP_VERSION     "1.0.0"
!define APP_PUBLISHER   "QuickCaps"
!define APP_EXE         "QuickCaps.exe"
!define APP_UI_EXE      "QuickCapsUI.exe"
!define APP_KEY         "Software\QuickCaps"
!define UNINST_KEY      "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}"
!define WEBVIEW2_GUID   "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

Var UsageFile

Name "${APP_NAME}"
OutFile "..\dist\QuickCaps-${APP_VERSION}-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\${APP_NAME}"
InstallDirRegKey HKCU "${APP_KEY}" "InstallDir"
RequestExecutionLevel user
ShowInstDetails show
ShowUninstDetails show

VIProductVersion "1.0.0.0"
VIAddVersionKey /LANG=2052 "ProductName"     "${APP_NAME}"
VIAddVersionKey /LANG=2052 "FileDescription" "快键 QuickCaps Setup"
VIAddVersionKey /LANG=2052 "FileVersion"     "${APP_VERSION}"
VIAddVersionKey /LANG=2052 "ProductVersion"  "${APP_VERSION}"
VIAddVersionKey /LANG=2052 "CompanyName"     "${APP_PUBLISHER}"
VIAddVersionKey /LANG=2052 "LegalCopyright"  "快键 QuickCaps"
VIAddVersionKey /LANG=1033 "ProductName"     "${APP_NAME}"
VIAddVersionKey /LANG=1033 "FileDescription" "QuickCaps Setup"
VIAddVersionKey /LANG=1033 "FileVersion"     "${APP_VERSION}"
VIAddVersionKey /LANG=1033 "ProductVersion"  "${APP_VERSION}"
VIAddVersionKey /LANG=1033 "CompanyName"     "${APP_PUBLISHER}"
VIAddVersionKey /LANG=1033 "LegalCopyright"  "QuickCaps"

; ───────────── 界面 ─────────────
!define MUI_ABORTWARNING
!define MUI_ICON "icons\QuickCaps.ico"
!define MUI_UNICON "icons\QuickCaps.ico"
Icon "icons\QuickCaps.ico"
UninstallIcon "icons\QuickCaps.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "$(FINISH_RUN_TEXT)"
!define MUI_FINISHPAGE_SHOWREADME "$INSTDIR\$UsageFile"
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(FINISH_SHOWREADME_TEXT)"
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH

!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_RESERVEFILE_LANGDLL

!define MUI_LANGDLL_REGISTRY_ROOT HKCU
!define MUI_LANGDLL_REGISTRY_KEY "${APP_KEY}"
!define MUI_LANGDLL_REGISTRY_VALUENAME "Language"
!define MUI_LANGDLL_WINDOWTITLE "$(LANGDLL_TITLE)"
!define MUI_LANGDLL_INFO "$(LANGDLL_INFO)"

LangString FINISH_RUN_TEXT       ${LANG_SIMPCHINESE} "立即启动 ${APP_NAME}"
LangString FINISH_RUN_TEXT       ${LANG_ENGLISH}     "Launch ${APP_NAME}"
LangString FINISH_SHOWREADME_TEXT ${LANG_SIMPCHINESE} "查看使用说明"
LangString FINISH_SHOWREADME_TEXT ${LANG_ENGLISH}     "View the usage guide"
LangString LANGDLL_TITLE         ${LANG_SIMPCHINESE} "${APP_NAME} 安装语言"
LangString LANGDLL_TITLE         ${LANG_ENGLISH}     "${APP_NAME} Installer Language"
LangString LANGDLL_INFO          ${LANG_SIMPCHINESE} "请选择安装语言。"
LangString LANGDLL_INFO          ${LANG_ENGLISH}     "Please select the installer language."
LangString SEC_MAIN              ${LANG_SIMPCHINESE} "主程序（必需）"
LangString SEC_MAIN              ${LANG_ENGLISH}     "Main Program (required)"
LangString SEC_START_MENU        ${LANG_SIMPCHINESE} "开始菜单快捷方式"
LangString SEC_START_MENU        ${LANG_ENGLISH}     "Start Menu Shortcuts"
LangString SEC_DESKTOP           ${LANG_SIMPCHINESE} "桌面快捷方式"
LangString SEC_DESKTOP           ${LANG_ENGLISH}     "Desktop Shortcut"
LangString SEC_AUTOSTART         ${LANG_SIMPCHINESE} "开机自动启动"
LangString SEC_AUTOSTART         ${LANG_ENGLISH}     "Start at Login"
LangString SEC_WEBVIEW2          ${LANG_SIMPCHINESE} "WebView2 运行时（界面需要）"
LangString SEC_WEBVIEW2          ${LANG_ENGLISH}     "WebView2 Runtime (required for UI)"
LangString DESC_SEC_MAIN         ${LANG_SIMPCHINESE} "快键 QuickCaps：引擎（QuickCaps.exe）与界面（QuickCapsUI.exe），必需。"
LangString DESC_SEC_MAIN         ${LANG_ENGLISH}     "QuickCaps: the engine (QuickCaps.exe) and UI (QuickCapsUI.exe); required."
LangString DESC_SEC_START_MENU   ${LANG_SIMPCHINESE} "在开始菜单创建快捷方式和卸载入口。"
LangString DESC_SEC_START_MENU   ${LANG_ENGLISH}     "Create Start Menu shortcuts and an uninstall entry."
LangString DESC_SEC_DESKTOP      ${LANG_SIMPCHINESE} "在桌面创建快捷方式。"
LangString DESC_SEC_DESKTOP      ${LANG_ENGLISH}     "Create a desktop shortcut."
LangString DESC_SEC_AUTOSTART    ${LANG_SIMPCHINESE} "Windows 启动时自动运行（写入 HKCU Run，可在设置里关闭）。"
LangString DESC_SEC_AUTOSTART    ${LANG_ENGLISH}     "Run automatically at Windows startup (writes HKCU Run; can be disabled in Preferences)."
LangString DESC_SEC_WEBVIEW2     ${LANG_SIMPCHINESE} "界面基于 WebView2，系统缺少时会安装微软官方运行时。"
LangString DESC_SEC_WEBVIEW2     ${LANG_ENGLISH}     "The UI requires WebView2; Microsoft's official runtime is installed when it is missing."
LangString WEBVIEW2_MISSING      ${LANG_SIMPCHINESE} "未检测到 WebView2 运行时，正在安装…"
LangString WEBVIEW2_MISSING      ${LANG_ENGLISH}     "WebView2 runtime not detected; installing..."
LangString WEBVIEW2_FOUND        ${LANG_SIMPCHINESE} "已检测到 WebView2 运行时: "
LangString WEBVIEW2_FOUND        ${LANG_ENGLISH}     "WebView2 runtime detected: "
LangString UNINSTALL_SHORTCUT    ${LANG_SIMPCHINESE} "卸载 ${APP_NAME}"
LangString UNINSTALL_SHORTCUT    ${LANG_ENGLISH}     "Uninstall ${APP_NAME}"
LangString UNINSTALL_USER_DATA   ${LANG_SIMPCHINESE} "是否同时删除用户数据（配置、剪贴板历史、日志）？$\n$APPDATA\${APP_NAME}"
LangString UNINSTALL_USER_DATA   ${LANG_ENGLISH}     "Also delete user data (configuration, clipboard history, logs)?$\n$APPDATA\${APP_NAME}"
LangString USAGE_FILE            ${LANG_SIMPCHINESE} "使用说明.txt"
LangString USAGE_FILE            ${LANG_ENGLISH}     "Usage.en.txt"

; ───────────── 安装 ─────────────
Section "$(SEC_MAIN)" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  SetOverwrite on

  ; 先关掉正在运行的实例，避免文件占用
  nsExec::Exec 'taskkill /F /IM ${APP_UI_EXE}'
  Pop $0
  nsExec::Exec 'taskkill /F /IM ${APP_EXE}'
  Pop $0
  Sleep 300

  File "..\target\release\${APP_EXE}"
  File "..\target\release\${APP_UI_EXE}"
  File "使用说明.txt"
  File "Usage.en.txt"
  File "icons\QuickCaps.ico"

  ; 内置方案目录（首次运行会在此基础上生成配置）
  SetOutPath "$INSTDIR\schemes"
  File /nonfatal "schemes\*.jsonc"
  SetOutPath "$INSTDIR"

  WriteRegStr HKCU "${APP_KEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${APP_KEY}" "Version" "${APP_VERSION}"

  ; 卸载信息
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" "$0"

  WriteUninstaller "$INSTDIR\Uninstall.exe"
SectionEnd

Section "$(SEC_START_MENU)" SecStartMenu
  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\QuickCaps.ico" 0
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\$(UNINSTALL_SHORTCUT).lnk" "$INSTDIR\Uninstall.exe"
SectionEnd

Section "$(SEC_DESKTOP)" SecDesktop
  CreateShortCut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\QuickCaps.ico" 0
SectionEnd

Section "$(SEC_AUTOSTART)" SecAutostart
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${APP_NAME}" '"$INSTDIR\${APP_EXE}" --autostart'
SectionEnd

Section "$(SEC_WEBVIEW2)" SecWebView2
  ; 已装就跳过；没装则静默安装微软官方引导器
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_GUID}" "pv"
  ${If} $0 == ""
    ReadRegStr $0 HKCU "Software\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_GUID}" "pv"
  ${EndIf}
  ${If} $0 == ""
    DetailPrint "$(WEBVIEW2_MISSING)"
    SetOutPath "$TEMP\QuickCapsSetup"
    File "webview2\MicrosoftEdgeWebview2Setup.exe"
    ExecWait '"$TEMP\QuickCapsSetup\MicrosoftEdgeWebview2Setup.exe" /silent /install'
    Delete "$TEMP\QuickCapsSetup\MicrosoftEdgeWebview2Setup.exe"
    RMDir "$TEMP\QuickCapsSetup"
  ${Else}
    DetailPrint "$(WEBVIEW2_FOUND)$0"
  ${EndIf}
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain}      "$(DESC_SEC_MAIN)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecStartMenu} "$(DESC_SEC_START_MENU)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop}   "$(DESC_SEC_DESKTOP)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecAutostart} "$(DESC_SEC_AUTOSTART)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecWebView2}  "$(DESC_SEC_WEBVIEW2)"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; ───────────── 卸载 ─────────────
; NSIS 只把名称严格为 "Uninstall" 的 Section 编译进卸载器；这个保留名不能被翻译。
; 若改成 $(...) 本地化字符串，它会变成普通安装节，安装完成后立刻执行删除。
Section "Uninstall"
  nsExec::Exec 'taskkill /F /IM ${APP_UI_EXE}'
  Pop $0
  nsExec::Exec 'taskkill /F /IM ${APP_EXE}'
  Pop $0
  Sleep 400

  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\${APP_UI_EXE}"
  Delete "$INSTDIR\使用说明.txt"
  Delete "$INSTDIR\Usage.en.txt"
  Delete "$INSTDIR\QuickCaps.ico"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir /r "$INSTDIR\schemes"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\卸载 ${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"
  Delete "$DESKTOP\${APP_NAME}.lnk"

  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${APP_NAME}"
  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "${APP_KEY}"

  ; 用户数据单独问一句
  IfSilent +3
  MessageBox MB_YESNO|MB_ICONQUESTION "$(UNINSTALL_USER_DATA)" IDNO +2
  RMDir /r "$APPDATA\${APP_NAME}"
SectionEnd

Function .onInit
  !insertmacro MUI_LANGDLL_DISPLAY
  !insertmacro MUI_LANGDLL_SAVELANGUAGE

  StrCpy $UsageFile "$(USAGE_FILE)"

  ; 命令行 /S 静默安装时默认不勾选自动启动
  ${If} ${Silent}
    SectionSetFlags ${SecAutostart} 0
  ${EndIf}
FunctionEnd

Function un.onInit
  !insertmacro MUI_UNGETLANGUAGE
FunctionEnd
