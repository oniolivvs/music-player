; Windows NSIS installer for Music Player Native (Rust, egui + glow, zero WebView2).
; Installs in-place over the previous Tauri path (`$LOCALAPPDATA\MusicPlayer`) with
; identical Uninstall key & AppUserModelID (`com.oniolivvs.musicplayer`).
; User data in `%APPDATA%\com.oniolivvs.musicplayer` is NEVER touched.
; Flags: /P passive progress, /R relaunch after install, /UPDATE preserve existing shortcuts, /S silent.

Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!ifndef VERSION
  !error "VERSION missing (-DVERSION=x.y.z)"
!endif
!ifndef SOURCE
  !define SOURCE "..\target\release"
!endif
!ifndef OUTDIR
  !define OUTDIR "..\target\release"
!endif
!ifndef BUNDLE_BIN
  !define BUNDLE_BIN "..\vendor\bin"
!endif

!define DISPLAY "Music Player"
!define EXE "music-player.exe"
!define IDENT "com.oniolivvs.musicplayer"
!ifdef TEST
  !define PRODUCT "MusicPlayer-installtest"
  !define SHORTCUTS "$INSTDIR\shortcuts"
  !define DESKTOP_DIR "$INSTDIR\shortcuts"
  InstallDir "$TEMP\MusicPlayer-installtest"
!else
  !define PRODUCT "MusicPlayer"
  !define SHORTCUTS "$SMPROGRAMS"
  !define DESKTOP_DIR "$DESKTOP"
  InstallDir "$LOCALAPPDATA\MusicPlayer"
!endif
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}"

Name "${DISPLAY}"
OutFile "${OUTDIR}\MusicPlayer_${VERSION}_x64-setup.exe"
BrandingText "${DISPLAY} ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${DISPLAY}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "${DISPLAY} ${VERSION} (Native Windows)"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 oniolivvs"

!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "MUI2.nsh"
!include "Win\COM.nsh"
!include "Win\Propkey.nsh"

!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"

Var Passive
Var Relaunch
Var Update

!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipWhenPassive
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "French"

Function SkipWhenPassive
  ${If} $Passive == 1
    Abort
  ${EndIf}
FunctionEnd

Function .onInit
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/P" $R1
  ${IfNot} ${Errors}
    StrCpy $Passive 1
    SetAutoClose true
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/R" $R1
  ${IfNot} ${Errors}
    StrCpy $Relaunch 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/UPDATE" $R1
  ${IfNot} ${Errors}
    StrCpy $Update 1
  ${EndIf}
FunctionEnd

!macro CloseApp
  StrCpy $R2 0
  ${Do}
    nsExec::ExecToStack 'cmd /c tasklist /FI "IMAGENAME eq ${EXE}" /NH | find /I "${EXE}"'
    Pop $R0
    Pop $R1
    ${If} $R0 != 0
      ${Break}
    ${EndIf}
    ${If} $R2 >= 20
      nsExec::Exec 'taskkill /IM ${EXE} /F'
      Pop $R0
      Sleep 600
      ${Break}
    ${EndIf}
    IntOp $R2 $R2 + 1
    Sleep 250
  ${Loop}
!macroend

!macro Shortcut path
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
  ${If} $0 P<> 0
    ${IShellLink::SetPath} $0 '("$INSTDIR\${EXE}").r1'
    ${IShellLink::SetWorkingDirectory} $0 '("$INSTDIR").r1'
    ${IShellLink::SetIconLocation} $0 '("$INSTDIR\${EXE}",0).r1'
    ${IShellLink::SetDescription} $0 '("${DISPLAY}").r1'
    ${IUnknown::QueryInterface} $0 '("${IID_IPropertyStore}",.r1)'
    ${If} $1 P<> 0
      System::Call '*(&w64 "${IDENT}")p.r4'
      System::Call '*${SYSSTRUCT_PROPERTYKEY}(${PKEY_AppUserModel_ID})p.r2'
      System::Call '*${SYSSTRUCT_PROPVARIANT}(${VT_LPWSTR},,p r4)p.r3'
      ${IPropertyStore::SetValue} $1 '($2,$3)'
      ${IPropertyStore::Commit} $1 ""
      System::Free $2
      System::Free $3
      System::Free $4
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
    ${If} $1 P<> 0
      ${IPersistFile::Save} $1 '("${path}",1)'
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
!macroend

Section "Install"
  !insertmacro CloseApp
  SetOutPath "$INSTDIR"
  File "${SOURCE}\${EXE}"
  File "..\assets\icon.png"
  SetOutPath "$INSTDIR\bin"
  File "${BUNDLE_BIN}\ffmpeg.exe"
  File "${BUNDLE_BIN}\ffprobe.exe"
  File "${BUNDLE_BIN}\yt-dlp.exe"
  File /nonfatal "${BUNDLE_BIN}\*.dll"
  File /nonfatal "${BUNDLE_BIN}\FFMPEG-LICENSE.txt"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" '"$INSTDIR\${EXE}"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "oniolivvs"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" '"$INSTDIR"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "MainBinaryName" "${EXE}"
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0

  CreateDirectory "${SHORTCUTS}"
  !insertmacro Shortcut "${SHORTCUTS}\${PRODUCT}.lnk"
  ${If} $Update != 1
  ${OrIf} ${FileExists} "${DESKTOP_DIR}\${PRODUCT}.lnk"
    !insertmacro Shortcut "${DESKTOP_DIR}\${PRODUCT}.lnk"
  ${EndIf}
  !ifndef TEST
    WriteRegStr HKCU "Software\Classes\AppUserModelId\${IDENT}" "DisplayName" "${DISPLAY}"
    WriteRegStr HKCU "Software\Classes\AppUserModelId\${IDENT}" "IconUri" "$INSTDIR\icon.png"
    System::Call 'shell32::SHChangeNotify(i 0x00002000, i 0x0005, w "$INSTDIR\${EXE}", i 0)'
    System::Call 'shell32::SHChangeNotify(i 0x00002000, i 0x0005, w "${SHORTCUTS}\${PRODUCT}.lnk", i 0)'
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
  !endif
  ${If} $Relaunch == 1
    Exec '"$INSTDIR\${EXE}"'
  ${EndIf}
SectionEnd

Section "Uninstall"
  !insertmacro CloseApp
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\icon.png"
  Delete "$INSTDIR\bin\ffmpeg.exe"
  Delete "$INSTDIR\bin\ffprobe.exe"
  Delete "$INSTDIR\bin\yt-dlp.exe"
  Delete "$INSTDIR\bin\*.dll"
  Delete "$INSTDIR\bin\FFMPEG-LICENSE.txt"
  RMDir "$INSTDIR\bin"
  Delete "${SHORTCUTS}\${PRODUCT}.lnk"
  Delete "${DESKTOP_DIR}\${PRODUCT}.lnk"
  !ifdef TEST
    RMDir "${SHORTCUTS}"
  !else
    DeleteRegKey HKCU "Software\Classes\AppUserModelId\${IDENT}"
  !endif
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
