; The installer of every FoolMoon app but the launcher (which has Tauri's). Per user, no
; administrator needed, into %LOCALAPPDATA%\FoolMoon\<app>. kit/pack.mjs calls it with:
;
;   ID       the app's id in apps.json and in its named events   moonfiles
;   NAME     the name people see                                 MoonFiles
;   VERSION  1.3.0
;   EXE      the program a shortcut opens                        moonfiles.exe
;   DIR      its folder under %LOCALAPPDATA%\FoolMoon            MoonFiles
;   PAYLOAD  the folder whose content is installed
;   OUT      the installer to write
;   KIT      this folder
;   REPO     the page its source is at
;   LEGAL    (optional) the licence text to show, for a licence that asks for it
;
; /S no window · /R open the app when done · /NOSHORTCUT no Start menu entry
;
; A running app is asked to close (the Local\FoolMoon.<id>.quit event, crates/foolmoon-core call.rs)
; and waited for. It is never ended: with unsaved work in it the installer stops instead.
; The app is called with --leave before it is removed, to take back what it set in Windows.

Unicode true
ManifestDPIAware true
ManifestSupportedOS all
RequestExecutionLevel user
SetCompressor /SOLID lzma
!include MUI2.nsh
!include FileFunc.nsh
!include LogicLib.nsh
!include x64.nsh
!include WinVer.nsh

Name "${NAME}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\FoolMoon\${DIR}"
BrandingText " "
ShowInstDetails nevershow
ShowUninstDetails nevershow
SpaceTexts none
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\FoolMoon.${ID}"
VIProductVersion "${VERSION4}"
VIAddVersionKey ProductName "${NAME}"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey FileDescription "${NAME} setup"
VIAddVersionKey CompanyName "FoolMoon"
VIAddVersionKey LegalCopyright "${LICENSE}"

!define MUI_ICON "${KIT}\setup.ico"
!define MUI_UNICON "${KIT}\setup.ico"
!define MUI_BGCOLOR 161113
!define MUI_TEXTCOLOR F3ECE8
!define MUI_WELCOMEFINISHPAGE_BITMAP "${KIT}\side.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "${KIT}\side.bmp"
!define MUI_WELCOMEPAGE_TITLE "$(hello)"
!define MUI_WELCOMEPAGE_TEXT "$(about)"
!define MUI_FINISHPAGE_TITLE "$(ready)"
!define MUI_FINISHPAGE_TEXT "$(readyText)"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "$(openIt)"
!define MUI_FINISHPAGE_NOREBOOTSUPPORT
!define MUI_INSTFILESPAGE_COLORS "F3ECE8 161113"
!define MUI_INSTFILESPAGE_PROGRESSBAR "smooth"
!define MUI_PAGE_HEADER_TEXT "${NAME}"
!define MUI_PAGE_HEADER_SUBTEXT " "

!insertmacro MUI_PAGE_WELCOME
!ifdef LEGAL
  !insertmacro MUI_PAGE_LICENSE "${LEGAL}"
!endif
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Turkish"

LangString hello ${LANG_ENGLISH} "${NAME}"
LangString hello ${LANG_TURKISH} "${NAME}"
LangString about ${LANG_ENGLISH} "Version ${VERSION}$\r$\n$\r$\nIt is installed for you alone, so Windows asks for no administrator. Your settings and files stay where they are, now and if you remove it.$\r$\n$\r$\nFoolMoon updates it from its Apps page."
LangString about ${LANG_TURKISH} "Sürüm ${VERSION}$\r$\n$\r$\nYalnızca senin için kurulur; Windows yönetici izni istemez. Ayarların ve dosyaların şimdi de, kaldırırsan da yerinde kalır.$\r$\n$\r$\nFoolMoon onu Uygulamalar sayfasından günceller."
LangString ready ${LANG_ENGLISH} "${NAME} is ready"
LangString ready ${LANG_TURKISH} "${NAME} hazır"
LangString readyText ${LANG_ENGLISH} "It is in the Start menu."
LangString readyText ${LANG_TURKISH} "Başlat menüsünde bulabilirsin."
LangString openIt ${LANG_ENGLISH} "Open it now"
LangString openIt ${LANG_TURKISH} "Şimdi aç"
LangString busy ${LANG_ENGLISH} "${NAME} is still open. Save your work and close it, then try again."
LangString busy ${LANG_TURKISH} "${NAME} hâlâ açık. İşini kaydedip kapat, sonra yeniden dene."
LangString old ${LANG_ENGLISH} "${NAME} needs 64-bit Windows 10 or later."
LangString old ${LANG_TURKISH} "${NAME} için 64 bit Windows 10 ya da sonrası gerekiyor."

; Leaves 1 in $R9 when the app's program cannot be written, which is so while it runs
!macro LOCKED un
Function ${un}Locked
  StrCpy $R9 0
  ${If} ${FileExists} "$INSTDIR\${EXE}"
    ClearErrors
    FileOpen $R8 "$INSTDIR\${EXE}" a
    ${If} ${Errors}
      StrCpy $R9 1
    ${Else}
      FileClose $R8
    ${EndIf}
  ${EndIf}
FunctionEnd

Function ${un}AskToClose
  System::Call 'kernel32::OpenEventW(i 2, i 0, w "Local\FoolMoon.${ID}.quit") p .r0'
  ${If} $0 P<> 0
    System::Call 'kernel32::SetEvent(p r0)'
    System::Call 'kernel32::CloseHandle(p r0)'
  ${EndIf}
  ; ten seconds, looked at four times a second
  ${For} $R7 1 40
    Call ${un}Locked
    ${If} $R9 = 0
      ${Break}
    ${EndIf}
    Sleep 250
  ${Next}
FunctionEnd

Function ${un}Closed
  again:
  Call ${un}Locked
  ${If} $R9 = 0
    Return
  ${EndIf}
  Call ${un}AskToClose
  ${If} $R9 = 0
    Return
  ${EndIf}
  IfSilent give_up
  MessageBox MB_RETRYCANCEL|MB_ICONINFORMATION "$(busy)" IDRETRY again
  give_up:
  SetErrorLevel 5
  Quit
FunctionEnd
!macroend
!insertmacro LOCKED ""
!insertmacro LOCKED "un."

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "$(old)" /SD IDOK
    SetErrorLevel 6
    Quit
  ${EndIf}
  SetShellVarContext current
FunctionEnd

Function un.onInit
  SetShellVarContext current
FunctionEnd

Section
  Call Closed
  SetOutPath "$INSTDIR"
  ; what an older version left that this one no longer has
  ${If} ${FileExists} "$INSTDIR\files.txt"
    ClearErrors
    FileOpen $1 "$INSTDIR\files.txt" r
    ${DoUntil} ${Errors}
      FileReadUTF16LE $1 $2
      ${IfNot} ${Errors}
        ${TrimNewLines} $2 $2
        ${If} $2 != ""
          Delete "$INSTDIR\$2"
        ${EndIf}
      ${EndIf}
    ${Loop}
    FileClose $1
  ${EndIf}
  Delete "$INSTDIR\uninstall.cmd"
  ClearErrors
  SetOverwrite try
  File /r "${PAYLOAD}\*"
  ${If} ${Errors}
    SetErrorLevel 7
    Abort
  ${EndIf}
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegStr HKCU "${KEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "Publisher" "FoolMoon"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "URLInfoAbout" "${REPO}"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" $0
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1

  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/NOSHORTCUT" $1
  ${If} ${Errors}
    CreateDirectory "$SMPROGRAMS\FoolMoon"
    CreateShortcut "$SMPROGRAMS\FoolMoon\${NAME}.lnk" "$INSTDIR\${EXE}"
  ${EndIf}
  ClearErrors
  ${GetOptions} $0 "/R" $1
  ${IfNot} ${Errors}
    Exec '"$INSTDIR\${EXE}"'
  ${EndIf}
  ClearErrors
SectionEnd

Section Uninstall
  Call un.Closed
  ; the app takes back what it set in Windows: file types, start-up, its line in apps.json
  nsExec::Exec /TIMEOUT=20000 '"$INSTDIR\${EXE}" --leave'
  Pop $0
  DeleteRegKey HKCU "${KEY}"
  Delete "$SMPROGRAMS\FoolMoon\${NAME}.lnk"
  RMDir "$SMPROGRAMS\FoolMoon"
  Delete "$DESKTOP\${NAME}.lnk"
  ClearErrors
  FileOpen $1 "$INSTDIR\files.txt" r
  ${DoUntil} ${Errors}
    FileReadUTF16LE $1 $2
    ${IfNot} ${Errors}
      ${TrimNewLines} $2 $2
      ${If} $2 != ""
        Delete "$INSTDIR\$2"
      ${EndIf}
    ${EndIf}
  ${Loop}
  FileClose $1
  ClearErrors
  ; folders from the deepest up; one with something of the user's in it stays
  FileOpen $1 "$INSTDIR\folders.txt" r
  ${DoUntil} ${Errors}
    FileReadUTF16LE $1 $2
    ${IfNot} ${Errors}
      ${TrimNewLines} $2 $2
      ${If} $2 != ""
        RMDir "$INSTDIR\$2"
      ${EndIf}
    ${EndIf}
  ${Loop}
  FileClose $1
  Delete "$INSTDIR\files.txt"
  Delete "$INSTDIR\folders.txt"
  Delete "$INSTDIR\uninstall.exe"
  SetOutPath "$TEMP"
  RMDir "$INSTDIR"
  ClearErrors
SectionEnd
