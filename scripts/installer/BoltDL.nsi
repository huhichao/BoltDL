; BoltDL Windows Installer (NSIS 3 / MUI2)
; Ultra-lightweight (~75 KB stub, ~100 KB uninstaller), per-user install (no UAC),
; user-selectable folder, automatic Chinese/English UI, HiDPI aware,
; Desktop & Start Menu shortcuts, optional auto-start, boltdl:// protocol registration,
; and seamless cleanup of legacy Inno Setup uninstaller artifacts.

Unicode True
ManifestDPIAware true
SetCompressor /SOLID lzma
SetCompressorDictSize 32

!ifndef AppVersion
  !define AppVersion "0.2.2"
!endif

!ifndef BinDir
  !define BinDir "..\..\target\x86_64-pc-windows-msvc\release"
!endif

!ifndef OutDir
  !define OutDir "..\..\dist"
!endif

!define AppName "BoltDL"
!define AppExe "BoltDL.exe"
!define AppPublisher "huhichao"
!define AppURL "https://github.com/huhichao/BoltDL"
!define UninstKey "Software\Microsoft\Windows\CurrentVersion\Uninstall\BoltDL"
!define LegacyInnoUninstKey "Software\Microsoft\Windows\CurrentVersion\Uninstall\{8F3D2A91-6B4C-4E7A-9C12-4A8D7B2E5F01}_is1"
!define IconPath "..\..\assets\logo\dist\desktop\boltdl.ico"

Name "${AppName} ${AppVersion}"
OutFile "${OutDir}\BoltDL-windows-x64-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\${AppName}"
InstallDirRegKey HKCU "${UninstKey}" "InstallLocation"
RequestExecutionLevel user
ShowInstDetails nevershow
ShowUninstDetails nevershow

; Version metadata (numeric 4-part version)
VIProductVersion "${AppVersion}.0"

!include "MUI2.nsh"
!include "FileFunc.nsh"

!define MUI_ABORTWARNING
!define MUI_ICON "${IconPath}"
!define MUI_UNICON "${IconPath}"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${AppExe}"
!define MUI_FINISHPAGE_RUN_TEXT "$(LaunchAfterInstall)"

; Installer pages
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

; Uninstaller pages
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

; Built-in languages (English default fallback; auto-selects SimpChinese on Chinese Windows)
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"

; File version metadata (must follow MUI_LANGUAGE for ${LANG_ENGLISH})
VIAddVersionKey /LANG=${LANG_ENGLISH} "ProductName" "${AppName}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "CompanyName" "${AppPublisher}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "FileDescription" "${AppName} Setup"
VIAddVersionKey /LANG=${LANG_ENGLISH} "FileVersion" "${AppVersion}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "ProductVersion" "${AppVersion}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "LegalCopyright" "MIT License - ${AppPublisher}"

; Localized labels (must follow MUI_LANGUAGE macros)
LangString SecCoreName ${LANG_ENGLISH} "BoltDL Desktop (Required)"
LangString SecCoreName ${LANG_SIMPCHINESE} "BoltDL 主程序（必需）"
LangString SecCoreDesc ${LANG_ENGLISH} "Install BoltDL native downloader and register boltdl:// protocol."
LangString SecCoreDesc ${LANG_SIMPCHINESE} "安装 BoltDL 原生下载器并注册 boltdl:// 唤醒协议。"

LangString SecDesktopName ${LANG_ENGLISH} "Create Desktop Shortcut"
LangString SecDesktopName ${LANG_SIMPCHINESE} "创建桌面快捷方式"
LangString SecDesktopDesc ${LANG_ENGLISH} "Add a BoltDL shortcut to your Desktop."
LangString SecDesktopDesc ${LANG_SIMPCHINESE} "在桌面创建 BoltDL 快捷方式。"

LangString SecAutostartName ${LANG_ENGLISH} "Start automatically at Windows login"
LangString SecAutostartName ${LANG_SIMPCHINESE} "开机自动启动 BoltDL"
LangString SecAutostartDesc ${LANG_ENGLISH} "Launch BoltDL automatically when you sign in to Windows."
LangString SecAutostartDesc ${LANG_SIMPCHINESE} "登录 Windows 时自动启动 BoltDL。"

