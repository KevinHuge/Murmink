Unicode True
!include "MUI2.nsh"
!include "x64.nsh"
Name "Murmink"
OutFile "setup.exe"
InstallDir "$LOCALAPPDATA\Programs\Murmink"
RequestExecutionLevel user
SetCompressor /SOLID lzma
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Murmink"
VIAddVersionKey "FileDescription" "Murmink Setup"
VIAddVersionKey "LegalCopyright" "Murmink contributors"
VIAddVersionKey "FileVersion" "${VERSION}"
!define MUI_ICON "icon.ico"
!define MUI_UNICON "icon.ico"
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\org.voiceinput.desktop"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "Murmink requires 64-bit Windows."
    Abort
  ${EndIf}
FunctionEnd

Section "Murmink"
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File "voice-asr.exe"
  File "voice-input.exe"
  File "LICENSE"
  File "NOTICES.txt"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortCut "$SMPROGRAMS\Murmink.lnk" "$INSTDIR\voice-input.exe"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "Murmink"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\voice-input.exe"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  Delete "$SMPROGRAMS\Murmink.lnk"
  Delete "$INSTDIR\voice-input.exe"
  Delete "$INSTDIR\voice-asr.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\NOTICES.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd
