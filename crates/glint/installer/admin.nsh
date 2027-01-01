; Glint in a folder that only an administrator can change, such as Program Files. The setup program runs as the person, as
; the rest of it is theirs: the registry, the shortcuts, and the Glint that it starts. So only the program's files are put there
; by an administrator: it runs itself once more as one, with /UNPACK (portable.nsh), which changes nothing but these files
; and leaves the version that was there when it can't. /UNINSTALLER has it write the uninstaller too.
;
; Windows asks for the approval. A silent run asks nothing: it is the update as Glint quits, or a script's. It ends with the
; code 2 and leaves all as it was, and the next Glint says that the version didn't install and offers Restart now, which
; runs this with its progress showing.
;
; The uninstaller has an administrator delete the files in the same way, with /ONLYFILES. It asks in a silent run too, as it
; always did for the instant search service: nothing could be uninstalled otherwise. It ends with the code 2 when it isn't
; approved. All is as it was then, and Windows still lists Glint.

Var FilesAreThere ; 1 once an administrator's run has put the files in $INSTDIR
Var OnlyFiles ; 1 in the uninstaller that an administrator runs
Var FilesAreGone ; 1 once that one has deleted the files in $INSTDIR
Var GlintToAsk ; the Glint.exe that the uninstaller asks about the data

!define ACCESSDENIED 5

; Pops 1 when the person may not write in $INSTDIR, or not make it where it isn't there yet, and 0 otherwise. It leaves nothing
; behind, as the person can still choose another folder. No register changes.
Function GlintNeedsAdmin
  Push $0
  Push $1
  Push $2
  StrCpy $1 0 ; why it can't, as Windows has it
  UserInfo::GetAccountType
  Pop $0
  ${If} $0 == "Admin" ; an administrator already, when it was started as one
    Nop
  ${ElseIf} ${FileExists} "$INSTDIR\*.*"
    ; A file that goes by itself as it is closed: GENERIC_WRITE | DELETE, CREATE_ALWAYS, FILE_ATTRIBUTE_TEMPORARY |
    ; FILE_FLAG_DELETE_ON_CLOSE.
    System::Call 'kernel32::CreateFileW(w "$INSTDIR\glint-setup.tmp", i 0x40010000, i 0, p 0, i 2, i 0x04000100, p 0) p .r0 ?e'
    Pop $1
    ${If} $0 P<> -1
      System::Call 'kernel32::CloseHandle(p r0)'
      StrCpy $1 0
    ${EndIf}
  ${Else}
    StrCpy $0 $INSTDIR ; the nearest folder above it that is there
    ${DoUntil} ${FileExists} "$0\*.*"
      ${GetParent} $0 $0
      ${IfThen} $0 == "" ${|} ${ExitDo} ${|}
    ${Loop}
    System::Call 'kernel32::CreateDirectoryW(w "$0\glint-setup.tmp", p 0) i .r2 ?e'
    Pop $1
    ${If} $2 <> 0
      RMDir "$0\glint-setup.tmp"
      StrCpy $1 0
    ${EndIf}
  ${EndIf}
  StrCpy $0 0
  ${IfThen} $1 = ${ACCESSDENIED} ${|} StrCpy $0 1 ${|}
  ClearErrors
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; At the start of the installation: has an administrator put the files in $INSTDIR when the person can't.
Function GlintFilesAsAdmin
  StrCpy $FilesAreThere 0
  Call GlintNeedsAdmin
  Pop $0
  ${IfThen} $0 = 0 ${|} Return ${|}
  ${If} ${Silent}
    StrCpy $1 ""
    Call GlintLeftAsItWas
  ${EndIf}
  ${If} $PassiveMode <> 1
    ; Asked first, as in every folder. In an update the person pressed Restart now.
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  ${EndIf}
  DetailPrint "$(asAdmin)"
  SetDetailsPrint listonly ; that line stays in sight meanwhile
  ; /D= is the last and has no quotes, as NSIS takes all that follows for the folder.
  ClearErrors
  ExecShellWait "runas" "$EXEPATH" '/S /UNPACK /UNINSTALLER /D=$INSTDIR\${UNPACKFOLDER}' SW_HIDE
  SetDetailsPrint lastused
  ${If} ${Errors} ; the person said no, or nobody could be asked
    StrCpy $1 "$(asAdminRefused)"
    Call GlintLeftAsItWas
  ${EndIf}
  ; It can't be asked how it ended. ${MAINBINARYNAME}.exe is the last that it puts in place, and says which version is there.
  ${GetFileVersion} "$INSTDIR\${MAINBINARYNAME}.exe" $0
  ${If} $0 != "${VERSIONWITHBUILD}"
    StrCpy $1 "$(notUpdated)"
    Call GlintLeftAsItWas
  ${EndIf}
  ClearErrors
  StrCpy $FilesAreThere 1
FunctionEnd

; Ends the setup program without a change, and says $1 where it may: an update starts the version that is there again, and
; the pages stay as they are.
Function GlintLeftAsItWas
  ${If} $1 != ""
    MessageBox MB_ICONEXCLAMATION "$1" /SD IDOK
  ${EndIf}
  SetErrorLevel 2
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    ${GetOptions} $CMDLINE "/R" $R0
    ${IfNot} ${Errors}
    ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
      ; The Glint that started this is still quitting: another one would only hand over to it.
      !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
      Call .onInstSuccess
    ${EndIf}
    Quit
  ${EndIf}
  Abort
