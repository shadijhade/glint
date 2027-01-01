; Glint's installer for the GPUI build (Glint.exe from crates/glint). It is the installer the Tauri build
; had (src-tauri/installer/installer.nsi, itself Tauri's NSIS template, tauri-cli 2.12.2, with Glint's pages),
; made a plain NSIS script: nothing is filled in by a bundler any more, scripts/gpui-installer.mjs gives
; makensis the values with /D and puts the files to install in one folder (STAGE).
;
; What is the same, so this build replaces the Tauri one in place: the install folder
; (%LOCALAPPDATA%\Glint, per user, no administrator rights), the registry keys (HKCU\Software\shado\Glint
; and the Uninstall entry named Glint), the Start menu and desktop shortcuts, the page order (Welcome,
; reinstall question, folder, Extra tools), the Installed apps entry, and the switches the updater and
; scripted installs use: /S (silent), /P (passive), /UPDATE, /NS (no shortcuts), /R and /ARGS (start Glint
; afterwards), /TOOLS= and /INSTANTSEARCH (tools.nsh). /UNPACK came with 1.1: the update of a portable copy (portable.nsh).
;
; What is different: no WebView2 step (the GPUI app has no WebView), no nsis_tauri_utils plugin (a
; version compare from NSIS's own WordFunc, and Exec to start Glint, which is right as the installer runs
; as the user), and only the per-user install mode. File associations: the Tauri build registered none
; either, Glint adds File Explorer's "Open in Glint" entries itself from its settings.
;
; Defines given by scripts/gpui-installer.mjs (/D on makensis's command line):
;   STAGE      the folder holding Glint.exe, rg.exe, fd.exe and the notices, as they install
;   OUTFILE    the setup program to write
;   VERSION    "0.10.0";  VERSIONWITHBUILD  "0.10.0.0"
;   HAVE_SERVICE / HAVE_SERVICE_SIG   set when STAGE has glint-index.exe (and its update signature)
;   HAVE_SERVICE_FORMER_SIG   set when STAGE has shadui-index.exe.sig, the update signature for a service still under
;              its former names (crates/glint-index/src/names.rs)
;   UNINSTALLERSIGNCOMMAND   optional: a command with %1 for the uninstaller's path (code signing)
Unicode true
ManifestDPIAware true
; PerMonitorV2 for Windows 10 1607+ (the lower versions pick up the dpiAware true above).
ManifestDPIAwareness PerMonitorV2

!ifndef STAGE
  !error "Give makensis /DSTAGE=<folder with the files to install>: scripts/gpui-installer.mjs does."
!endif
!ifndef OUTFILE
  !define OUTFILE "Glint-setup.exe"
!endif
!ifndef VERSION
  !error "Give makensis /DVERSION=<x.y.z> and /DVERSIONWITHBUILD=<x.y.z.0>: scripts/gpui-installer.mjs does."
!endif
!ifndef VERSIONWITHBUILD
  !define VERSIONWITHBUILD "${VERSION}.0"
!endif
!ifndef UNINSTALLERSIGNCOMMAND
  !define UNINSTALLERSIGNCOMMAND ""
!endif

SetCompressor /SOLID lzma

!include MUI2.nsh
!include FileFunc.nsh
!include x64.nsh
!include WordFunc.nsh
!include "${__FILEDIR__}\utils.nsh"
!include "Win\COM.nsh"
!include "Win\Propkey.nsh"
!include "Win\RestartManager.nsh"
!include "StrFunc.nsh"
${StrCase}
${StrLoc}
!insertmacro VersionCompare

; Glint's pages and words: the hooks bring in look.nsh and tools.nsh.
!include "${__FILEDIR__}\hooks.nsh"

; Names and keys. MANUFACTURER, PRODUCTNAME, BUNDLEID and MAINBINARYNAME are what the Tauri build used:
; changing one makes this build a second app next to the old one, not its update.
!define MANUFACTURER "shado"
!define PRODUCTNAME "Glint"
!define HOMEPAGE ""
!define INSTALLMODE "currentUser"
!define INSTALLERICON "${__FILEDIR__}\..\resources\icon.ico"
!define SIDEBARIMAGE "${__FILEDIR__}\art\sidebar-100.bmp"
!define HEADERIMAGE "${__FILEDIR__}\art\header-100.bmp"
!define MAINBINARYNAME "Glint"
!define BUNDLEID "com.shado.shadui-ripgrep"
!define COPYRIGHT ""
!define ARCH "x64"
!define ESTIMATEDSIZE "0"
!define STARTMENUFOLDER ""
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCTNAME}"
!define MANUKEY "Software\${MANUFACTURER}"
!define MANUPRODUCTKEY "${MANUKEY}\${PRODUCTNAME}"

