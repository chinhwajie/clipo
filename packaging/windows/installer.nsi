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
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define STARTUP_APPROVED_KEY "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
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
    File "clipo.ico"
    File /oname=LICENSE.txt "..\..\LICENSE"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortCut "$SMPROGRAMS\Clipo.lnk" "$INSTDIR\Clipo.exe" "" "$INSTDIR\clipo.ico"

    # Write the new executable before moving the running copy out of the way.
    # Keep the previous executable until the new version can start.
    ClearErrors
    File /oname=Clipo.exe.new "${APP_BINARY}"
    IfErrors update_failed
    IfFileExists "$INSTDIR\Clipo.exe" have_executable
    IfFileExists "$INSTDIR\Clipo.exe.old" restore_executable replace_executable
restore_executable:
    Rename "$INSTDIR\Clipo.exe.old" "$INSTDIR\Clipo.exe"
    IfErrors update_failed
have_executable:
    Delete "$INSTDIR\Clipo.exe.old"
    ClearErrors
    Rename "$INSTDIR\Clipo.exe" "$INSTDIR\Clipo.exe.old"
    IfErrors update_failed
replace_executable:
    Rename "$INSTDIR\Clipo.exe.new" "$INSTDIR\Clipo.exe"
    IfErrors rollback

    WriteRegStr HKCU "Software\Clipo" "InstallDir" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Clipo"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${APP_VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\clipo.ico"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
    Goto done

rollback:
    Rename "$INSTDIR\Clipo.exe.old" "$INSTDIR\Clipo.exe"
update_failed:
    Delete "$INSTDIR\Clipo.exe.new"
    SetErrorLevel 1
    MessageBox MB_ICONSTOP "Clipo could not replace the application executable." /SD IDOK
    Abort
done:
SectionEnd

Section "Uninstall"
    DeleteRegValue HKCU "${RUN_KEY}" "Clipo"
    DeleteRegValue HKCU "${STARTUP_APPROVED_KEY}" "Clipo"
    Delete "$SMPROGRAMS\Clipo.lnk"
    Delete "$INSTDIR\Clipo.exe"
    Delete "$INSTDIR\Clipo.exe.old"
    Delete "$INSTDIR\clipo.ico"
    Delete "$INSTDIR\LICENSE.txt"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
    DeleteRegValue HKCU "Software\Clipo" "InstallDir"
    DeleteRegKey /ifempty HKCU "Software\Clipo"
SectionEnd
