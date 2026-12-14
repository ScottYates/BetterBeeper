; The installer for Better Beeper Rust, the Rust version of the app.
;
; It installs for the current user, beside the Electron app and under its
; own name and id, so the two never share a folder, a shortcut or an entry
; in "Installed apps". It asks for no administrator rights.
;
; A newer version installs over the older one without removing it first.
; Removing first would delete the Start menu shortcut, and Windows drops a
; taskbar pin with the shortcut it was made from.
;
; The app's own data (settings, history, the sign-in) is in another folder
; and is not touched here, not by an update and not by the uninstaller.
;
; Built by the release workflow:
;   makensis -DVERSION=2.0.0-rc.39 -DVERSION_QUAD=2.0.0.39
;            -DSOURCE_EXE=<path> -DICON=<path> -DOUTPUT=<path> installer.nsi
;
; Switches of the finished installer:
;   /S          install without showing anything
;   /D=<path>   the folder to install into (must be the last switch, and
;               without quotes)
;   /RUN        start the app when a silent install is done
;
; The app's own updater runs this installer with /S and /D= and starts
; the app itself.

Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"

!define PRODUCT "Better Beeper Rust"
!define APP_ID "com.yates.better-beeper.rust"
!define EXE "Better Beeper Rust.exe"
!define UNINSTALLER "Uninstall Better Beeper Rust.exe"
!define PUBLISHER "Scott Yates"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}"
; Where Windows keeps the name it shows for the app's notifications. The
; app writes it when it starts; the uninstaller takes it away.
!define APP_ID_KEY "Software\Classes\AppUserModelId\${APP_ID}"

Name "${PRODUCT}"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\${PRODUCT}"
; An update goes where the app already is.
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"

VIProductVersion "${VERSION_QUAD}"
VIAddVersionKey "ProductName" "${PRODUCT}"
VIAddVersionKey "FileDescription" "${PRODUCT} Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright 2026 ${PUBLISHER}"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"

!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; ---------------------------------------------------------------------------
; Waits until the app's file can be written, which is when the app is not
; running. The updater starts the installer while the app is closing. $0 is
; the file. A silent install waits about thirty seconds and then gives up
; with exit code 2. A shown one asks at once.
; ---------------------------------------------------------------------------
!macro WaitUntilFree un
Function ${un}WaitUntilFree
  StrCpy $R1 0
  ${Do}
    ${IfNot} ${FileExists} "$0"
      ${ExitDo}
    ${EndIf}
    ClearErrors
    FileOpen $R0 "$0" a
    ${IfNot} ${Errors}
      FileClose $R0
      ${ExitDo}
    ${EndIf}
    ${If} ${Silent}
      IntOp $R1 $R1 + 1
      ${If} $R1 > 60
        SetErrorLevel 2
        Abort "${PRODUCT} is still running."
      ${EndIf}
      Sleep 500
    ${Else}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION \
        "${PRODUCT} is running. Close it, then choose Retry." \
        IDRETRY again
      Abort "${PRODUCT} is still running."
      again:
    ${EndIf}
  ${Loop}
FunctionEnd
!macroend
!insertmacro WaitUntilFree ""
!insertmacro WaitUntilFree "un."

; ---------------------------------------------------------------------------
; Writes the app's id into a shortcut. Windows groups a window with the
; shortcut that has the same id, so the pinned shortcut and the running app
; are one button on the taskbar, and it names notifications by it.
; $0 is the shortcut's path. A failure leaves a working shortcut without
; the id and is not reported.
; ---------------------------------------------------------------------------
!define CLSID_ShellLink "{00021401-0000-0000-C000-000000000046}"
!define IID_IShellLinkW "{000214F9-0000-0000-C000-000000000046}"
!define IID_IPersistFile "{0000010B-0000-0000-C000-000000000046}"
!define IID_IPropertyStore "{886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99}"
; System.AppUserModel.ID
!define PKEY_AppUserModel_ID_FMTID "{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}"
!define PKEY_AppUserModel_ID_PID 5

