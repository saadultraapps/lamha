; Lamha installer (built natively with makensis)
Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
SetCompressorDictSize 64
!include "MUI2.nsh"
!include "FileFunc.nsh"

!define APPNAME "Lamha"
!define APPVER "2.9.0"
!define SRC "..\dist"
!define UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Lamha"
!define OLDKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Lakta"

Name "Lamha - لمحة"
OutFile "..\out\Lamha-Setup-${APPVER}.exe"
InstallDir "$LOCALAPPDATA\Programs\Lamha"
InstallDirRegKey HKCU "Software\Lamha" "InstallDir"
RequestExecutionLevel user
BrandingText "Lamha ${APPVER} - Saad Mahmoud"

VIProductVersion "${APPVER}.0"
VIAddVersionKey /LANG=1033 "ProductName" "Lamha"
VIAddVersionKey /LANG=1033 "CompanyName" "Saad Mahmoud"
VIAddVersionKey /LANG=1033 "FileDescription" "Lamha Setup"
VIAddVersionKey /LANG=1033 "FileVersion" "${APPVER}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${APPVER}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "(c) 2026 Saad Mahmoud"
VIAddVersionKey /LANG=1033 "Comments" "Developer: Saad Mahmoud, simplemason.sm@gmail.com"

!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\Lamha.exe"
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
  !insertmacro MUI_LANGDLL_DISPLAY
FunctionEnd
Function un.onInit
  !insertmacro MUI_UNGETLANGUAGE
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
  SetOutPath "$INSTDIR"
  File "${SRC}\Lamha.exe"
  WriteUninstaller "$INSTDIR\Uninstall Lamha.exe"
  CreateShortcut "$SMPROGRAMS\Lamha - لمحة.lnk" "$INSTDIR\Lamha.exe" "" "$INSTDIR\Lamha.exe" 0
  CreateShortcut "$DESKTOP\Lamha - لمحة.lnk" "$INSTDIR\Lamha.exe" "" "$INSTDIR\Lamha.exe" 0
  WriteRegStr HKCU "Software\Lamha" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNKEY}" "DisplayName" "Lamha - لمحة"
  WriteRegStr HKCU "${UNKEY}" "DisplayVersion" "${APPVER}"
  WriteRegStr HKCU "${UNKEY}" "Publisher" "Saad Mahmoud"
  WriteRegStr HKCU "${UNKEY}" "Contact" "simplemason.sm@gmail.com"
  WriteRegStr HKCU "${UNKEY}" "DisplayIcon" "$INSTDIR\Lamha.exe"
  WriteRegStr HKCU "${UNKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNKEY}" "UninstallString" '"$INSTDIR\Uninstall Lamha.exe"'
  WriteRegDWORD HKCU "${UNKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNKEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNKEY}" "EstimatedSize" $0
SectionEnd

Section "Uninstall"
  nsExec::Exec 'taskkill /F /IM Lamha.exe'
  Sleep 600
  Delete "$SMPROGRAMS\Lamha - لمحة.lnk"
  Delete "$DESKTOP\Lamha - لمحة.lnk"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Lamha"
  DeleteRegKey HKCU "${UNKEY}"
  DeleteRegKey HKCU "Software\Lamha"
  RMDir /r "$INSTDIR"
SectionEnd