; Glint: its font, words, artwork and the question before Cancel quits (look.nsh).
!insertmacro GLINT_INTERFACE

Var PassiveMode
Var UpdateMode
Var NoShortcutMode
Var WixMode
Var OldMainBinaryName
Var KeepData ; 1 or 0, and nothing where the uninstaller's first page isn't shown (/S, /P): the data stays then

; Glint: what /UNPACK does before, after and in place of the rest.
!include "${__FILEDIR__}\portable.nsh"
; Glint: the files in a folder that only an administrator can change.
!include "${__FILEDIR__}\admin.nsh"

Name "${PRODUCTNAME}"
; Glint: its name and version where NSIS would name itself.
BrandingText "${PRODUCTNAME} ${VERSION}"
OutFile "${OUTFILE}"

; We don't actually use this value as default install path,
; it's just for nsis to append the product name folder in the directory selector
; https://nsis.sourceforge.io/Reference/InstallDir
!define PLACEHOLDER_INSTALL_DIR "placeholder\${PRODUCTNAME}"
InstallDir "${PLACEHOLDER_INSTALL_DIR}"

VIProductVersion "${VERSIONWITHBUILD}"
VIAddVersionKey "ProductName" "${PRODUCTNAME}"
VIAddVersionKey "FileDescription" "${PRODUCTNAME}"
VIAddVersionKey "LegalCopyright" "${COPYRIGHT}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