Function SetShortcutAppId
  ; $1 the link, $2 its file interface, $3 its property store, $4 results,
  ; $5 the key, $6 the value.
  System::Call 'ole32::CoCreateInstance(g "${CLSID_ShellLink}", p 0, i 1, g "${IID_IShellLinkW}", *p .r1) i .r4'
  ${If} $4 <> 0
    Return
  ${EndIf}
  ; IUnknown::QueryInterface is entry 0 of every interface.
  System::Call '$1->0(g "${IID_IPersistFile}", *p .r2) i .r4'
  ${If} $4 = 0
    ; IPersistFile::Load(path, STGM_READWRITE)
    System::Call '$2->5(w r0, i 2) i .r4'
    ${If} $4 = 0
      System::Call '$1->0(g "${IID_IPropertyStore}", *p .r3) i .r4'
      ${If} $4 = 0
        ; PROPERTYKEY: the format id, then the property's number.
        System::Call '*(&g16 "${PKEY_AppUserModel_ID_FMTID}", i ${PKEY_AppUserModel_ID_PID}) p .r5'
        ; PROPVARIANT holding a string: type 31 (VT_LPWSTR), three unused
        ; words, then the pointer to the text.
        System::Call '*(&i2 31, &i2 0, &i2 0, &i2 0, w "${APP_ID}", i 0) p .r6'
        ; IPropertyStore::SetValue, then Commit.
        System::Call '$3->6(p r5, p r6) i .r4'
        ${If} $4 = 0
          System::Call '$3->7() i .r4'
        ${EndIf}
        ${If} $4 = 0
          ; IPersistFile::Save(same file, remember it)
          System::Call '$2->6(p 0, i 1) i .r4'
        ${EndIf}
        System::Free $5
        System::Free $6
        System::Call '$3->2()'
      ${EndIf}
    ${EndIf}
    System::Call '$2->2()'
  ${EndIf}
  System::Call '$1->2()'
FunctionEnd

Section "Install"
  SetShellVarContext current
  StrCpy $0 "$INSTDIR\${EXE}"
  ; An update is an install into a folder that has the app already.
  StrCpy $R7 0
  ${If} ${FileExists} "$0"
    StrCpy $R7 1
  ${EndIf}
  Call WaitUntilFree

  SetOutPath "$INSTDIR"
  File "/oname=${EXE}" "${SOURCE_EXE}"
  WriteUninstaller "$INSTDIR\${UNINSTALLER}"

  ; The Start menu shortcut is written over the one that is there, so a
  ; pin made from it stays good. An update leaves the desktop alone when
  ; the shortcut there was deleted.
  CreateShortcut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\${EXE}"
  StrCpy $0 "$SMPROGRAMS\${PRODUCT}.lnk"
  Call SetShortcutAppId
  ${If} $R7 = 0
  ${OrIf} ${FileExists} "$DESKTOP\${PRODUCT}.lnk"
    CreateShortcut "$DESKTOP\${PRODUCT}.lnk" "$INSTDIR\${EXE}"
    StrCpy $0 "$DESKTOP\${PRODUCT}.lnk"
    Call SetShortcutAppId
  ${EndIf}

  ; "Installed apps".
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\${UNINSTALLER}"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\${UNINSTALLER}" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ; The program alone: the folder may be one the person chose, with other
  ; things in it.
  ${GetSize} "$INSTDIR" "/M=${EXE} /S=0K /G=0" $R2 $R3 $R4
  IntFmt $R2 "0x%08X" $R2
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" "$R2"
SectionEnd

; A silent install started with /RUN starts the app when it is done. A
; shown install offers that on its last page.
Function .onInstSuccess
  ${If} ${Silent}
    ${GetParameters} $R5
    ClearErrors
    ${GetOptions} "$R5" "/RUN" $R6
    ${IfNot} ${Errors}
      Exec '"$INSTDIR\${EXE}"'
    ${EndIf}
  ${EndIf}
FunctionEnd

Section "Uninstall"
  SetShellVarContext current
  StrCpy $0 "$INSTDIR\${EXE}"
  Call un.WaitUntilFree

  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\${UNINSTALLER}"
  ; Only if nothing else is in it.
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${PRODUCT}.lnk"
  Delete "$DESKTOP\${PRODUCT}.lnk"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "${APP_ID_KEY}"
SectionEnd
