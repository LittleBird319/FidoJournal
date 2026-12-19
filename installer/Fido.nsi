; Fido installer.
; Installs just for the current user (no administrator prompt) into AppData\Local\Programs\Fido.
; Never touches journal, backups or settings, on install, update or uninstall.
; Quiet update mode, used by Fido's updater:  "Fido Setup x.exe" /S /UPDATE
;   waits for Fido to close, installs, and opens Fido again.

Unicode true
!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef BUILD
  !define BUILD "../build"
!endif

!define APP "Fido"
!define EXE "Fido.exe"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\FidoJournal"

Name "${APP}"
OutFile "${OUTDIR}/Fido Setup ${VERSION}.exe"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\${APP}"
InstallDirRegKey HKCU "Software\${APP}" "InstallDir"
SetCompressor /SOLID lzma
BrandingText "${APP} ${VERSION}"
VIProductVersion "${VERSION}.0.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "${APP} installer"
VIAddVersionKey "LegalCopyright" "${APP}"

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"

Var IsUpdate

!define MUI_ABORTWARNING
!define MUI_ABORTWARNING_TEXT "Stop installing Fido? Nothing has been changed yet."

!define MUI_WELCOMEPAGE_TITLE "Welcome to Fido ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Your secrets are safe with me.$\r$\n$\r$\nThis installs Fido for you on this computer. It doesn't need administrator permission.$\r$\n$\r$\nYour journal stays wherever you keep it. Installing, updating or uninstalling Fido never changes it.$\r$\n$\r$\nPress Next to continue."
!insertmacro MUI_PAGE_WELCOME

!define MUI_DIRECTORYPAGE_TEXT_TOP "Fido will be installed in this folder. The suggested folder is fine for most people. This is only where the program goes; your journal is kept separately."
!insertmacro MUI_PAGE_DIRECTORY

!insertmacro MUI_PAGE_INSTFILES

!define MUI_FINISHPAGE_TITLE "Fido is installed"
!define MUI_FINISHPAGE_TEXT "Fido is in your Start menu. To remove it later, use Installed apps in Windows Settings; your journal is kept."
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Open Fido now"
!define MUI_FINISHPAGE_SHOWREADME ""
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Add a Fido shortcut on the desktop"
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION MakeDesktopShortcut
!insertmacro MUI_PAGE_FINISH

!define MUI_UNCONFIRMPAGE_TEXT_TOP "This removes the Fido program and its shortcuts. Your journal, backups and settings are not removed."
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

Function .onInit
  StrCpy $IsUpdate "0"
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/UPDATE" $R1
  ${IfNot} ${Errors}
    StrCpy $IsUpdate "1"
  ${EndIf}
  ; An update installs where Fido already is.
  ReadRegStr $R2 HKCU "Software\${APP}" "InstallDir"
  ${If} $R2 != ""
    StrCpy $INSTDIR $R2
  ${EndIf}
FunctionEnd

; Waits until Fido is closed, so its program file can be replaced.
Function WaitForAppToClose
  IfFileExists "$INSTDIR\${EXE}" 0 done
  StrCpy $R5 0
  loop:
    ClearErrors
    FileOpen $R4 "$INSTDIR\${EXE}" a
    ${IfNot} ${Errors}
      FileClose $R4
      Goto done
    ${EndIf}
    ${If} $IsUpdate == "1"
      IntOp $R5 $R5 + 1
      ${If} $R5 > 60
        Abort
      ${EndIf}
      Sleep 500
      Goto loop
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONINFORMATION "Fido is open. Please close it, then choose Retry." IDRETRY loop
    Abort
  done:
FunctionEnd

Section "Fido" Main
  SectionIn RO
  Call WaitForAppToClose
  SetOutPath "$INSTDIR"
  File "${BUILD}/${EXE}"
  File "${BUILD}/${EXE}.config"
  File "/oname=README.txt" "${BUILD}/../README.txt"
    SetOutPath "$INSTDIR\speech"
  File "${BUILD}/speech/whisper-cli.exe"
  File "${BUILD}/speech/whisper.dll"
  File "${BUILD}/speech/ggml.dll"
  File "${BUILD}/speech/ggml-base.dll"
  File "${BUILD}/speech/ggml-cpu.dll"
  File "${BUILD}/speech/LICENSE-whisper.cpp.txt"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\Uninstall Fido.exe"

  CreateShortCut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0 SW_SHOWNORMAL "" "Your secrets are safe with me."

  WriteRegStr HKCU "Software\${APP}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "Publisher" "${APP}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\Uninstall Fido.exe"'
  WriteRegStr HKCU "${UNINSTKEY}" "QuietUninstallString" '"$INSTDIR\Uninstall Fido.exe" /S'
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $R0 $R1 $R2
  IntFmt $R0 "0x%08X" $R0
  WriteRegDWORD HKCU "${UNINSTKEY}" "EstimatedSize" "$R0"
SectionEnd

Function MakeDesktopShortcut
  CreateShortCut "$DESKTOP\${APP}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0 SW_SHOWNORMAL "" "Your secrets are safe with me."
FunctionEnd

Function .onInstSuccess
  ; After a quiet update, open Fido again.
  ${If} $IsUpdate == "1"
    ; Let the new Fido take the focus, so the screen reader lands in it.
    System::Call 'user32::AllowSetForegroundWindow(i -1)'
    Exec '"$INSTDIR\${EXE}"'
  ${EndIf}
FunctionEnd

Section "Uninstall"
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\${EXE}.config"
  Delete "$INSTDIR\README.txt"
    Delete "$INSTDIR\speech\whisper-cli.exe"
  Delete "$INSTDIR\speech\whisper.dll"
  Delete "$INSTDIR\speech\ggml.dll"
  Delete "$INSTDIR\speech\ggml-base.dll"
  Delete "$INSTDIR\speech\ggml-cpu.dll"
  Delete "$INSTDIR\speech\LICENSE-whisper.cpp.txt"
  RMDir "$INSTDIR\speech"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Fido"
  Delete "$INSTDIR\Uninstall Fido.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"
  DeleteRegKey HKCU "${UNINSTKEY}"
  DeleteRegKey HKCU "Software\${APP}"
SectionEnd
