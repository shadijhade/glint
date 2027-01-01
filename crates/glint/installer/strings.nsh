; The installer's words (English only, as the Tauri build's was): installer.nsi includes this after
; MUI_LANGUAGE. They are Tauri's English.nsh without the WebView2 lines (the GPUI build has no WebView) and
; with the product name written in, instead of the {{product_name}} placeholder Tauri filled in.
LangString addOrReinstall ${LANG_ENGLISH} "Add/Reinstall components"
LangString alreadyInstalled ${LANG_ENGLISH} "Already Installed"
LangString alreadyInstalledLong ${LANG_ENGLISH} "${PRODUCTNAME} ${VERSION} is already installed. Select the operation you want to perform and click Next to continue."
LangString appRunning ${LANG_ENGLISH} "${PRODUCTNAME} is running! Please close it first then try again."
LangString appRunningOkKill ${LANG_ENGLISH} "${PRODUCTNAME} is running!$\nClick OK to kill it"
LangString chooseMaintenanceOption ${LANG_ENGLISH} "Choose the maintenance option to perform."
LangString choowHowToInstall ${LANG_ENGLISH} "Choose how you want to install ${PRODUCTNAME}."
LangString createDesktop ${LANG_ENGLISH} "Create desktop shortcut"
LangString dontUninstall ${LANG_ENGLISH} "Do not uninstall"
LangString failedToKillApp ${LANG_ENGLISH} "Failed to kill ${PRODUCTNAME}. Please close it first then try again"
LangString newerVersionInstalled ${LANG_ENGLISH} "A newer version of ${PRODUCTNAME} is already installed! It is not recommended that you install an older version. If you really want to install this older version, it's better to uninstall the current version first. Select the operation you want to perform and click Next to continue."
LangString older ${LANG_ENGLISH} "older"
LangString olderOrUnknownVersionInstalled ${LANG_ENGLISH} "An $R4 version of ${PRODUCTNAME} is installed on your system. It's recommended that you uninstall the current version before installing. Select the operation you want to perform and click Next to continue."
LangString unableToUninstall ${LANG_ENGLISH} "Unable to uninstall!"
LangString uninstallApp ${LANG_ENGLISH} "Uninstall ${PRODUCTNAME}"
LangString uninstallBeforeInstalling ${LANG_ENGLISH} "Uninstall before installing"
LangString unknown ${LANG_ENGLISH} "unknown"
; Glint's own from here on. The uninstaller's page, where $0 is the folders that the person chose for the data.
LangString keepData ${LANG_ENGLISH} "&Keep my ${PRODUCTNAME} data, such as the settings and the history"
LangString keepDataNot ${LANG_ENGLISH} "If you don't keep it, everything that ${PRODUCTNAME} saved is deleted for good."
LangString keepDataWhere ${LANG_ENGLISH} "That includes its data in:$\r$\n$0"
LangString dataStays ${LANG_ENGLISH} "${PRODUCTNAME} couldn't delete all of your data:$\r$\n$\r$\n$0"
; A folder that only an administrator can change, which is $INSTDIR.
LangString asAdmin ${LANG_ENGLISH} "Waiting for an administrator to approve changes in $INSTDIR"
LangString asAdminRefused ${LANG_ENGLISH} "Only an administrator can change this folder:$\r$\n$\r$\n$INSTDIR$\r$\n$\r$\nIt wasn't approved, so nothing was changed. Try again and choose Yes when Windows asks."
LangString notRemoved ${LANG_ENGLISH} "${PRODUCTNAME} couldn't be removed from this folder:$\r$\n$\r$\n$INSTDIR$\r$\n$\r$\nIt is still installed. Check that nobody else has this ${PRODUCTNAME} open, and that your drive has some free space. Then try again."
; The update of a portable copy, whose folder is $INSTDIR.
LangString notUpdated ${LANG_ENGLISH} "${PRODUCTNAME} couldn't be updated in this folder:$\r$\n$\r$\n$INSTDIR$\r$\n$\r$\nThe version that you had is still there. Check that the drive has enough free space and isn't write-protected, and that nobody else has this ${PRODUCTNAME} open. Then try again."
