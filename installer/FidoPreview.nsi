; Fido (Rust preview) installer: installs beside the C# Fido, never over it, just for this user.
; It uses the same journal and settings, which installing or uninstalling never touches.
Unicode true
!define APP "Fido (Rust preview)"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\FidoRustPreview"
Name "${APP}"
OutFile "${OUTDIR}/Fido Rust Preview Setup ${VERSION}.exe"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\Fido Rust preview"
SetCompressor /SOLID lzma
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "${APP} installer"
VIAddVersionKey "LegalCopyright" "Fido"
!include "MUI2.nsh"
!define MUI_WELCOMEPAGE_TITLE "Fido, rewritten in Rust (preview ${VERSION})"
!define MUI_WELCOMEPAGE_TEXT "This installs a preview of the new Fido beside your current one. It opens the same journal.$\r$\n$\r$\nOnly one Fido can have the journal open at a time, so close the other Fido completely (File, Exit Fido) before opening this one.$\r$\n$\r$\nPress Next to continue."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\Fido.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open the Fido preview now"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
; A running preview would stop its files from being replaced. Only a Fido running from this
; preview's own folder is closed; the C# Fido is never touched.
!macro ClosePreview
  nsExec::Exec `powershell.exe -NoProfile -NonInteractive -Command "Get-Process -Name Fido -ErrorAction SilentlyContinue | Where-Object { $$_.Path -and $$_.Path.StartsWith('$INSTDIR\', [StringComparison]::OrdinalIgnoreCase) } | Stop-Process -Force"`
  Pop $0
  Sleep 1000
!macroend

; Windows lets a running program's file be renamed, though not replaced. So if a preview is still
; running (in the notification area), its file is moved aside and the new one put in its place;
; the old one is deleted the next time it's free.
!macro MoveAside FILE
  IfFileExists "$INSTDIR\${FILE}" 0 +5
    Delete "$INSTDIR\${FILE}.old"
    Rename "$INSTDIR\${FILE}" "$INSTDIR\${FILE}.old"
    Delete /REBOOTOK "$INSTDIR\${FILE}.old"
    Nop
!macroend

Section "Fido"
  !insertmacro ClosePreview
  SetOutPath "$INSTDIR"
  !insertmacro MoveAside "Fido.exe"
  File "${BUILD}\Fido.exe"
  SetOutPath "$INSTDIR\speech"
  File "${BUILD}\speech\*.*"
  SetOutPath "$INSTDIR"
  CreateShortCut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\Fido.exe"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" "$INSTDIR\Fido.exe"
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1
SectionEnd
Section "Uninstall"
  !insertmacro ClosePreview
  Delete /REBOOTOK "$INSTDIR\Fido.exe"
  Delete "$INSTDIR\Fido.exe.old"
  Delete "$INSTDIR\speech\*.*"
  RMDir "$INSTDIR\speech"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"
  DeleteRegKey HKCU "${UNINSTKEY}"
SectionEnd
