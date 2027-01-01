; The update of a portable copy (docs/portable.md). Glint runs the setup program with /UNPACK and, last, /D=<the copy's
; folder>\glint-update (updater/installer.rs in glint-ui). Only the program's files change then. The PC stays as it is,
; without an entry in the registry, a shortcut or an uninstaller.
;
; The new files are unpacked into that folder and take the places of the old ones once all of them are there, each with
; one rename. So a drive that is full, or a stick that is pulled out, leaves the version that was there. NSIS takes the top
; of a drive for no program's folder, and a copy can be there: that is why the folder inside it is named.

Var UnpackInto ; the copy's folder, and nothing without /UNPACK

!define UNPACKFOLDER "glint-update"

; In .onInit, where $INSTDIR is what /D= says.
!macro GLINT_UNPACK_INIT
  ${GetOptions} $CMDLINE "/UNPACK" $R0
  ${IfNot} ${Errors}
    ${GetFileName} $INSTDIR $R0
    ${If} $R0 != "${UNPACKFOLDER}"
      SetErrorLevel 2
      Quit
    ${EndIf}
    ${GetParent} $INSTDIR $UnpackInto
    StrCpy $PassiveMode 1 ; it asks nothing
  ${EndIf}
!macroend

; Does DO with the name of each file that is unpacked. ${MAINBINARYNAME}.exe is the last, as it says which version this
; is. scripts/gpui-installer.mjs checks that none is missing here.
!macro GLINT_EACH_UNPACKED DO
  !insertmacro ${DO} "rg.exe"
  !insertmacro ${DO} "fd.exe"
  !insertmacro ${DO} "LICENSE.txt"
  !insertmacro ${DO} "THIRD_PARTY_LICENSES.md"
  !insertmacro ${DO} "THIRD_PARTY_CRATES.md"
  !insertmacro ${DO} "glint-index.exe"
  !insertmacro ${DO} "glint-index.exe.sig"
  !insertmacro ${DO} "shadui-index.exe.sig"
  !insertmacro ${DO} "${MAINBINARYNAME}.exe"
!macroend

; From the folder with the new files to the copy's own: the folder that is open can't be removed. SetOutPath takes the
; backslash off the top of a drive, and Windows takes E: alone for the folder that was open there last.
!macro GLINT_LEAVE_UNPACKED
  StrCpy $INSTDIR $UnpackInto
  System::Call 'kernel32::SetCurrentDirectoryW(w "$INSTDIR\")'
!macroend

!macro GLINT_DELETE_UNPACKED NAME
  Delete "$UnpackInto\${UNPACKFOLDER}\${NAME}"
!macroend

!macro GLINT_PUT_IN_PLACE NAME
  Push "${NAME}"
  Call GlintPutInPlace
!macroend

; Before the files are unpacked into $INSTDIR.
Function GlintBeginUnpacking
  ${If} ${Errors} ; the folder can't be made
    Call GlintGiveUp
  ${EndIf}
  ; What an update that was cut short left there.
  !insertmacro GLINT_EACH_UNPACKED GLINT_DELETE_UNPACKED
  ClearErrors
FunctionEnd

; Once they are unpacked: closes Glint, puts the files in their places, and starts it again where /R says so.
Function GlintEndUnpacking
  ${If} ${Errors} ; one was passed over
    Call GlintGiveUp
  ${EndIf}
  !insertmacro GLINT_LEAVE_UNPACKED
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  !insertmacro GLINT_CLOSE_TOOLS
  !insertmacro GLINT_EACH_UNPACKED GLINT_PUT_IN_PLACE
  ; Only for an installed Glint in a folder that the person can't change (admin.nsh): a portable copy has none.
  ${GetOptions} $CMDLINE "/UNINSTALLER" $R0
  ${IfNot} ${Errors}
    WriteUninstaller "$INSTDIR\uninstall.exe"
  ${EndIf}
  RMDir "$INSTDIR\${UNPACKFOLDER}"
  SetErrorLevel 0
  Call .onInstSuccess
  ; Here, as the setup program would keep its language in the registry once its page closes.
  Quit
FunctionEnd

; Renames the unpacked file on top of the stack to where it belongs, over the old one.
Function GlintPutInPlace
  Pop $0
  ${IfNot} ${FileExists} "$INSTDIR\${UNPACKFOLDER}\$0" ; this setup program came without it
    Return
  ${EndIf}
  StrCpy $1 "$INSTDIR\${UNPACKFOLDER}\$0"
  StrCpy $2 "$INSTDIR\$0"
  SetFileAttributes $2 NORMAL
  ; A Glint that is just ending has its file open for a moment, and so has a virus scanner that looks at the new one.
  ${For} $3 1 40
    System::Call 'kernel32::MoveFileExW(w r1, w r2, i 1) i .r4' ; MOVEFILE_REPLACE_EXISTING
    ${IfThen} $4 <> 0 ${|} Return ${|}
    Sleep 250
  ${Next}
  Call GlintGiveUp
FunctionEnd

; Says that the copy is as it was, and starts it again where /R says so.
Function GlintGiveUp
  !insertmacro GLINT_LEAVE_UNPACKED
  !insertmacro GLINT_EACH_UNPACKED GLINT_DELETE_UNPACKED
  RMDir "$INSTDIR\${UNPACKFOLDER}"
  MessageBox MB_ICONEXCLAMATION "$(notUpdated)" /SD IDOK
  SetErrorLevel 2
  Call .onInstSuccess
  Quit
FunctionEnd

; The setup program's own way to end on a full drive, or when Glint doesn't close.
Function .onInstFailed
  ${If} $UnpackInto != ""
    Call GlintGiveUp
  ${EndIf}
FunctionEnd
