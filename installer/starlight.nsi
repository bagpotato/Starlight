; Starlight — per-user NSIS installer (no admin).
;
; Built by installer/build.ps1, which passes:
;   /DVERSION=0.1.0  /DSTAGE=<abs path to installer\out\stage>  /DOUTFILE=<abs path of setup exe>
; STAGE contains:
;   Starlight.exe                 launcher stub (sl-update starlight-launcher)
;   current                       "<VERSION>"
;   app-<VERSION>\starlight.exe   the shell
;   app-<VERSION>\ui\dist\…       UI, next to the exe (sl-engine resolves it there)
;
; Installs to %LOCALAPPDATA%\Programs\Starlight. User data lives in
; %LOCALAPPDATA%\Starlight and is kept on uninstall unless "Borrar datos" is ticked.

Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!ifndef VERSION
  !define VERSION "0.1.0"
!endif
!ifndef STAGE
  !define STAGE "out\stage"
!endif
!ifndef VIVERSION
  !define VIVERSION "${VERSION}.0"
!endif
!ifndef OUTFILE
  !define OUTFILE "out\Starlight-${VERSION}-setup.exe"
!endif

!define APPNAME "Starlight"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Starlight"
!define WV2_CLIENT "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
!define WV2_BOOTSTRAPPER_URL "https://go.microsoft.com/fwlink/p/?LinkId=2124703"

!include "MUI2.nsh"
!include "LogicLib.nsh"

Name "${APPNAME}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\Starlight"
InstallDirRegKey HKCU "${UNINST_KEY}" "InstallLocation"
BrandingText "Starlight ${VERSION}"

VIProductVersion "${VIVERSION}"
VIAddVersionKey "ProductName" "Starlight"
VIAddVersionKey "FileDescription" "Instalador de Starlight"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "MIT"

!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\Starlight.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Abrir Starlight"
!define MUI_FINISHPAGE_SHOWREADME ""
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Elegir Starlight como navegador predeterminado"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION MakeDefault

!define MUI_ICON "..\brand\windows\installer.ico"
!define MUI_UNICON "..\brand\windows\uninstaller.ico"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_BITMAP "..\brand\installer\header.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP "..\brand\installer\wizard.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "..\brand\installer\wizard.bmp"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_COMPONENTS
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "Spanish"
!insertmacro MUI_LANGUAGE "English"

; ───────────────────────── WebView2 Evergreen runtime ─────────────────────────

Function HasWebView2
  ; Per Microsoft: pv under HKLM (WOW6432Node / native) or HKCU, non-empty and not 0.0.0.0.
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\${WV2_CLIENT}" "pv"
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    ReadRegStr $0 HKLM "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WV2_CLIENT}" "pv"
  ${EndIf}
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    ReadRegStr $0 HKCU "Software\Microsoft\EdgeUpdate\Clients\${WV2_CLIENT}" "pv"
  ${EndIf}
  ${If} $0 == "0.0.0.0"
    StrCpy $0 ""
  ${EndIf}
FunctionEnd

Function EnsureWebView2
  Call HasWebView2
  ${If} $0 != ""
    DetailPrint "WebView2 Runtime $0"
    Return
  ${EndIf}
  ; Bundled bootstrapper (optional: build.ps1 copies it if installer\MicrosoftEdgeWebview2Setup.exe exists).
  !if /FileExists "MicrosoftEdgeWebview2Setup.exe"
    InitPluginsDir
    SetOutPath "$PLUGINSDIR"
    File "MicrosoftEdgeWebview2Setup.exe"
    SetOutPath "$INSTDIR"
    DetailPrint "Instalando Microsoft Edge WebView2 Runtime…"
    ExecWait '"$PLUGINSDIR\MicrosoftEdgeWebview2Setup.exe" /silent /install' $1
    Delete "$PLUGINSDIR\MicrosoftEdgeWebview2Setup.exe"
    Call HasWebView2
    ${If} $0 != ""
      Return
    ${EndIf}
  !endif
  MessageBox MB_YESNO|MB_ICONEXCLAMATION "Starlight necesita Microsoft Edge WebView2 Runtime, que no está instalado.$\n$\n¿Abrir la descarga oficial de Microsoft (instalador Evergreen)?" IDNO done
    ExecShell "open" "${WV2_BOOTSTRAPPER_URL}"
  done:
FunctionEnd

; ───────────────────────── install ─────────────────────────

Function .onInit
  ; An older per-user install running? Ask the user to close it and re-check.
  ${Do}
    FindWindow $0 "StarlightWindow"
    ${If} $0 == 0
      ${Break}
    ${EndIf}
    MessageBox MB_OKCANCEL|MB_ICONINFORMATION "Cierra Starlight para continuar." IDOK +2
    Abort
  ${Loop}
FunctionEnd

Section "Starlight" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  ; Launcher, pointer and the side-by-side version folder.
  File "${STAGE}\Starlight.exe"
  File "${STAGE}\current"
  SetOutPath "$INSTDIR\app-${VERSION}"
  File /r "${STAGE}\app-${VERSION}\*.*"
  SetOutPath "$INSTDIR"
  ; Reinstall wins over a pending self-update.
  Delete "$INSTDIR\next"
  Delete "$INSTDIR\blocked"

  Call EnsureWebView2

  WriteUninstaller "$INSTDIR\Uninstall.exe"

  CreateShortCut "$SMPROGRAMS\Starlight.lnk" "$INSTDIR\Starlight.exe" "" "$INSTDIR\Starlight.exe" 0 SW_SHOWNORMAL "" "Starlight"
  ; Note: the shell sets AppUserModelID "Starlight.Browser" at runtime. To stamp
  ; it on the shortcut too (pinning parity), use the WinShell plug-in:
  ;   WinShell::SetLnkAUMI "$SMPROGRAMS\Starlight.lnk" "Starlight.Browser"

  ; Default-browser capabilities (HKCU) — the app writes the exact layout.
  ExecWait '"$INSTDIR\Starlight.exe" --register'

  ; Apps & features (per user).
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "Starlight"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "Starlight"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" '"$INSTDIR\Starlight.exe",0'
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
SectionEnd

Function MakeDefault
  ExecShell "open" "$INSTDIR\Starlight.exe" "--make-default"
FunctionEnd

; ───────────────────────── uninstall ─────────────────────────

Section "un.Starlight" UnSecMain
  SectionIn RO
  ${Do}
    FindWindow $0 "StarlightWindow"
    ${If} $0 == 0
      ${Break}
    ${EndIf}
    MessageBox MB_OKCANCEL|MB_ICONINFORMATION "Cierra Starlight para desinstalarlo." IDOK +2
    Abort
  ${Loop}

  ; Registry (ProgID, StartMenuInternet, RegisteredApplications) + Jump List.
  ExecWait '"$INSTDIR\Starlight.exe" --unregister'

  Delete "$SMPROGRAMS\Starlight.lnk"
  ; RMDir /r does not expand wildcards: remove version folders one by one.
  FindFirst $1 $2 "$INSTDIR\app-*"
  loop:
    StrCmp $2 "" endloop
    RMDir /r "$INSTDIR\$2"
    FindNext $1 $2
    Goto loop
  endloop:
  FindClose $1
  Delete "$INSTDIR\Starlight.exe"
  Delete "$INSTDIR\current"
  Delete "$INSTDIR\previous"
  Delete "$INSTDIR\next"
  Delete "$INSTDIR\blocked"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "${UNINST_KEY}"
SectionEnd

; Unticked by default: profiles, history, sessions and downloaded updates stay.
Section /o "un.Borrar datos (perfiles, historial, sesiones)" UnSecData
  RMDir /r "$LOCALAPPDATA\Starlight"
SectionEnd

!insertmacro MUI_UNFUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${UnSecMain} "Quita Starlight, sus accesos directos y su registro como navegador."
  !insertmacro MUI_DESCRIPTION_TEXT ${UnSecData} "Borra también %LOCALAPPDATA%\Starlight: perfiles, historial, marcadores, sesiones y actualizaciones descargadas."
!insertmacro MUI_UNFUNCTION_DESCRIPTION_END
