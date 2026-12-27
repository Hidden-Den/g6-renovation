!macro NSIS_HOOK_POSTUNINSTALL
  ; Remove G6 Renovation's custom HKCU Run entry (no space: "G6Renovation").
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "G6Renovation"
  ${EndIf}

  ; Remove G6 Renovation's custom %APPDATA%\G6Renovation directory when deleting app data.
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    RMDir /r "$APPDATA\G6Renovation"
  ${EndIf}
!macroend