; Uninstaller signing command (the release pipeline's code signing, if it runs one)
!if "${UNINSTALLERSIGNCOMMAND}" != ""
  !uninstfinalize '${UNINSTALLERSIGNCOMMAND}'
!endif

; Per user, as the Tauri build was ("currentUser").
RequestExecutionLevel user

; Installer icon
!define MUI_ICON "${INSTALLERICON}"

; Installer sidebar image
!define MUI_WELCOMEFINISHPAGE_BITMAP "${SIDEBARIMAGE}"

; Header images for installer and uninstaller pages
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_BITMAP "${HEADERIMAGE}"

; Define registry key to store installer language
!define MUI_LANGDLL_REGISTRY_ROOT "HKCU"
!define MUI_LANGDLL_REGISTRY_KEY "${MANUPRODUCTKEY}"
!define MUI_LANGDLL_REGISTRY_VALUENAME "Installer Language"

; Installer pages, must be ordered as they appear
; 1. Welcome Page
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_WELCOME

; 2. Custom page to ask user if he wants to reinstall/uninstall
;    only if a previous installation was detected
Var ReinstallPageCheck
Page custom PageReinstall PageLeaveReinstall
Function PageReinstall
  ; Glint: a portable copy's update has nothing to do with what is installed.
  ${IfThen} $UnpackInto != "" ${|} Abort ${|}
  ; Glint: files that only an administrator can change are replaced (admin.nsh). Uninstalling them first would take two
  ; approvals.
  Call GlintNeedsAdmin
  Pop $R0
  ${IfThen} $R0 = 1 ${|} Abort ${|}

  ; Uninstall previous WiX installation if exists.
  ;
  ; A WiX installer stores the installation info in registry
  ; using a UUID and so we have to loop through all keys under
  ; `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall`
  ; and check if `DisplayName` and `Publisher` keys match ${PRODUCTNAME} and ${MANUFACTURER}
  ;
  ; This has a potential issue that there maybe another installation that matches
  ; our ${PRODUCTNAME} and ${MANUFACTURER} but wasn't installed by our WiX installer,
  ; however, this should be fine since the user will have to confirm the uninstallation
  ; and they can chose to abort it if doesn't make sense.
  StrCpy $0 0
  wix_loop:
    EnumRegKey $1 HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall" $0
    StrCmp $1 "" wix_loop_done ; Exit loop if there is no more keys to loop on
    IntOp $0 $0 + 1
    ReadRegStr $R0 HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$1" "DisplayName"
    ReadRegStr $R1 HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$1" "Publisher"
    StrCmp "$R0$R1" "${PRODUCTNAME}${MANUFACTURER}" 0 wix_loop
    ReadRegStr $R0 HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$1" "UninstallString"
    ${StrCase} $R1 $R0 "L"
    ${StrLoc} $R0 $R1 "msiexec" ">"
    StrCmp $R0 0 0 wix_loop_done
    StrCpy $WixMode 1
    StrCpy $R6 "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$1"
    Goto compare_version
  wix_loop_done:

  ; Check if there is an existing installation, if not, abort the reinstall page
  ReadRegStr $R0 SHCTX "${UNINSTKEY}" ""
  ReadRegStr $R1 SHCTX "${UNINSTKEY}" "UninstallString"
  ${IfThen} "$R0$R1" == "" ${|} Abort ${|}

  ; Compare this installar version with the existing installation
  ; and modify the messages presented to the user accordingly
  compare_version:
  StrCpy $R4 "$(older)"
  ${If} $WixMode = 1
    ReadRegStr $R0 HKLM "$R6" "DisplayVersion"
  ${Else}
    ReadRegStr $R0 SHCTX "${UNINSTKEY}" "DisplayVersion"
  ${EndIf}
  ${IfThen} $R0 == "" ${|} StrCpy $R4 "$(unknown)" ${|}

  ; Glint: GlintSemverCompare (below) in place of nsis_tauri_utils::SemverCompare
  Push "${VERSION}"
  Push $R0
  Call GlintSemverCompare
  Pop $R0
  ; Reinstalling the same version
  ${If} $R0 = 0
    StrCpy $R1 "$(alreadyInstalledLong)"
    StrCpy $R2 "$(addOrReinstall)"
    StrCpy $R3 "$(uninstallApp)"
    !insertmacro MUI_HEADER_TEXT "$(alreadyInstalled)" "$(chooseMaintenanceOption)"
  ; Upgrading
  ${ElseIf} $R0 = 1
    StrCpy $R1 "$(olderOrUnknownVersionInstalled)"
    StrCpy $R2 "$(uninstallBeforeInstalling)"
    StrCpy $R3 "$(dontUninstall)"
    !insertmacro MUI_HEADER_TEXT "$(alreadyInstalled)" "$(choowHowToInstall)"
  ; Downgrading (allowed, as it was in the Tauri build)
  ${ElseIf} $R0 = -1
    StrCpy $R1 "$(newerVersionInstalled)"
    StrCpy $R2 "$(uninstallBeforeInstalling)"
    StrCpy $R3 "$(dontUninstall)"
    !insertmacro MUI_HEADER_TEXT "$(alreadyInstalled)" "$(choowHowToInstall)"
  ${Else}
    Abort
  ${EndIf}

  ; Skip showing the page if passive
  ;
  ; Note that we don't call this earlier at the beginning
  ; of this function because we need to populate some variables
  ; related to current installed version if detected and whether
  ; we are downgrading or not.
  ${If} $PassiveMode = 1
    Call PageLeaveReinstall
  ${Else}
    nsDialogs::Create 1018
    Pop $R4
    ${IfThen} $(^RTL) = 1 ${|} nsDialogs::SetRTL $(^RTL) ${|}

    ${NSD_CreateLabel} 0 0 100% 24u $R1
    Pop $R1

    ${NSD_CreateRadioButton} 30u 50u -30u 8u $R2
    Pop $R2
    ${NSD_OnClick} $R2 PageReinstallUpdateSelection

    ${NSD_CreateRadioButton} 30u 70u -30u 8u $R3
    Pop $R3
    ${NSD_OnClick} $R3 PageReinstallUpdateSelection

    ; Check the first radio button if this the first time
    ; we enter this page or if the second button wasn't
    ; selected the last time we were on this page
    ${If} $ReinstallPageCheck <> 2
      SendMessage $R2 ${BM_SETCHECK} ${BST_CHECKED} 0
    ${Else}
      SendMessage $R3 ${BM_SETCHECK} ${BST_CHECKED} 0
    ${EndIf}

    ${NSD_SetFocus} $R2
    nsDialogs::Show
  ${EndIf}
FunctionEnd
Function PageReinstallUpdateSelection
  ${NSD_GetState} $R2 $R1
  ${If} $R1 == ${BST_CHECKED}
    StrCpy $ReinstallPageCheck 1
  ${Else}
    StrCpy $ReinstallPageCheck 2
  ${EndIf}
FunctionEnd
Function PageLeaveReinstall
  ${NSD_GetState} $R2 $R1

  ; If migrating from Wix, always uninstall
  ${If} $WixMode = 1
    Goto reinst_uninstall
  ${EndIf}

  ; In update mode, always proceeds without uninstalling
  ${If} $UpdateMode = 1
    Goto reinst_done
  ${EndIf}

  ; $R0 holds whether same(0)/upgrading(1)/downgrading(-1) version
  ; $R1 holds the radio buttons state:
  ;   1 => first choice was selected
  ;   0 => second choice was selected
  ${If} $R0 = 0 ; Same version, proceed
    ${If} $R1 = 1              ; User chose to add/reinstall
      Goto reinst_done
    ${Else}                    ; User chose to uninstall
      Goto reinst_uninstall
    ${EndIf}
  ${ElseIf} $R0 = 1 ; Upgrading
    ${If} $R1 = 1              ; User chose to uninstall
      Goto reinst_uninstall
    ${Else}
      Goto reinst_done         ; User chose NOT to uninstall
    ${EndIf}
  ${ElseIf} $R0 = -1 ; Downgrading
    ${If} $R1 = 1              ; User chose to uninstall
      Goto reinst_uninstall
    ${Else}
      Goto reinst_done         ; User chose NOT to uninstall
    ${EndIf}
  ${EndIf}

  reinst_uninstall:
    HideWindow
    ClearErrors

    ${If} $WixMode = 1
      ReadRegStr $R1 HKLM "$R6" "UninstallString"
      ExecWait '$R1' $0
    ${Else}
      ReadRegStr $4 SHCTX "${MANUPRODUCTKEY}" ""
      ReadRegStr $R1 SHCTX "${UNINSTKEY}" "UninstallString"
      ${IfThen} $UpdateMode = 1 ${|} StrCpy $R1 "$R1 /UPDATE" ${|} ; append /UPDATE
      ${IfThen} $PassiveMode = 1 ${|} StrCpy $R1 "$R1 /P" ${|} ; append /P
      StrCpy $R1 "$R1 _?=$4" ; append uninstall directory
      ExecWait '$R1' $0
    ${EndIf}

    BringToFront

    ${IfThen} ${Errors} ${|} StrCpy $0 2 ${|} ; ExecWait failed, set fake exit code

    ${If} $0 <> 0
    ${OrIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
      ; User cancelled wix uninstaller? return to select un/reinstall page
      ${If} $WixMode = 1
      ${AndIf} $0 = 1602
        Abort
      ${EndIf}

      ; User cancelled NSIS uninstaller? return to select un/reinstall page
      ${If} $0 = 1
        Abort
      ${EndIf}

      ; Other errors? show generic error message and return to select un/reinstall page
      MessageBox MB_ICONEXCLAMATION "$(unableToUninstall)"
      Abort
    ${EndIf}
  reinst_done:
FunctionEnd

; 3. Choose install directory page
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_DIRECTORY

; Glint: 3b. Extra tools page (tools.nsh)
!insertmacro GLINT_PAGE_TOOLS

; 4. Start menu shortcut page: no folder (STARTMENUFOLDER is empty), so it is skipped, as in the Tauri
;    build; the shortcut goes straight into the Start menu's Programs.
Var AppStartMenuFolder
!define MUI_PAGE_CUSTOMFUNCTION_PRE Skip
!insertmacro MUI_PAGE_STARTMENU Application $AppStartMenuFolder

; 5. Installation page
!insertmacro MUI_PAGE_INSTFILES

; 6. Finish page
;
; Don't auto jump to finish page after installation page,
; because the installation page has useful info that can be used debug any issues with the installer.
!define MUI_FINISHPAGE_NOAUTOCLOSE
; Use show readme button in the finish page as a button create a desktop shortcut
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(createDesktop)"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION CreateOrUpdateDesktopShortcut
; Show run app after installation.
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION RunMainBinary
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_FINISH

; Glint: the installer runs as the user, so Exec starts Glint as the user
; (the Tauri build's nsis_tauri_utils::RunAsUser was for installers that ran elevated).
Function RunMainBinary
  Exec '"$INSTDIR\${MAINBINARYNAME}.exe"'
FunctionEnd

; Uninstaller Pages
; 1. Confirm uninstall page
Var KeepDataCheckbox
!define /ifndef SS_NOPREFIX 0x80

; Puts a control with TEXT on the page: its window in $3. $1 is the page and $2 its DPI, and the numbers are pixels at
; 100% scaling.
!macro GLINT_UN_CONTROL KIND STYLE TEXT X Y WIDTH HEIGHT
  IntOp $4 ${X} * $2
  IntOp $4 $4 / 96
  IntOp $5 ${Y} * $2
  IntOp $5 $5 / 96
  IntOp $6 ${WIDTH} * $2
  IntOp $6 $6 / 96
  IntOp $7 ${HEIGHT} * $2
  IntOp $7 $7 / 96
  System::Call 'user32::CreateWindowEx(i ${__NSD_${KIND}_EXSTYLE}, w "${__NSD_${KIND}_CLASS}", w "", i ${STYLE}, i r4, i r5, i r6, i r7, p r1, p 0, p 0, p 0) p .r3'
  SendMessage $HWNDPARENT ${WM_GETFONT} 0 0 $4
  SendMessage $3 ${WM_SETFONT} $4 1
  SendMessage $3 ${WM_SETTEXT} 0 "STR:${TEXT}"
!macroend

!define MUI_PAGE_CUSTOMFUNCTION_SHOW un.ConfirmShow
Function un.ConfirmShow ; Glint: whether what it saved stays, and what goes otherwise
  FindWindow $1 "#32770" "" $HWNDPARENT ; Find inner dialog
  System::Call "user32::GetDpiForWindow(p r1) i .r2"
  !insertmacro GLINT_UN_CONTROL CheckBox "${__NSD_CheckBox_STYLE}" "$(keepData)" 0 100 500 25
  StrCpy $KeepDataCheckbox $3
  SendMessage $KeepDataCheckbox ${BM_SETCHECK} ${BST_CHECKED} 0
  !insertmacro GLINT_UN_CONTROL Label "${__NSD_Label_STYLE}" "$(keepDataNot)" 17 126 480 18
  Push where
  Call un.GlintAskAboutData
  Pop $0
  ${If} $0 != ""
    !insertmacro GLINT_UN_CONTROL Label "${__NSD_Label_STYLE}|${SS_NOPREFIX}" "$(keepDataWhere)" 17 146 480 48
  ${EndIf}
FunctionEnd
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE un.ConfirmLeave
Function un.ConfirmLeave
  SendMessage $KeepDataCheckbox ${BM_GETCHECK} 0 0 $KeepData
FunctionEnd
!define MUI_PAGE_CUSTOMFUNCTION_PRE un.SkipIfPassive
!insertmacro MUI_UNPAGE_CONFIRM

; 2. Uninstalling Page
!insertmacro MUI_UNPAGE_INSTFILES

;Languages
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_RESERVEFILE_LANGDLL
!include "${__FILEDIR__}\strings.nsh"

Function .onInit
  ${GetOptions} $CMDLINE "/P" $PassiveMode
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}

  ${GetOptions} $CMDLINE "/NS" $NoShortcutMode
  ${IfNot} ${Errors}
    StrCpy $NoShortcutMode 1
  ${EndIf}

  ${GetOptions} $CMDLINE "/UPDATE" $UpdateMode
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}

  !insertmacro SetContext

  !insertmacro GLINT_UNPACK_INIT

  ${If} $INSTDIR == "${PLACEHOLDER_INSTALL_DIR}"
    ; Set default install location
    StrCpy $INSTDIR "$LOCALAPPDATA\${PRODUCTNAME}"

    Call RestorePreviousInstallLocation
  ${EndIf}
FunctionEnd

Section Install
  ClearErrors
  SetOutPath $INSTDIR

  ${If} $UnpackInto == ""
    ; Before anything is changed, as it can end here.
    Call GlintFilesAsAdmin

    !insertmacro NSIS_HOOK_PREINSTALL

    ${If} $FilesAreThere = 1
      Goto files_are_there
    ${EndIf}
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
    ; rg and fd a closed Glint left running (hooks.nsh)
    !insertmacro GLINT_CLOSE_TOOLS
  ${Else}
    Call GlintBeginUnpacking
  ${EndIf}

  ; Copy main executable
  File "${STAGE}\${MAINBINARYNAME}.exe"

  ; Copy external binaries: the search tools Glint runs, beside it
  File /a "${STAGE}\rg.exe"
  File /a "${STAGE}\fd.exe"

  ; Copy resources: the license and the notices
  File /a "${STAGE}\LICENSE.txt"
  File /a "${STAGE}\THIRD_PARTY_LICENSES.md"
  File /a "${STAGE}\THIRD_PARTY_CRATES.md"

  ; The instant search service (turned on from the Extra tools page or Settings), and the signatures that
  ; let an installed one update itself without administrator approval (crates/glint-index/src/update.rs): one
  ; for a service under the current names, one for a service under the former names, which moves to the current
  ; ones as it updates. The service's copy from before, under its former name, goes.
  Delete "$INSTDIR\shadui-index.exe"
  Delete "$INSTDIR\shadui-index.exe.sig"
  !ifdef HAVE_SERVICE
    File /a "${STAGE}\glint-index.exe"
  !endif
  !ifdef HAVE_SERVICE_SIG
    File /a "${STAGE}\glint-index.exe.sig"
  !endif
  !ifdef HAVE_SERVICE_FORMER_SIG
    File /a "${STAGE}\shadui-index.exe.sig"
  !endif

  ${If} $UnpackInto != ""
    Call GlintEndUnpacking ; and the setup program with it
  ${EndIf}

  ; Create uninstaller
  WriteUninstaller "$INSTDIR\uninstall.exe"

  files_are_there:

  ; Save $INSTDIR in registry for future installations
  WriteRegStr SHCTX "${MANUPRODUCTKEY}" "" $INSTDIR

  ; Remove old main binary if it doesn't match new main binary name
  ReadRegStr $OldMainBinaryName SHCTX "${UNINSTKEY}" "MainBinaryName"
  ${If} $OldMainBinaryName != ""
  ${AndIf} $OldMainBinaryName != "${MAINBINARYNAME}.exe"
    Delete "$INSTDIR\$OldMainBinaryName"
  ${EndIf}

  ; Save current MAINBINARYNAME for future updates
  WriteRegStr SHCTX "${UNINSTKEY}" "MainBinaryName" "${MAINBINARYNAME}.exe"

  ; Registry information for add/remove programs
  WriteRegStr SHCTX "${UNINSTKEY}" "DisplayName" "${PRODUCTNAME}"
  WriteRegStr SHCTX "${UNINSTKEY}" "DisplayIcon" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\""
  WriteRegStr SHCTX "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr SHCTX "${UNINSTKEY}" "Publisher" "${MANUFACTURER}"
  WriteRegStr SHCTX "${UNINSTKEY}" "InstallLocation" "$\"$INSTDIR$\""
  WriteRegStr SHCTX "${UNINSTKEY}" "UninstallString" "$\"$INSTDIR\uninstall.exe$\""
  WriteRegDWORD SHCTX "${UNINSTKEY}" "NoModify" "1"
  WriteRegDWORD SHCTX "${UNINSTKEY}" "NoRepair" "1"

  ${GetSize} "$INSTDIR" "/M=uninstall.exe /S=0K /G=0" $0 $1 $2
  IntOp $0 $0 + ${ESTIMATEDSIZE}
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD SHCTX "${UNINSTKEY}" "EstimatedSize" "$0"

  !if "${HOMEPAGE}" != ""
    WriteRegStr SHCTX "${UNINSTKEY}" "URLInfoAbout" "${HOMEPAGE}"
    WriteRegStr SHCTX "${UNINSTKEY}" "URLUpdateInfo" "${HOMEPAGE}"
    WriteRegStr SHCTX "${UNINSTKEY}" "HelpLink" "${HOMEPAGE}"
  !endif

  ; Create start menu shortcut
  !insertmacro MUI_STARTMENU_WRITE_BEGIN Application
    Call CreateOrUpdateStartMenuShortcut
  !insertmacro MUI_STARTMENU_WRITE_END

  ; Create desktop shortcut for silent and passive installers
  ; because finish page will be skipped
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    Call CreateOrUpdateDesktopShortcut
  ${EndIf}

  !insertmacro NSIS_HOOK_POSTINSTALL

  ; Auto close this page for passive mode
  ${If} $PassiveMode = 1
    SetAutoClose true
  ${EndIf}
SectionEnd

Function .onInstSuccess
  ; Check for `/R` flag only in silent and passive installers because
  ; GUI installer has a toggle for the user to (re)start the app
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    ${GetOptions} $CMDLINE "/R" $R0
    ${IfNot} ${Errors}
      ${GetOptions} $CMDLINE "/ARGS" $R0
      ; Glint: Exec in place of nsis_tauri_utils::RunAsUser (the installer runs as the user)
      Exec '"$INSTDIR\${MAINBINARYNAME}.exe" $R0'
    ${EndIf}
  ${EndIf}
FunctionEnd

Function un.onInit
  !insertmacro SetContext

  !insertmacro MUI_UNGETLANGUAGE

  ${GetOptions} $CMDLINE "/P" $PassiveMode
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}

  ${GetOptions} $CMDLINE "/UPDATE" $UpdateMode
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}

  ${GetOptions} $CMDLINE "/ONLYFILES" $OnlyFiles
  ${IfNot} ${Errors}
    StrCpy $OnlyFiles 1
  ${EndIf}

  StrCpy $GlintToAsk "$INSTDIR\${MAINBINARYNAME}.exe"