FunctionEnd

; Pops 1 when the person may not delete the files in $INSTDIR, and 0 otherwise. No register changes.
Function un.GlintNeedsAdmin
  Push $0
  Push $1
  StrCpy $1 0 ; why they can't, as Windows has it
  UserInfo::GetAccountType
  Pop $0
  ${If} $0 != "Admin" ; an administrator already, when it was started as one
    ; Opens the one file that is always there as if to delete it: DELETE, FILE_SHARE_READ | FILE_SHARE_WRITE |
    ; FILE_SHARE_DELETE, OPEN_EXISTING.
    System::Call 'kernel32::CreateFileW(w "$INSTDIR\uninstall.exe", i 0x00010000, i 7, p 0, i 3, i 0, p 0) p .r0 ?e'
    Pop $1
    ${If} $0 P<> -1
      System::Call 'kernel32::CloseHandle(p r0)'
      StrCpy $1 0
    ${EndIf}
  ${EndIf}
  StrCpy $0 0
  ${IfThen} $1 = ${ACCESSDENIED} ${|} StrCpy $0 1 ${|}
  Pop $1
  Exch $0
FunctionEnd

; At the start of the uninstallation: has an administrator delete the files in $INSTDIR when the person can't.
Function un.GlintFilesAsAdmin
  StrCpy $FilesAreGone 0
  Call un.GlintNeedsAdmin
  Pop $0
  ${IfThen} $0 = 0 ${|} Return ${|}
  ; Asked first, as in every folder.
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  InitPluginsDir
  ClearErrors
  ; Windows shows this name as it asks. NSIS calls an uninstaller that runs Un.exe.
  CopyFiles /SILENT "$EXEPATH" "$PLUGINSDIR\Uninstall ${PRODUCTNAME}.exe"
  ${If} $KeepData == 0
    ; Only Glint finds all of its data, which may go only once this is approved: a copy of it is asked then.
    StrCpy $GlintToAsk "$PLUGINSDIR\${MAINBINARYNAME}.exe"
    CopyFiles /SILENT "$INSTDIR\${MAINBINARYNAME}.exe" $GlintToAsk
  ${EndIf}
  ${If} ${Errors}
    StrCpy $1 "$(notRemoved)"
    Call un.GlintLeftAsItWas
  ${EndIf}
  ${If} $UpdateMode <> 1
    ; This needs Glint.exe as well (NSIS_HOOK_PREUNINSTALL), and can be done before: each start of Glint does it too.
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" portals remove'
  ${EndIf}
  StrCpy $1 ""
  ${IfThen} $UpdateMode = 1 ${|} StrCpy $1 "/UPDATE" ${|} ; the instant search service stays then
  DetailPrint "$(asAdmin)"
  SetDetailsPrint listonly ; that line stays in sight meanwhile
  ; _?= is the last and has no quotes, as NSIS takes all that follows for the folder.
  ClearErrors
  ExecShellWait "runas" "$PLUGINSDIR\Uninstall ${PRODUCTNAME}.exe" '/S /ONLYFILES $1 _?=$INSTDIR' SW_HIDE
  SetDetailsPrint lastused
  ${If} ${Errors} ; the person said no, or nobody could be asked
    StrCpy $1 "$(asAdminRefused)"
    Call un.GlintLeftAsItWas
  ${EndIf}
  ; It can't be asked how it ended. ${MAINBINARYNAME}.exe is the first that it deletes, and it goes no further without that.
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    StrCpy $1 "$(notRemoved)"
    Call un.GlintLeftAsItWas
  ${EndIf}
  StrCpy $FilesAreGone 1
FunctionEnd

; Ends the uninstaller without a change and says $1. The pages stay as they are.
Function un.GlintLeftAsItWas
  MessageBox MB_ICONEXCLAMATION "$1" /SD IDOK
  SetErrorLevel 2
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    Quit
  ${EndIf}
  Abort
FunctionEnd

; Deletes the file NAME from $INSTDIR. A program that is just ending has its file open for a moment, and so has a virus scanner
; that looks at it, so it tries again. $0 is how many times more it does, each a quarter of a second later.
!macro GLINT_DELETE NAME
  Delete "$INSTDIR\${NAME}"
  ${While} ${FileExists} "$INSTDIR\${NAME}"
    ${IfThen} $0 < 1 ${|} ${ExitWhile} ${|}
    IntOp $0 $0 - 1
    Sleep 250
    Delete "$INSTDIR\${NAME}"
  ${EndWhile}
!macroend

!macro GLINT_DELETE_LEFT NAME
  !insertmacro GLINT_DELETE "${UNPACKFOLDER}\${NAME}"
!macroend

; All that the administrator's uninstaller does, with /ONLYFILES: the files in $INSTDIR go, and the instant search service.
; The administrator can be somebody else, so what is the person's is left to the uninstaller that waits for this one.
Function un.GlintOnlyFiles
  SetErrorLevel 2
  SetOutPath $TEMP ; a folder that is open can't be removed
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  !insertmacro GLINT_CLOSE_TOOLS
  StrCpy $0 40
  !insertmacro GLINT_DELETE "${MAINBINARYNAME}.exe"
  ${IfThen} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe" ${|} Quit ${|}
  ${If} $UpdateMode <> 1
    !insertmacro GLINT_REMOVE_SERVICE
  ${EndIf}
  Call un.GlintDeleteFiles
  SetErrorLevel 0
  Quit
FunctionEnd
