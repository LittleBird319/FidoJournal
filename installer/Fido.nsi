; Fido installer (Fido 4, written in Rust).
; Installs just for the current user (no administrator prompt) into AppData\Local\Programs\Fido,
; in place of the C# Fido, and removes the Rust preview if it's there.
; Never touches the journal, backups or settings, on install, update or uninstall.
; Quiet update mode, used by Fido's updater (the C# Fido's too):  "Fido Setup x.exe" /S /UPDATE
;   waits for Fido to close, installs, and opens Fido again.

Unicode true
!ifndef VERSION
  !define VERSION "0.0"
!endif

!define APP "Fido"
!define EXE "Fido.exe"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\FidoJournal"
!define PREVIEWKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\FidoRustPreview"
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"

Name "${APP}"
OutFile "${OUTDIR}/FidoJournal-Setup-${VERSION}.exe"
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
!define MUI_WELCOMEPAGE_TEXT "Your secrets are safe with me.$\r$\n$\r$\nThis installs Fido for you on this computer. It doesn't need administrator permission. If you have an older Fido, or the Fido Rust preview, this one takes its place.$\r$\n$\r$\nYour journal stays wherever you keep it. Installing, updating or uninstalling Fido never changes it.$\r$\n$\r$\nPress Next to continue."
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

; Closes any Fido running from a folder (the preview's, which is being removed).
!macro CloseFidoIn DIR
  nsExec::Exec `powershell.exe -NoProfile -NonInteractive -Command "Get-Process -Name Fido -ErrorAction SilentlyContinue | Where-Object { $$_.Path -and $$_.Path.StartsWith('${DIR}\', [StringComparison]::OrdinalIgnoreCase) } | Stop-Process -Force"`
  Pop $0
!macroend

; The C# Fido can't be swapped while it runs, so it's asked to close (or waited for, in a quiet update).
; The Rust Fido can: its file is moved aside, and it switches to the new one by itself.
Function WaitForOldFido
  IfFileExists "$INSTDIR\${EXE}.config" 0 done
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
    MessageBox MB_RETRYCANCEL|MB_ICONINFORMATION "The older Fido is open. Please close it completely (File, Exit Fido), then choose Retry." IDRETRY loop
    Abort
  done:
FunctionEnd

!macro MoveAside FILE
  IfFileExists "$INSTDIR\${FILE}" 0 +5
    Delete "$INSTDIR\${FILE}.old"
    Rename "$INSTDIR\${FILE}" "$INSTDIR\${FILE}.old"
    Delete /REBOOTOK "$INSTDIR\${FILE}.old"
    Nop
!macroend

Section "Fido" Main
  SectionIn RO
  Call WaitForOldFido
  SetOutPath "$INSTDIR"
  !insertmacro MoveAside "${EXE}"
  File "${BUILD}\${EXE}"
  ; What the C# Fido had that this one doesn't use.
  Delete "$INSTDIR\${EXE}.config"
  Delete "$INSTDIR\README.txt"
  SetOutPath "$INSTDIR\speech"
  File "${BUILD}\speech\*.*"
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

  ; Starting with Windows, if it was on for the C# Fido or the preview, now starts this Fido.
  ReadRegStr $R6 HKCU "${RUNKEY}" "Fido"
  ReadRegStr $R7 HKCU "${RUNKEY}" "FidoRustPreview"
  ${If} $R6 != ""
  ${OrIf} $R7 != ""
    WriteRegStr HKCU "${RUNKEY}" "Fido" '"$INSTDIR\${EXE}" /startup'
  ${EndIf}
  DeleteRegValue HKCU "${RUNKEY}" "FidoRustPreview"

  ; The Rust preview goes: this Fido is the same program.
  StrCpy $R8 "$LOCALAPPDATA\Programs\Fido Rust preview"
  ${If} $R8 != $INSTDIR
    IfFileExists "$R8\${EXE}" 0 nopreview
      !insertmacro CloseFidoIn "$R8"
      Sleep 1000
      Delete /REBOOTOK "$R8\${EXE}"
      Delete /REBOOTOK "$R8\${EXE}.old"
      Delete "$R8\speech\*.*"
      RMDir "$R8\speech"
      Delete "$R8\Uninstall.exe"
      RMDir /REBOOTOK "$R8"
    nopreview:
  ${EndIf}
  Delete "$SMPROGRAMS\Fido (Rust preview).lnk"
  DeleteRegKey HKCU "${PREVIEWKEY}"
  ; A file still in use is removed when Windows next restarts, by itself: no need to ask for a restart now.
  SetRebootFlag false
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
  Delete /REBOOTOK "$INSTDIR\${EXE}"
  Delete "$INSTDIR\${EXE}.old"
  Delete "$INSTDIR\speech\*.*"
  RMDir "$INSTDIR\speech"
  DeleteRegValue HKCU "${RUNKEY}" "Fido"
  Delete "$INSTDIR\Uninstall Fido.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"
  DeleteRegKey HKCU "${UNINSTKEY}"
  DeleteRegKey HKCU "Software\${APP}"
SectionEnd