FunctionEnd

Section Uninstall
  ${If} $OnlyFiles = 1
    Call un.GlintOnlyFiles ; and the uninstaller with it
  ${EndIf}
  ; Before anything is changed, as it can end here.
  Call un.GlintFilesAsAdmin

  !insertmacro NSIS_HOOK_PREUNINSTALL

  !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  ; rg and fd a closed Glint left running (hooks.nsh)
  !insertmacro GLINT_CLOSE_TOOLS

  ; Glint: what it saved goes when the person doesn't keep it. This is for what only Glint can find, and the two usual
  ; folders go below. An answer says what is still there.
  ${If} $KeepData == 0
  ${AndIf} $UpdateMode <> 1
    Push remove
    Call un.GlintAskAboutData
    Pop $0
    ${IfThen} $0 != "" ${|} MessageBox MB_ICONEXCLAMATION "$(dataStays)" ${|}
  ${EndIf}

  Call un.GlintDeleteFiles

  ; Remove shortcuts if not updating
  ${If} $UpdateMode <> 1
    !insertmacro DeleteAppUserModelId

    ; Remove start menu shortcut
    !insertmacro MUI_STARTMENU_GETFOLDER Application $AppStartMenuFolder
    !insertmacro IsShortcutTarget "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $0
    ${If} $0 = 1
      !insertmacro UnpinShortcut "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk"
      Delete "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk"
      RMDir "$SMPROGRAMS\$AppStartMenuFolder"
    ${EndIf}
    !insertmacro IsShortcutTarget "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $0
    ${If} $0 = 1
      !insertmacro UnpinShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk"
      Delete "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    ${EndIf}

    ; Remove desktop shortcuts
    !insertmacro IsShortcutTarget "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $0
    ${If} $0 = 1
      !insertmacro UnpinShortcut "$DESKTOP\${PRODUCTNAME}.lnk"
      Delete "$DESKTOP\${PRODUCTNAME}.lnk"
    ${EndIf}
  ${EndIf}

  ; Remove registry information for add/remove programs
  DeleteRegKey HKCU "${UNINSTKEY}"

  ; Removes the Autostart entry for ${PRODUCTNAME} from the HKCU Run key if it exists.
  ; This ensures the program does not launch automatically after uninstallation if it exists.
  ; If it doesn't exist, it does nothing.
  ; We do this when not updating (to preserve the registry value on updates)
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
  ${EndIf}

  ; Delete app data if the person doesn't keep it
  ; and if not updating
  ${If} $KeepData == 0
  ${AndIf} $UpdateMode <> 1
    ; Clear the install location $INSTDIR from registry
    DeleteRegKey SHCTX "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty SHCTX "${MANUKEY}"

    ; Clear the install language from registry
    DeleteRegValue HKCU "${MANUPRODUCTKEY}" "Installer Language"
    DeleteRegKey /ifempty HKCU "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty HKCU "${MANUKEY}"

    SetShellVarContext current
    Push "$APPDATA\${BUNDLEID}"
    Call un.GlintDeleteFolder
    Push "$LOCALAPPDATA\${BUNDLEID}"
    Call un.GlintDeleteFolder
  ${EndIf}

  !ifmacrodef NSIS_HOOK_POSTUNINSTALL
    !insertmacro NSIS_HOOK_POSTUNINSTALL
  !endif

  ; Auto close if passive mode or updating
  ${If} $PassiveMode = 1
  ${OrIf} $UpdateMode = 1
    SetAutoClose true
  ${EndIf}
