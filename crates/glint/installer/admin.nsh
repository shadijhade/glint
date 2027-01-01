; Glint in a folder that only an administrator can change, such as Program Files. The setup program runs as the person, as
; the rest of it is theirs: the registry, the shortcuts, and the Glint that it starts. So only the program's files are put there
; by an administrator: it runs itself once more as one, with /UNPACK (portable.nsh), which changes nothing but these files
; and leaves the version that was there when it can't. /UNINSTALLER has it write the uninstaller too.
;
; Windows asks for the approval. A silent run asks nothing: it is the update as Glint quits, or a script's. It ends with the
; code 2 and leaves all as it was, and the next Glint says that the version didn't install and offers Restart now, which
; runs this with its progress showing.

Var FilesAreThere ; 1 once an administrator's run has put the files in $INSTDIR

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
