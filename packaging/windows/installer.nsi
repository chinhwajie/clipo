Unicode True
!include "MUI2.nsh"
!include "x64.nsh"

Name "Clipo"
OutFile "${OUTPUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\Clipo"
InstallDirRegKey HKCU "Software\Clipo" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define MUI_ICON "clipo.ico"
!define MUI_UNICON "clipo.ico"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Clipo"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
    ${IfNot} ${RunningX64}
        MessageBox MB_ICONSTOP "Clipo requires 64-bit Windows."
        Abort
    ${EndIf}
FunctionEnd

Section "Clipo"
    SetOutPath "$INSTDIR"
    File /oname=Clipo.exe "${APP_BINARY}"
    File "clipo.ico"
    File /oname=LICENSE.txt "..\..\LICENSE"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortCut "$SMPROGRAMS\Clipo.lnk" "$INSTDIR\Clipo.exe" "" "$INSTDIR\clipo.ico"
    WriteRegStr HKCU "Software\Clipo" "InstallDir" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Clipo"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${APP_VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\clipo.ico"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    Delete "$SMPROGRAMS\Clipo.lnk"
    Delete "$INSTDIR\Clipo.exe"
    Delete "$INSTDIR\clipo.ico"
    Delete "$INSTDIR\LICENSE.txt"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
    DeleteRegValue HKCU "Software\Clipo" "InstallDir"
    DeleteRegKey /ifempty HKCU "Software\Clipo"
SectionEnd