SectionEnd

; Deletes the program's files from $INSTDIR, and the folder when nothing else is in it.
Function un.GlintDeleteFiles
  StrCpy $0 40 ; GLINT_DELETE's tries, for all of the files together

  ; Delete main executable
  !insertmacro GLINT_DELETE "${MAINBINARYNAME}.exe"

  ; Delete resources
  !insertmacro GLINT_DELETE "LICENSE.txt"
  !insertmacro GLINT_DELETE "THIRD_PARTY_LICENSES.md"
  !insertmacro GLINT_DELETE "THIRD_PARTY_CRATES.md"

  ; Delete external binaries
  !insertmacro GLINT_DELETE "rg.exe"
  !insertmacro GLINT_DELETE "fd.exe"
  ; pdu.exe: a Glint from before pdu's engine was built in (0.12 and earlier) left it here
  !insertmacro GLINT_DELETE "pdu.exe"

  ; Delete the instant search service's copy and its signatures (the service Windows runs is
  ; uninstalled by GLINT_REMOVE_SERVICE; this is the copy beside the app), and the copy under its former name
  !insertmacro GLINT_DELETE "glint-index.exe"
  !insertmacro GLINT_DELETE "glint-index.exe.sig"
  !insertmacro GLINT_DELETE "shadui-index.exe"
  !insertmacro GLINT_DELETE "shadui-index.exe.sig"

  ; Delete what an update left that was cut short (portable.nsh)
  !insertmacro GLINT_EACH_UNPACKED GLINT_DELETE_LEFT
  RMDir "$INSTDIR\${UNPACKFOLDER}"

  ; Delete uninstaller. It stays when it runs from there, as the setup program has it do (_?=).
  StrCpy $0 4
  !insertmacro GLINT_DELETE "uninstall.exe"

  RMDir "$INSTDIR"
