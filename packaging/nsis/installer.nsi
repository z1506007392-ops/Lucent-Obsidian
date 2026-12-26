; Airybar: per-user NSIS installer (no admin, no WebView2: the app is one native exe).
; Built by scripts/build-release.ps1, which passes /DVERSION=<x.y.z> /DEXE=<airybar.exe> /DOUTFILE=<setup.exe>.
;
; Switches:  /S         silent
;            /RELAUNCH  start Airybar once installed
;            /UPDATE    what Lucent 2.x's own updater passes (« /P /R /UPDATE /ARGS »): same as /S /RELAUNCH
;            /WIPEDATA  (uninstaller only) also delete the settings, and those of the former names still on the PC
;                       (kept for a former version that is still installed).
;
; Upgrade and uninstall close a running copy with « airybar.exe --quit »: WM_CLOSE to its sentinel, which
; restores the Windows taskbar first, then waits for it, its guardian and its Win key helper to end.
;
; Airybar replaces Lucent Obsidian (this app's former name), Lucent 2.x and WinGloss / WinGlass: once the new exe is in
; place the old app is uninstalled, and a copy of Airybar in another folder is removed. What a former version kept in the
; user's folders is the app's to remove (storage/leftovers.rs): its first start takes the settings over before.

!ifndef VERSION
  !error "pass /DVERSION=x.y.z"
!endif
!ifndef EXE
  !error "pass /DEXE=<path to airybar.exe>"
!endif
!ifndef OUTFILE
  !define OUTFILE "Airybar_${VERSION}_x64-setup.exe"
!endif

!define NAME "Airybar"
!define BIN "airybar.exe"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Airybar"
!define ICON "${__FILEDIR__}\..\..\crates\lucent-app\resources\airybar.ico"

Unicode true
ManifestDPIAware true
ManifestSupportedOS all
RequestExecutionLevel user
SetCompressor /SOLID lzma
Name "${NAME}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\${NAME}"
InstallDirRegKey HKCU "${UNINSTKEY}" "InstallLocation"
BrandingText "${NAME} ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "FileDescription" "${NAME} installer"
VIAddVersionKey "CompanyName" "Airybar"
VIAddVersionKey "LegalCopyright" "MIT"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"
!include "WinVer.nsh"
!include "WordFunc.nsh"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${BIN}"

Var Relaunch
Var DesktopLnk

!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_ICONSTOP "${NAME} needs 64-bit Windows 10 or later." /SD IDOK
    Abort
  ${EndIf}
  ; The pages follow Windows' display language: any Chinese (NSIS matches the primary language, so zh-TW too) gets
  ; Simplified Chinese, everything else English. No language prompt.
  SetRegView 64
  StrCpy $Relaunch 0
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/RELAUNCH" $1
  ${IfNot} ${Errors}
    StrCpy $Relaunch 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    StrCpy $Relaunch 1
    SetSilent silent
  ${EndIf}
FunctionEnd

; $R9: where the app under uninstall key KEY is, without the quotes and the last backslash some installers write.
!macro WHERE KEY
  ReadRegStr $R9 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${KEY}" "InstallLocation"
  StrCpy $R8 $R9 1
  ${If} $R8 == "$\""
    StrCpy $R9 $R9 -1 1
  ${EndIf}
  StrCpy $R8 $R9 1 -1
  ${If} $R8 == "\"
    StrCpy $R9 $R9 -1
  ${EndIf}
!macroend

; The graphics card Windows gives $R9\EXE (dxgi_capture.rs asked for it, or the user chose) goes to the new exe.
!macro MOVEGPU EXE
  ReadRegStr $R7 HKCU "Software\Microsoft\DirectX\UserGpuPreferences" "$R9\${EXE}"
  ${If} $R7 != ""
    DeleteRegValue HKCU "Software\Microsoft\DirectX\UserGpuPreferences" "$R9\${EXE}"
    ReadRegStr $R8 HKCU "Software\Microsoft\DirectX\UserGpuPreferences" "$INSTDIR\${BIN}"
    ${If} $R8 == ""
      WriteRegStr HKCU "Software\Microsoft\DirectX\UserGpuPreferences" "$INSTDIR\${BIN}" "$R7"
    ${EndIf}
  ${EndIf}
!macroend

; Uninstall a per-user former version: KEY is its name in the registry, OLD its name in the menus, EXE its program.
!macro RETIRE KEY OLD EXE
  !insertmacro WHERE "${KEY}"
  ${If} $R9 != ""
    ${If} ${FileExists} "$DESKTOP\${OLD}.lnk"
      StrCpy $DesktopLnk 1
    ${EndIf}
    ${If} $R9 != $INSTDIR
    ${AndIf} ${FileExists} "$R9\uninstall.exe"
      ; _?= makes it run in place, so ExecWait really waits; it then cannot delete itself.
      ExecWait '"$R9\uninstall.exe" /S _?=$R9'
      Delete "$R9\uninstall.exe"
    ${EndIf}
    ; What is left when it was in this same folder, or its uninstaller was gone.
    Delete "$R9\${EXE}"
    ${If} $R9 != $INSTDIR
      RMDir "$R9"
    ${EndIf}
    Delete "$SMPROGRAMS\${OLD}.lnk"
    Delete "$DESKTOP\${OLD}.lnk"
    DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${KEY}"
    !insertmacro MOVEGPU "${EXE}"
  ${EndIf}
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${KEY}"
  ; Task Manager's choice for « LucentObsidian » is the app's to carry over (keep_startup_choice).
  !if "${KEY}" != "LucentObsidian"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "${KEY}"
  !endif
!macroend

; Airybar itself, installed in another folder before. Called before the new one is written to the registry.
Function RetireOtherFolder
  !insertmacro WHERE "Airybar"
  ${If} $R9 == ""
  ${OrIf} $R9 == $INSTDIR
    Return
  ${EndIf}
  ; The same folder can have two names (a short one, a link): a file made here must not show up there.
  FileOpen $0 "$INSTDIR\airybar.here" w
  FileClose $0
  ${If} ${FileExists} "$INSTDIR\airybar.here"
  ${AndIfNot} ${FileExists} "$R9\airybar.here"
    Delete "$R9\${BIN}"
    Delete "$R9\uninstall.exe"
    RMDir "$R9"
    !insertmacro MOVEGPU "${BIN}"
    ; What started the old copy starts this one, also if the app is not opened now.
    ReadRegStr $R7 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Airybar"
    ${If} $R7 != ""
      WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Airybar" "$\"$INSTDIR\${BIN}$\""
    ${EndIf}
    ${If} ${FileExists} "$DESKTOP\${NAME}.lnk"
      StrCpy $DesktopLnk 1
    ${EndIf}
  ${EndIf}
  Delete "$INSTDIR\airybar.here"
FunctionEnd

; The same for the .msi edition, installed for the whole PC: Windows asks for admin rights. Refused, it stays installed
; but no longer starts with the session.
Function RetireMsi
  StrCpy $R1 0
  ${Do}
    EnumRegKey $R2 HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall" $R1
    ${If} $R2 == ""
      ${Break}
    ${EndIf}
    IntOp $R1 $R1 + 1
    ReadRegStr $R3 HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\$R2" "DisplayName"
    ReadRegStr $R4 HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\$R2" "URLInfoAbout"
    StrCpy $R5 $R2 1
    ${If} $R5 == "{"
    ${AndIf} $R4 != ""
      ; The name alone could be somebody else's « Lucent »: the product page must be ours too.
      ${WordFind} "$R4" "github.com/Ayoub-Yone/" "E+1{" $R6
      ${IfNot} ${Errors}
        ${If} $R3 == "Lucent"
        ${OrIf} $R3 == "WinGloss"
        ${OrIf} $R3 == "WinGlass"
          ExecWait 'msiexec.exe /x $R2 /passive /norestart'
          DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "$R3"
          DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "$R3"
        ${EndIf}
      ${EndIf}
      ClearErrors
    ${EndIf}
  ${Loop}
FunctionEnd

; Close whatever copy runs from any folder, former names included. The new exe does it (extracted under its own name, which is what --quit
; matches), so this also works when the installed one is missing or broken.
Function CloseRunning
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File "/oname=${BIN}" "${EXE}"
  nsExec::Exec '"$PLUGINSDIR\${BIN}" --quit'
  Pop $0
  Delete "$PLUGINSDIR\${BIN}"
FunctionEnd

Section "Install"
  Call CloseRunning
  SetOutPath "$INSTDIR"
  ; The exe can stay locked a moment after its process ended (antivirus scan): retry for 5 s before asking.
  StrCpy $1 0
  retry:
    ClearErrors
    SetOverwrite try
    File "${EXE}"
    ${If} ${Errors}
    ${AndIf} $1 < 10
      IntOp $1 $1 + 1
      Sleep 500
      Goto retry
    ${EndIf}
  SetOverwrite on
  ${If} ${Errors}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$INSTDIR\${BIN} is in use. Close ${NAME} and retry." /SD IDCANCEL IDRETRY retry
    Abort
  ${EndIf}

  StrCpy $DesktopLnk 0
  ; Starting with Windows goes on under the new name even if the app is not opened now. The app itself keeps this entry
  ; up to date from its settings.
  ReadRegStr $R6 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "LucentObsidian"
  ${If} ${FileExists} "$DESKTOP\Lucent Obsidian.lnk"
    StrCpy $DesktopLnk 1
  ${EndIf}
  !insertmacro RETIRE "LucentObsidian" "Lucent Obsidian" "lucent-obsidian.exe"
  ; Those of a former version whose entry was gone already; the name is only ever ours.
  Delete "$INSTDIR\lucent-obsidian.exe"
  Delete "$SMPROGRAMS\Lucent Obsidian.lnk"
  Delete "$DESKTOP\Lucent Obsidian.lnk"
  ${If} $R6 != ""
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Airybar" "$\"$INSTDIR\${BIN}$\""
  ${EndIf}
  ; The name alone could be somebody else's « Lucent ».
  ReadRegStr $R5 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Lucent" "Publisher"
  ${If} $R5 == "ayoubyone"
    !insertmacro RETIRE "Lucent" "Lucent" "lucent.exe"
  ${EndIf}
  !insertmacro RETIRE "WinGloss" "WinGloss" "wingloss.exe"
  !insertmacro RETIRE "WinGlass" "WinGlass" "winglass.exe"
  Call RetireMsi
  Call RetireOtherFolder
  ; Lucent 2.x's installer kept its folder here. The .msi edition has « InstallDir » in it, and takes the key along itself.
  ReadRegStr $R5 HKCU "Software\ayoubyone\Lucent" "InstallDir"
  ${If} $R5 == ""
    DeleteRegKey HKCU "Software\ayoubyone\Lucent"
    DeleteRegKey /ifempty HKCU "Software\ayoubyone"
  ${EndIf}
  ; The names Windows showed on their notifications.
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\com.ayoubyone.lucent-obsidian"
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\com.ayoubyone.lucent"
  ; An early name of the native app, never installed under it.
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "LucentOptimized"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "LucentOptimized"

  WriteUninstaller "$INSTDIR\uninstall.exe"
  ; Airybar replaces the taskbar by default: the shortcut starts it with --hide-taskbar (taken only once the dock is
  ; up, given back on every exit; Settings > Taskbar « Keep » leaves Windows' taskbar alone).
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${BIN}" "--hide-taskbar"
  ${If} $DesktopLnk = 1
    CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\${BIN}" "--hide-taskbar"
  ${EndIf}

  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "Publisher" "Airybar"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" "$\"$INSTDIR\${BIN}$\""
  WriteRegStr HKCU "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" "$\"$INSTDIR\uninstall.exe$\""
  WriteRegStr HKCU "${UNINSTKEY}" "QuietUninstallString" "$\"$INSTDIR\uninstall.exe$\" /S"
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTKEY}" "EstimatedSize" $0

  ; The administrator key helper of the former name (Settings > General) is in Program Files: the new one replaces it.
  ; Windows asks for admin rights; never in a silent run, where the app offers it later.
  ${IfNot} ${Silent}
  ${AndIf} ${FileExists} "$PROGRAMFILES64\Lucent Obsidian Keys\*.*"
    ExecShellWait "runas" "$INSTDIR\${BIN}" "--lucent-admin-keys on"
  ${EndIf}

  ${If} $Relaunch = 1
    Exec '"$INSTDIR\${BIN}" --hide-taskbar'
  ${EndIf}
SectionEnd

Function un.onInit
  SetRegView 64
FunctionEnd

Section "Uninstall"
  ${If} ${FileExists} "$INSTDIR\${BIN}"
    nsExec::Exec '"$INSTDIR\${BIN}" --quit'
    Pop $0
  ${EndIf}
  ; The administrator key helper (Settings > General), if it was turned on: Windows asks for admin rights. Never asked in a
  ; silent run.
  ${IfNot} ${Silent}
    ${If} ${FileExists} "$PROGRAMFILES64\Airybar Keys\*.*"
    ${OrIf} ${FileExists} "$PROGRAMFILES64\Lucent Obsidian Keys\*.*"
      ExecShellWait "runas" "$INSTDIR\${BIN}" "--lucent-admin-keys off"
    ${EndIf}
  ${EndIf}
  Delete "$INSTDIR\${BIN}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  Delete "$DESKTOP\${NAME}.lnk"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Airybar"
  DeleteRegKey HKCU "${UNINSTKEY}"
  ; The graphics card asked for this exe (dxgi_capture.rs).
  DeleteRegValue HKCU "Software\Microsoft\DirectX\UserGpuPreferences" "$INSTDIR\${BIN}"

  ; Settings, widgets and the taskbar state stay unless asked: an uninstall is not a reset. A former version's
  ; folder is kept while that one is installed.
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/WIPEDATA" $1
  ${IfNot} ${Errors}
    RMDir /r "$APPDATA\airybar"
    ReadRegStr $2 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LucentObsidian" "InstallLocation"
    ${If} $2 == ""
      RMDir /r "$APPDATA\lucent-obsidian"
    ${EndIf}
    ReadRegStr $2 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Lucent" "InstallLocation"
    ${If} $2 == ""
      RMDir /r "$APPDATA\lucent"
    ${EndIf}
  ${EndIf}
SectionEnd
