; Lamha installer (built natively with makensis)
Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
SetCompressorDictSize 64
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"

!define APPNAME "Lamha"
!define APPVER "2.12.0"
!define SRC "..\dist"
; makensis -DWIN7 installer.nsi builds the Windows 7 installer from dist\Lamha-Win7.exe
!ifdef WIN7
  !define EXENAME "Lamha-Win7.exe"
  !define OUTNAME "Lamha-Win7-Setup"
!else
  !define EXENAME "Lamha.exe"
  !define OUTNAME "Lamha-Setup"
!endif
!define UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Lamha"
!define OLDKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Lakta"

Name "Lamha - لمحة"
OutFile "..\out\${OUTNAME}-${APPVER}.exe"
; for every user of the computer, in Program Files, unless the folder is changed on the folder page
InstallDir "$PROGRAMFILES64\Lamha"
InstallDirRegKey HKLM "Software\Lamha" "InstallDir"
RequestExecutionLevel admin
BrandingText "Lamha ${APPVER} - Saad Mahmoud"

VIProductVersion "${APPVER}.0"
VIAddVersionKey /LANG=1033 "ProductName" "Lamha"
VIAddVersionKey /LANG=1033 "CompanyName" "Saad Mahmoud"
VIAddVersionKey /LANG=1033 "FileDescription" "Lamha Setup"
VIAddVersionKey /LANG=1033 "FileVersion" "${APPVER}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${APPVER}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "(c) 2026-2027 Saad Mahmoud"
VIAddVersionKey /LANG=1033 "Comments" "Developer: Saad Mahmoud, simplemason.sm@gmail.com"

!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_ABORTWARNING
; the installer runs as administrator: start Lamha through Explorer so it runs as the normal user
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION StartLamha
!define MUI_LANGDLL_ALLLANGUAGES

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Arabic"
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_RESERVEFILE_LANGDLL

Function .onInit
  SetRegView 64
  ${If} ${RunningX64}
  ${Else}
    MessageBox MB_ICONSTOP "Lamha needs 64-bit Windows."
    Abort
  ${EndIf}
  !insertmacro MUI_LANGDLL_DISPLAY
FunctionEnd
Function un.onInit
  SetRegView 64
  !insertmacro MUI_UNGETLANGUAGE
FunctionEnd
Function StartLamha
  Exec '"$WINDIR\explorer.exe" "$INSTDIR\Lamha.exe"'
FunctionEnd

Section "Lamha" SecMain
  ; close a running copy (it may be sitting in the tray), including the one from before the rename
  nsExec::Exec 'taskkill /F /IM Lamha.exe'
  nsExec::Exec 'taskkill /F /IM Lakta.exe'
  Sleep 600
  ; the app was called Lakta before: take the old copy away (its settings are copied over by the app)
  Delete "$SMPROGRAMS\Lakta.lnk"
  Delete "$DESKTOP\Lakta.lnk"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "com.saad.lakta"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Lakta"
  DeleteRegKey HKCU "${OLDKEY}"
  DeleteRegKey HKCU "Software\Lakta"
  RMDir /r "$LOCALAPPDATA\Programs\Lakta"
  ; versions up to 2.9.0 were installed for this user only, in AppData: take that copy away (settings stay in AppData\Roaming\Lamha)
  ReadRegStr $1 HKCU "Software\Lamha" "InstallDir"
  ${If} $1 != ""
  ${AndIf} $1 != "$INSTDIR"
    Delete "$1\Lamha.exe"
    Delete "$1\Lamha.old.exe"
    Delete "$1\Lamha.new.exe"
    Delete "$1\Uninstall Lamha.exe"
    RMDir "$1"
  ${EndIf}
  RMDir /r "$LOCALAPPDATA\Programs\Lamha"
  DeleteRegKey HKCU "${UNKEY}"
  DeleteRegKey HKCU "Software\Lamha"
  Delete "$SMPROGRAMS\Lamha - لمحة.lnk"
  Delete "$DESKTOP\Lamha - لمحة.lnk"
  ; start with Windows from the new place (the app writes this itself too)
  ReadRegStr $1 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Lamha"
  ${If} $1 != ""
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Lamha" '"$INSTDIR\Lamha.exe" --hidden'
  ${EndIf}
  SetShellVarContext all
  Delete "$INSTDIR\Lamha.old.exe"
  SetOutPath "$INSTDIR"
  File "/oname=Lamha.exe" "${SRC}\${EXENAME}"
  WriteUninstaller "$INSTDIR\Uninstall Lamha.exe"
  CreateShortcut "$SMPROGRAMS\Lamha - لمحة.lnk" "$INSTDIR\Lamha.exe" "" "$INSTDIR\Lamha.exe" 0
  CreateShortcut "$DESKTOP\Lamha - لمحة.lnk" "$INSTDIR\Lamha.exe" "" "$INSTDIR\Lamha.exe" 0
  WriteRegStr HKLM "Software\Lamha" "InstallDir" "$INSTDIR"
  WriteRegStr HKLM "${UNKEY}" "DisplayName" "Lamha - لمحة"
  WriteRegStr HKLM "${UNKEY}" "DisplayVersion" "${APPVER}"
  WriteRegStr HKLM "${UNKEY}" "Publisher" "Saad Mahmoud"
  WriteRegStr HKLM "${UNKEY}" "Contact" "simplemason.sm@gmail.com"
  WriteRegStr HKLM "${UNKEY}" "DisplayIcon" "$INSTDIR\Lamha.exe"
  WriteRegStr HKLM "${UNKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${UNKEY}" "UninstallString" '"$INSTDIR\Uninstall Lamha.exe"'
  WriteRegDWORD HKLM "${UNKEY}" "NoModify" 1
  WriteRegDWORD HKLM "${UNKEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKLM "${UNKEY}" "EstimatedSize" $0
SectionEnd

Section "Uninstall"
  nsExec::Exec 'taskkill /F /IM Lamha.exe'
  Sleep 600
  Delete "$INSTDIR\Lamha.old.exe"
  Delete "$INSTDIR\Lamha.new.exe"
  SetShellVarContext all
  Delete "$SMPROGRAMS\Lamha - لمحة.lnk"
  Delete "$DESKTOP\Lamha - لمحة.lnk"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Lamha"
  DeleteRegKey HKLM "${UNKEY}"
  DeleteRegKey HKLM "Software\Lamha"
  RMDir /r "$INSTDIR"
SectionEnd