FunctionEnd

; Glint: asks it what the uninstaller doesn't know about its data (data_folder/uninstall.rs in glint-core). Push "where" or
; "remove", call, and pop the answer. No register changes.
Function un.GlintAskAboutData
  Exch $0
  Push $1 ; the file with the answer
  Push $2 ; a line of it
  InitPluginsDir
  Delete "$PLUGINSDIR\data-folder.txt"
  ExecWait '"$GlintToAsk" data-folder $0 "$PLUGINSDIR\data-folder.txt"'
  StrCpy $0 ""
  ClearErrors
  FileOpen $1 "$PLUGINSDIR\data-folder.txt" r
  ${DoUntil} ${Errors}
    FileReadUTF16LE $1 $2
    ${IfNot} ${Errors}
      StrCpy $0 "$0$2"
    ${Else}
      SetErrors
    ${EndIf}
  ${Loop}
  FileClose $1
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; Glint: deletes the folder on top of the stack, and of each link in it only the link. RmDir /r goes on into the folder
; that a link leads to and empties it: the one that a plugin is written in, when Glint's plugins folder has a link to it
; (docs/plugins.md), or what links in a plugin's own folder lead to. No register changes.
Function un.GlintDeleteFolder
  Exch $0 ; the folder
  Push $1 ; the search in it
  Push $2 ; the name of a folder in it
  Push $3 ; whether that is a link
  Delete "$0\*"
  ClearErrors
  FindFirst $1 $2 "$0\*"
  ${DoUntil} ${Errors} ; and not at an empty name: for NSIS, a folder called "₿" has one
    ${If} $2 != "."
    ${AndIf} $2 != ".."
      ${GetFileAttributes} "$0\$2" "REPARSE_POINT" $3
      ${If} $3 == 0
        Push "$0\$2"
        Call un.GlintDeleteFolder
      ${Else} ; a link, or something that can't be looked at
        RMDir "$0\$2"
      ${EndIf}
    ${EndIf}
    ClearErrors
    FindNext $1 $2
  ${Loop}
  FindClose $1
  RMDir $0
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