LangString LaunchAfterInstall ${LANG_ENGLISH} "Launch BoltDL"
LangString LaunchAfterInstall ${LANG_SIMPCHINESE} "立即启动 BoltDL"

; Core desktop application (mandatory; excludes boltdl-cli.exe to keep footprint minimal)
Section "$(SecCoreName)" SecCore
  SectionIn RO

  ; Gracefully close any running BoltDL instance before replacing BoltDL.exe
  nsExec::ExecToStack 'taskkill /F /T /IM "${AppExe}"'
  Pop $0
  Pop $1
  Sleep 250

  SetOutPath "$INSTDIR"
  File "/oname=${AppExe}" "${BinDir}\boltdl.exe"

  ; Clean up legacy Inno Setup uninstaller files/registry if upgrading from an older Inno build
  Delete "$INSTDIR\unins000.exe"
  Delete "$INSTDIR\unins000.dat"
  DeleteRegKey HKCU "${LegacyInnoUninstKey}"

  ; Write lightweight NSIS uninstaller (~100 KB)
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  ; Start Menu shortcut
  CreateDirectory "$SMPROGRAMS\${AppName}"
  CreateShortcut "$SMPROGRAMS\${AppName}\${AppName}.lnk" "$INSTDIR\${AppExe}" "" "$INSTDIR\${AppExe}" 0

  ; Register boltdl:// custom URL protocol for browser extension wake-up
  WriteRegStr HKCU "Software\Classes\boltdl" "" "URL:BoltDL Protocol"
  WriteRegStr HKCU "Software\Classes\boltdl" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\boltdl\DefaultIcon" "" '"$INSTDIR\${AppExe}",0'
  WriteRegStr HKCU "Software\Classes\boltdl\shell\open\command" "" '"$INSTDIR\${AppExe}" "%1"'

  ; Register Add/Remove Programs entry
  WriteRegStr HKCU "${UninstKey}" "DisplayName" "${AppName}"
  WriteRegStr HKCU "${UninstKey}" "DisplayVersion" "${AppVersion}"
  WriteRegStr HKCU "${UninstKey}" "Publisher" "${AppPublisher}"
  WriteRegStr HKCU "${UninstKey}" "URLInfoAbout" "${AppURL}"
  WriteRegStr HKCU "${UninstKey}" "DisplayIcon" "$INSTDIR\${AppExe},0"
  WriteRegStr HKCU "${UninstKey}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UninstKey}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UninstKey}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UninstKey}" "NoModify" 1
  WriteRegDWORD HKCU "${UninstKey}" "NoRepair" 1

  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UninstKey}" "EstimatedSize" "$0"
SectionEnd

; Desktop shortcut (checked by default)
Section "$(SecDesktopName)" SecDesktop
  CreateShortcut "$DESKTOP\${AppName}.lnk" "$INSTDIR\${AppExe}" "" "$INSTDIR\${AppExe}" 0
SectionEnd

; Auto-start at Windows login (unchecked by default)
Section /o "$(SecAutostartName)" SecAutostart
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${AppName}" '"$INSTDIR\${AppExe}"'
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecCore} "$(SecCoreDesc)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "$(SecDesktopDesc)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecAutostart} "$(SecAutostartDesc)"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  nsExec::ExecToStack 'taskkill /F /T /IM "${AppExe}"'
  Pop $0
  Pop $1
  Sleep 250

  Delete "$DESKTOP\${AppName}.lnk"
  Delete "$SMPROGRAMS\${AppName}\${AppName}.lnk"
  RMDir "$SMPROGRAMS\${AppName}"

  Delete "$INSTDIR\${AppExe}"
  Delete "$INSTDIR\boltdl-cli.exe"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${AppName}"
  DeleteRegKey HKCU "Software\Classes\boltdl"
  DeleteRegKey HKCU "${UninstKey}"
  DeleteRegKey HKCU "${LegacyInnoUninstKey}"
SectionEnd
