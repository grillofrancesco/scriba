; Scriba installer for Windows (NSIS 3, per-user, no admin rights).
;
; Build, from apps\desktop, after `cargo build --release`:
;   makensis /DVERSION=0.1.0 packaging\windows\scriba.nsi
; Output: target\release\Scriba-<version>-setup.exe
;
; makensis runs from this file's folder, so paths are relative to it.

Unicode true
!include "MUI2.nsh"

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!define APP "Scriba"
!define EXE "scriba.exe"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP}"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"

Name "${APP}"
OutFile "..\..\target\release\${APP}-${VERSION}-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
InstallDirRegKey HKCU "Software\${APP}" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define MUI_ICON "..\..\assets\icon\scriba.ico"
!define MUI_UNICON "..\..\assets\icon\scriba.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Open ${APP}"
!define MUI_FINISHPAGE_TEXT "${APP} has been installed.$\r$\n$\r$\nPress Ctrl+Alt+N to open or close it."

!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Closes a running copy so its exe can be replaced / removed.
!macro CloseRunning
  IfFileExists "$INSTDIR\${EXE}" 0 +3
    ExecWait '"$INSTDIR\${EXE}" --quit'
    Sleep 1500
!macroend

Section "${APP} (required)" SecApp
  SectionIn RO
  !insertmacro CloseRunning

  SetOutPath "$INSTDIR"
  File "..\..\target\release\${EXE}"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; --toggle + shortcut key: Ctrl+Alt+N opens Scriba, or closes it when it's
  ; in front. Explorer handles the key, so nothing runs at login. (Windows
  ; only allows Ctrl+Alt+key on shortcuts, not Win+key.)
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}" "--toggle" \
    "$INSTDIR\${EXE}" 0 SW_SHOWNORMAL "ALT|CONTROL|N" "Open or close ${APP} (Ctrl+Alt+N)"

  WriteRegStr HKCU "Software\${APP}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1

  ; Scriba doesn't start at login; remove the entry older installers made.
  DeleteRegValue HKCU "${RUN_KEY}" "${APP}"
SectionEnd

Section "Uninstall"
  !insertmacro CloseRunning

  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"

  DeleteRegValue HKCU "${RUN_KEY}" "${APP}"
  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "Software\${APP}"
  ; Notes (%LOCALAPPDATA%\scriba) and config (%APPDATA%\scriba) are kept.
SectionEnd
