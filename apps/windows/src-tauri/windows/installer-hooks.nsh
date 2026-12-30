; Added to the installer script of Tauri (bundle.windows.nsis.installerHooks).

; "Delete the application data" of the uninstaller only removes folders. The Claude logins are in the
; Windows Credential Manager, so the app removes them itself while its program file still exists.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    ; Before anything is deleted: the user can still cancel while the app is running.
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
    ; Must equal FORGET_LOGINS_ARG in lib.rs.
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --forget-logins' $0
    ${If} $0 <> 0
      DetailPrint "The saved logins could not be removed from the Windows Credential Manager."
    ${EndIf}
  ${EndIf}
!macroend
