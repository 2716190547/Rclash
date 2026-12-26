Unicode true
Name "Rclash"
OutFile "${OUT_PATH}"
InstallDir "$LOCALAPPDATA\Programs\Rclash"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Rclash"
!define MUI_ICON "rclash.ico"
!define MUI_UNICON "rclash.ico"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
!include "MUI2.nsh"
!include "x64.nsh"
!include "FileFunc.nsh"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\rclash_app.exe"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "Rclash requires 64-bit Windows."
    Abort
  ${EndIf}
FunctionEnd

Section "Rclash"
  ClearErrors
  SetOutPath "$INSTDIR"
  File /r "${STAGE_DIR}\*"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  IfErrors 0 +3
    SetErrorLevel 1
    Abort
  ; Updater stages on the same volume. Keep live shortcuts and registry untouched.
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/RCLASHSTAGE" $1
  IfErrors +2
    Return
  CreateShortcut "$SMPROGRAMS\Rclash.lnk" "$INSTDIR\rclash_app.exe"
  CreateShortcut "$DESKTOP\Rclash.lnk" "$INSTDIR\rclash_app.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Rclash"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\rclash_app.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  IfFileExists "$INSTDIR\rclash_app.exe" 0 +2
    ExecWait '"$INSTDIR\rclash_app.exe" --remove-autostart'
  ClearErrors
  Delete "$INSTDIR\rclash_app.exe"
  Delete "$INSTDIR\rclash_script_runner.exe"
  Delete "$INSTDIR\rclash_service.exe"
  Delete "$INSTDIR\sidecar\concord.exe"
  IfErrors 0 +3
    MessageBox MB_OK|MB_ICONSTOP "Close Rclash from the system tray and retry uninstalling."
    Abort
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Rclash"
  Delete "$SMPROGRAMS\Rclash.lnk"
  Delete "$DESKTOP\Rclash.lnk"
  RMDir "$INSTDIR\sidecar"
  Delete "$INSTDIR\geodb\Country.mmdb"
  Delete "$INSTDIR\geodb\geoip.dat"
  Delete "$INSTDIR\geodb\geosite.dat"
  Delete "$INSTDIR\geodb\ASN.mmdb"
  RMDir "$INSTDIR\geodb"
  Delete "$INSTDIR\Anton-OFL.txt"
  Delete "$INSTDIR\Twemoji-NOTICE.txt"
  Delete "$INSTDIR\Concord-version"
  Delete "$INSTDIR\Concord-LICENSE"
  Delete "$INSTDIR\Concord-THIRD_PARTY_NOTICES.md"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