Function RestorePreviousInstallLocation
  ReadRegStr $4 SHCTX "${MANUPRODUCTKEY}" ""
  StrCmp $4 "" +2 0
    StrCpy $INSTDIR $4
FunctionEnd

Function Skip
  Abort
FunctionEnd

Function SkipIfPassive
  ${IfThen} $PassiveMode = 1  ${|} Abort ${|}
FunctionEnd
Function un.SkipIfPassive
  ${IfThen} $PassiveMode = 1  ${|} Abort ${|}
FunctionEnd

; Compares two versions the way nsis_tauri_utils::SemverCompare did, for the reinstall page: push this
; installer's version, then the installed one, call, and pop 0 (same), 1 (this one is newer) or -1 (the
; installed one is). A "-beta.1" or "+build" ending is cut off first (WordFunc's VersionCompare reads
; dotted numbers only); nothing is left over but the result, and no register changes.
Function GlintSemverCompare
  Exch $1 ; the installed version (its old $1 goes on the stack)
  Exch
  Exch $0 ; this installer's
  Push $2
  ${StrLoc} $2 $0 "-" ">"
  ${If} $2 != ""
    StrCpy $0 $0 $2
  ${EndIf}
  ${StrLoc} $2 $0 "+" ">"
  ${If} $2 != ""
    StrCpy $0 $0 $2
  ${EndIf}
  ${StrLoc} $2 $1 "-" ">"
  ${If} $2 != ""
    StrCpy $1 $1 $2
  ${EndIf}
  ${StrLoc} $2 $1 "+" ">"
  ${If} $2 != ""
    StrCpy $1 $1 $2
  ${EndIf}
  ${VersionCompare} $0 $1 $2
  ; WordFunc: 0 equal, 1 the first is newer, 2 the second is
  ${If} $2 = 2
    StrCpy $2 -1
  ${EndIf}
  Exch $2 ; the result on top; $2 as it was
  Exch
  Pop $0
  Exch
  Pop $1
