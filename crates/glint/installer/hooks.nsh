; Glint's installer for the GPUI build (installer.nsi) includes this file, which brings in how it looks
; (look.nsh) and the Extra tools page (tools.nsh). Ported from src-tauri/installer/hooks.nsh; the WebView2
; retry macro is gone, as the GPUI Glint.exe has no WebView.
;
; Instant search is a Windows service (glint-index.exe, copied to Program Files when turned on).
; It is off unless the user turns it on: on the Extra tools page, in the app's settings, or with
; /INSTANTSEARCH (for silent installs). Either way Windows asks for administrator approval.
!include "${__FILEDIR__}\look.nsh"
!include "${__FILEDIR__}\tools.nsh"

; Until 0.3.1 the app was called shadui-ripgrep, and Windows keeps an installed app under its name:
; its folder, shortcuts and Installed apps entry. Installing Glint removes those (settings, tabs and
; the instant search service carry over, as they don't go by the name) and makes the same shortcuts
; for Glint, also in update mode, which otherwise makes none. Running the old uninstaller instead
; would remove the instant search service.
!define OLDNAME "shadui-ripgrep"
Var OldInstallDir
Var OldStartMenuShortcut
Var OldDesktopShortcut

!macro NSIS_HOOK_PREINSTALL
  StrCpy $OldStartMenuShortcut 0
  StrCpy $OldDesktopShortcut 0
  ReadRegStr $OldInstallDir HKCU "Software\${MANUFACTURER}\${OLDNAME}" ""
  ${If} $OldInstallDir != ""
    ; Close it if it's open, asking first unless the install is passive (as an update is) or silent.
    !insertmacro RestartManager_StartSession $R0
    ${If} $R0 != ""
      !insertmacro RestartManager_RegisterFile $R0 "$OldInstallDir\${OLDNAME}.exe"
      ${If} $0 = 0
        System::Call 'RSTRTMGR::RmGetList(p R0, *i .r1, *i .r2, p 0, *i .r3) i .r0'
        ${If} $0 = ${ERROR_MORE_DATA}
          ${IfNot} ${Silent}
          ${AndIf} $PassiveMode <> 1
            MessageBox MB_OKCANCEL|MB_ICONINFORMATION "ShadUI Ripgrep is now Glint, which takes its place.$\n$\nClick OK to close ShadUI Ripgrep and go on." IDOK glint_close_old
            !insertmacro RestartManager_EndSession $R0
            Abort "ShadUI Ripgrep is still open."
          ${EndIf}
          glint_close_old:
          System::Call 'RSTRTMGR::RmShutdown(p R0, i ${RmForceShutdown}, p 0) i .r0'
        ${EndIf}
      ${EndIf}
      !insertmacro RestartManager_EndSession $R0
    ${EndIf}

    ; Only its own files, in case it was installed into a folder shared with other things.
    Delete "$OldInstallDir\${OLDNAME}.exe"
    ${IfNot} ${FileExists} "$OldInstallDir\${OLDNAME}.exe"
      Delete "$OldInstallDir\rg.exe"
      Delete "$OldInstallDir\fd.exe"
      Delete "$OldInstallDir\dust.exe"
      Delete "$OldInstallDir\shadui-index.exe"
      Delete "$OldInstallDir\LICENSE.txt"
      Delete "$OldInstallDir\THIRD_PARTY_LICENSES.md"
      Delete "$OldInstallDir\uninstall.exe"
      RMDir "$OldInstallDir"

      !insertmacro IsShortcutTarget "$SMPROGRAMS\${OLDNAME}.lnk" "$OldInstallDir\${OLDNAME}.exe"
      Pop $0
      ${If} $0 = 1
        !insertmacro UnpinShortcut "$SMPROGRAMS\${OLDNAME}.lnk"
        Delete "$SMPROGRAMS\${OLDNAME}.lnk"
        StrCpy $OldStartMenuShortcut 1
      ${EndIf}
      !insertmacro IsShortcutTarget "$DESKTOP\${OLDNAME}.lnk" "$OldInstallDir\${OLDNAME}.exe"
      Pop $0
      ${If} $0 = 1
        !insertmacro UnpinShortcut "$DESKTOP\${OLDNAME}.lnk"
        Delete "$DESKTOP\${OLDNAME}.lnk"
        StrCpy $OldDesktopShortcut 1
      ${EndIf}

      DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLDNAME}"
      DeleteRegKey HKCU "Software\${MANUFACTURER}\${OLDNAME}"
    ${EndIf}
    ; In case Glint goes into the old folder, which RMDir just removed.
    SetOutPath $INSTDIR
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Glint measured folders with dust until pdu took over, and with pdu.exe until pdu's engine was built
  ; into Glint.exe (after 0.12): an update removes what they left.
  Delete "$INSTDIR\dust.exe"
  Delete "$INSTDIR\pdu.exe"

  ${If} $NoShortcutMode <> 1
    ${If} $OldStartMenuShortcut = 1
    ${AndIfNot} ${FileExists} "$SMPROGRAMS\${PRODUCTNAME}.lnk"
      CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    ${EndIf}
    ${If} $OldDesktopShortcut = 1
    ${AndIfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
      CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
    ${EndIf}
  ${EndIf}

  ; Instant search and the tools picked on the Extra tools page (or given with /TOOLS= and /INSTANTSEARCH).
  !insertmacro GLINT_INSTALL_TOOLS
!macroend

; rg and fd beside Glint, left running by a Glint that ended without stopping them (a search still going when
; it was closed or killed), hold their files, and the setup couldn't write
; them ("Error opening file for writing: ...\rg.exe"): updates stopped there. After Glint itself is closed
; (CheckIfAppIsRunning), Restart Manager finds the processes using exactly these files, so other programs' own
; rg.exe (VS Code's) are left alone, and ends them without asking: they're Glint's helpers, and the next search
; starts them again. Since 0.15.1 Glint also ends them itself as it ends (proc::spawn_tool).
!macro GLINT_CLOSE_TOOLS
  !insertmacro RestartManager_StartSession $R0
  ${If} $R0 != ""
    !insertmacro RestartManager_RegisterFile $R0 "$INSTDIR\rg.exe"
    ${If} $0 = 0
      !insertmacro RestartManager_RegisterFile $R0 "$INSTDIR\fd.exe"
    ${EndIf}
    ${If} $0 = 0
      System::Call 'RSTRTMGR::RmShutdown(p R0, i ${RmForceShutdown}, p 0) i .r0'
    ${EndIf}
    !insertmacro RestartManager_EndSession $R0
  ${EndIf}
!macroend

; File Explorer's "Open in Glint" entries, opening folders in Glint by default and Win+E, which the
; app's settings add under HKCU\Software\Classes (verbs.rs in glint-core). Uninstalling removes them where
; they run this copy and puts back what folders opened with, and the keys above them go once empty.
; The Scoop manifest's uninstaller does the same for Scoop's copies (scripts/package-manifests.mjs).
!macro GLINT_REMOVE_VERB PLACE
  ReadRegStr $R0 HKCU "Software\Classes\${PLACE}\${PRODUCTNAME}\command" ""
  StrCpy $R0 $R0 $R2
  ${If} $R0 == $R1
    DeleteRegKey HKCU "Software\Classes\${PLACE}\${PRODUCTNAME}"
  ${EndIf}
!macroend

!macro GLINT_REMOVE_EXPLORER_VERBS
  ; Commands start with this copy's exe in quotes.
  StrCpy $R1 '"$INSTDIR\${MAINBINARYNAME}.exe"'
  StrLen $R2 $R1
  ReadRegStr $R0 HKCU "Software\Classes\Directory\shell\${PRODUCTNAME}\command" ""
  StrCpy $R0 $R0 $R2
  ${If} $R0 == $R1
    ReadRegStr $R0 HKCU "Software\Classes\Directory\shell" ""
    ${If} $R0 == "${PRODUCTNAME}"
      ClearErrors
      ReadRegStr $R0 HKCU "Software\Classes\Directory\shell\${PRODUCTNAME}" "PreviousDefault"
      ${If} ${Errors}
        DeleteRegValue HKCU "Software\Classes\Directory\shell" ""
      ${Else}
        WriteRegStr HKCU "Software\Classes\Directory\shell" "" $R0
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ; "explore", which apps name to have a folder shown, taken while folders open in this copy by default.
  ReadRegStr $R0 HKCU "Software\Classes\Directory\shell\explore\command" ""
  StrCpy $R0 $R0 $R2
  ${If} $R0 == $R1
    DeleteRegKey HKCU "Software\Classes\Directory\shell\explore"
  ${EndIf}
  ; "open", which apps name to have a folder opened, taken where Settings has "Folders that programs open too" on.
  ReadRegStr $R0 HKCU "Software\Classes\Directory\shell\open\command" ""
  StrCpy $R0 $R0 $R2
  ${If} $R0 == $R1
    DeleteRegKey HKCU "Software\Classes\Directory\shell\open"
  ${EndIf}
  !insertmacro GLINT_REMOVE_VERB "Directory\shell"
  !insertmacro GLINT_REMOVE_VERB "Directory\Background\shell"
  !insertmacro GLINT_REMOVE_VERB "Drive\shell"
  DeleteRegKey /ifempty HKCU "Software\Classes\Directory\Background\shell"
  DeleteRegKey /ifempty HKCU "Software\Classes\Directory\Background"
  DeleteRegKey /ifempty HKCU "Software\Classes\Directory\shell"
  DeleteRegKey /ifempty HKCU "Software\Classes\Directory"
  DeleteRegKey /ifempty HKCU "Software\Classes\Drive\shell"
  DeleteRegKey /ifempty HKCU "Software\Classes\Drive"
  ; Win+E opening Glint: Windows' own key for it goes, so Win+E opens File Explorer again.
  ReadRegStr $R0 HKCU "Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command" ""
  StrCpy $R0 $R0 $R2
  ${If} $R0 == $R1
    DeleteRegKey HKCU "Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}"
  ${EndIf}
  ; SHCNE_ASSOCCHANGED: File Explorer reads them again.
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

; The service, under its current names or its former ones: its uninstall removes either. Windows asks for the approval, unless
; this runs as administrator already.
!macro GLINT_REMOVE_SERVICE
  nsExec::ExecToStack 'sc.exe query GlintIndex'
  Pop $0
  Pop $1
  ${If} $0 != 0
    nsExec::ExecToStack 'sc.exe query ShadUIRipgrepIndex'
    Pop $0
    Pop $1
  ${EndIf}
  ${If} $0 == 0
    ExecShellWait "runas" "$INSTDIR\glint-index.exe" "uninstall" SW_HIDE
  ${EndIf}
!macroend

; Uninstalling the app removes File Explorer's entries for it, starting with Windows, what glint://
; links and Live Portals left, and the service and its index files (an update keeps them all).
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    !insertmacro GLINT_REMOVE_EXPLORER_VERBS
    ; Starting with Windows (Settings > Quick search), where it starts this copy.
    StrCpy $R1 '"$INSTDIR\${MAINBINARYNAME}.exe"'
    StrLen $R2 $R1
    ReadRegStr $R0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
    StrCpy $R0 $R0 $R2
    ${If} $R0 == $R1
      DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
    ${EndIf}
    ; The handler of the glint:// links of 0.15 to 0.18 (retired.rs), where it opens this copy.
    ReadRegStr $R0 HKCU "Software\Classes\glint\shell\open\command" ""
    StrCpy $R0 $R0 $R2
    ${If} $R0 == $R1
      DeleteRegKey HKCU "Software\Classes\glint"
    ${EndIf}
    ${If} $FilesAreGone <> 1 ; else this was done before an administrator deleted them (admin.nsh)
      ; The live portals of 0.15 to 0.18 and the remotes shown in File Explorer (retired.rs): no program would be left to
      ; fill their placeholders in.
      ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" portals remove'
      !insertmacro GLINT_REMOVE_SERVICE
    ${EndIf}
    ; The name Windows shows on Glint's own notifications (the app writes it when it first shows one).
    DeleteRegKey HKCU "Software\Classes\AppUserModelId\${BUNDLEID}"
  ${EndIf}
!macroend