FunctionEnd

Function CreateOrUpdateStartMenuShortcut
  ; We used to use product name as MAINBINARYNAME
  ; migrate old shortcuts to target the new MAINBINARYNAME
  StrCpy $R0 0

  !insertmacro IsShortcutTarget "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk" "$INSTDIR\$OldMainBinaryName"
  Pop $0
  ${If} $0 = 1
    !insertmacro SetShortcutTarget "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    StrCpy $R0 1
  ${EndIf}

  !insertmacro IsShortcutTarget "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\$OldMainBinaryName"
  Pop $0
  ${If} $0 = 1
    !insertmacro SetShortcutTarget "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    StrCpy $R0 1
  ${EndIf}

  ${If} $R0 = 1
    Return
  ${EndIf}

  ; Skip creating shortcut if in update mode or no shortcut mode
  ; but always create if migrating from wix
  ${If} $WixMode = 0
    ${If} $UpdateMode = 1
    ${OrIf} $NoShortcutMode = 1
      Return
    ${EndIf}
  ${EndIf}

  CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
  !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
FunctionEnd

Function CreateOrUpdateDesktopShortcut
  ; We used to use product name as MAINBINARYNAME
  ; migrate old shortcuts to target the new MAINBINARYNAME
  !insertmacro IsShortcutTarget "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\$OldMainBinaryName"
  Pop $0
  ${If} $0 = 1
    !insertmacro SetShortcutTarget "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Return
  ${EndIf}

  ; Skip creating shortcut if in update mode or no shortcut mode
  ; but always create if migrating from wix
  ${If} $WixMode = 0
    ${If} $UpdateMode = 1
    ${OrIf} $NoShortcutMode = 1
      Return
    ${EndIf}
  ${EndIf}

  CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
  !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
FunctionEnd
