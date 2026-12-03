; Surjection NSIS installer hooks (SPEC 16.1), included by windows/installer.nsi
; through bundle.windows.nsis.installerHooks.
;
; The per-user install folder holds surject.exe and the loadout.exe shim next to the app, so the
; installer adds that folder to the user PATH (HKCU\Environment) unless it
; is already there, and a standalone uninstall takes it out again: the
; folder is deleted, so an entry for it is of no use.
;
; Two cases keep the entry where it is:
; - an update (`/UPDATE`, the in-app updater);
; - an uninstall the installer runs before reinstalling or upgrading (its
;   "uninstall before installing" choice). The installer starts the old
;   uninstaller in place with `_?=<install dir>`, while a standalone
;   uninstall (Settings > Apps, winget) first copies itself to %TEMP%; so an
;   uninstaller whose own folder is the install folder was started by the
;   installer, and the PATH entry, including its position, stays.
;
; A user PATH that does not fit in an NSIS string (NSIS_MAX_STRLEN, 1024
; characters in the NSIS that Tauri uses) is never rewritten: ReadRegStr
; then returns an empty string with the error flag set, which must not be
; mistaken for "no Path value". The value's existence is checked with
; RegGetValueW, and a value that exists but cannot be read leaves PATH
; untouched with a message saying what to do by hand.

!include "WinMessages.nsh"
!include "LogicLib.nsh"
!include "WordFunc.nsh"
!include "FileFunc.nsh"

!define SURJECTION_PATH_TOO_LONG "Your user PATH is too long for the installer to edit safely, so it was left unchanged."

; Tells running programs (Explorer, terminals) that the environment changed.
; NSIS's `SendMessage ... /TIMEOUT=` uses SMTO_NORMAL, so a broadcast waits
; the full timeout on every window whose thread does not answer, one after
; the other: with a few such windows open, setup sat on "Create shortcut"
; for minutes (0.1.2). SMTO_ABORTIFHUNG skips windows Windows already
; considers hung, and the per-window wait is 1 second. The registry value is
; written before this, so a program that misses the message still sees the
; new PATH in its next session.
!macro SURJECTION_BROADCAST_ENVIRONMENT
  ; SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, L"Environment",
  ;                     SMTO_ABORTIFHUNG, 1000, NULL); no register is touched.
  System::Call 'user32::SendMessageTimeoutW(p 0xffff, i 0x001A, p 0, w "Environment", i 0x0002, i 1000, p 0)'
!macroend

; Set by SurjectionRemoveLegacyLoadout when it removed a Loadout Start menu or
; desktop shortcut. The template creates no shortcut in an update (/UPDATE,
; the 1.0.x in-app updater), so the post-install hook recreates those two for
; Surjection. Product defines only exist once the template has defined them,
; so this code lives in the macro, not in a function.
Var SurjectionLegacyStartMenu
Var SurjectionLegacyDesktop

!macro NSIS_HOOK_PREINSTALL
  Call SurjectionRemoveLegacyLoadout
!macroend

!macro NSIS_HOOK_POSTINSTALL
  Call SurjectionAddToUserPath
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $R1
  ${If} $SurjectionLegacyStartMenu = 1
    !if "${STARTMENUFOLDER}" != ""
      CreateDirectory "$SMPROGRAMS\$AppStartMenuFolder"
      StrCpy $R1 "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk"
    !else
      StrCpy $R1 "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    !endif
    ${IfNot} ${FileExists} "$R1"
      CreateShortcut "$R1" "$INSTDIR\${MAINBINARYNAME}.exe"
      !insertmacro SetLnkAppUserModelId "$R1"
      DetailPrint "Start menu shortcut created (it replaces the Loadout one)"
    ${EndIf}
  ${EndIf}
  ${If} $SurjectionLegacyDesktop = 1
  ${AndIfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
    CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
    DetailPrint "Desktop shortcut created (it replaces the Loadout one)"
  ${EndIf}
  Pop $R1
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
  Call SurjectionMigrateLoadout
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    ${If} $EXEDIR == $INSTDIR
      DetailPrint "Uninstall run by the installer: $INSTDIR stays on your user PATH."
    ${Else}
      Push $INSTDIR
      Call un.SurjectionRemoveFromUserPath
    ${EndIf}
  ${EndIf}
!macroend

; Reads HKCU\Environment\Path into $0. Leaves $1 = "ok" (value read, or
; absent and $0 empty) or "too-long" (the value exists but did not fit).
!macro SURJECTION_READ_USER_PATH
  ClearErrors
  ReadRegStr $0 HKCU "Environment" "Path"
  StrCpy $1 "ok"
  ${If} ${Errors}
    StrCpy $0 ""
    ; RegGetValueW(HKEY_CURRENT_USER, "Environment", "Path",
    ; RRF_RT_ANY | RRF_NOEXPAND, NULL, NULL, &size): 2 is ERROR_FILE_NOT_FOUND.
    System::Call 'advapi32::RegGetValueW(p 0x80000001, w "Environment", w "Path", i 0x1000ffff, p 0, p 0, *i 0) i .r1'
    ${If} $1 = 2
      StrCpy $1 "ok"
    ${Else}
      StrCpy $1 "too-long"
    ${EndIf}
  ${EndIf}
!macroend

Function SurjectionAddToUserPath
  Push $0
  Push $1
  Push $2

  !insertmacro SURJECTION_READ_USER_PATH
  ${If} $1 == "too-long"
    Goto too_long
  ${EndIf}

  StrLen $1 $0
  StrLen $2 $INSTDIR
  IntOp $1 $1 + $2
  IntOp $1 $1 + 2
  ${If} $1 >= ${NSIS_MAX_STRLEN}
    Goto too_long
  ${EndIf}

  ; Already on PATH (an earlier install, or added by hand).
  ${WordReplace} ";$0;" ";$INSTDIR;" ";" "+" $1
  ${If} $1 != ";$0;"
    Goto done
  ${EndIf}

  ${If} $0 == ""
    StrCpy $0 "$INSTDIR"
  ${Else}
    StrCpy $1 $0 1 -1
    ${If} $1 == ";"
      ; Keep the trailing separator, so uninstall restores the value exactly.
      StrCpy $0 "$0$INSTDIR;"
    ${Else}
      StrCpy $0 "$0;$INSTDIR"
    ${EndIf}
  ${EndIf}
  WriteRegExpandStr HKCU "Environment" "Path" $0
  !insertmacro SURJECTION_BROADCAST_ENVIRONMENT
  DetailPrint "Added $INSTDIR to your user PATH."
  Goto done

  too_long:
  DetailPrint "${SURJECTION_PATH_TOO_LONG}"
  MessageBox MB_ICONINFORMATION|MB_OK "${SURJECTION_PATH_TOO_LONG}$\r$\n$\r$\nTo run surject from a terminal, add this folder to it by hand:$\r$\n$INSTDIR" /SD IDOK

  done:
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Takes a folder from the stack and removes it from the user PATH. Defined for
; the uninstaller (its own folder) and for the installer (an old Loadout
; folder, see SurjectionRemoveLegacyLoadout).
!macro SURJECTION_REMOVE_FROM_USER_PATH_FUNCTION UN
  Function ${UN}SurjectionRemoveFromUserPath
    Exch $R9
    Push $0
    Push $1

    !insertmacro SURJECTION_READ_USER_PATH
    ${If} $1 == "too-long"
      Goto too_long
    ${EndIf}
    ${If} $0 == ""
      Goto done
    ${EndIf}
    StrLen $1 $0
    IntOp $1 $1 + 2
    ${If} $1 >= ${NSIS_MAX_STRLEN}
      Goto too_long
    ${EndIf}

    ${WordReplace} ";$0;" ";$R9;" ";" "+" $1
    ${If} $1 == ";$0;"
      Goto done
    ${EndIf}
    ; Drop the separators added around the value above.
    StrCpy $1 $1 "" 1
    StrCpy $1 $1 -1
    WriteRegExpandStr HKCU "Environment" "Path" $1
    !insertmacro SURJECTION_BROADCAST_ENVIRONMENT
    Goto done

    too_long:
    DetailPrint "${SURJECTION_PATH_TOO_LONG}"
    MessageBox MB_ICONINFORMATION|MB_OK "${SURJECTION_PATH_TOO_LONG}$\r$\n$\r$\nRemove this folder from it by hand:$\r$\n$R9" /SD IDOK

    done:
    Pop $1
    Pop $0
    Pop $R9
  FunctionEnd
!macroend
!insertmacro SURJECTION_REMOVE_FROM_USER_PATH_FUNCTION ""
!insertmacro SURJECTION_REMOVE_FROM_USER_PATH_FUNCTION "un."


; Loadout 1.0.x (the product's former name) installed per user under the
; uninstall key "Loadout", usually in %LOCALAPPDATA%\Programs\Loadout. Before
; installing, close it and remove its program files, shortcuts, uninstall
; entry and PATH entry, so one product stays installed and `loadout` on PATH
; is the new shim. Its data folder %LOCALAPPDATA%\Loadout is never touched:
; `surject migrate loadout` (SurjectionMigrateLoadout) moves it afterwards.
; Runs silently, so the in-app updater's /UPDATE passive flow works too.
; Only files Loadout installed are deleted, and the folder only if it is then
; empty, since the user could have picked any folder.
!define SURJECTION_LEGACY_UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Loadout"
; Written out: this file is included before the template defines MANUKEY.
!define SURJECTION_LEGACY_PRODUCTKEY "Software\DailenG\Loadout"

; Closes agent-loadout-app.exe and loadout.exe only when their executable is
; inside the old Loadout folder ($R8); a loadout.exe anywhere else (cargo
; install, the new shim) keeps running. PowerShell gets the folder through
; the environment and the code through -Command, so no script file is needed
; (execution policy and AppLocker script rules apply to files), and it uses
; only cmdlets and operators allowed in Constrained Language mode.
; Clobbers $R0.
Function SurjectionCloseLegacyProcesses
  DetailPrint "Closing Loadout programs started from $R8 (the app, and any loadout exec MCP servers a client started from there): their files must be removed. Clients restart those servers through the new launcher."
  System::Call 'kernel32::SetEnvironmentVariable(t "SURJECTION_LEGACY_DIR", t "$R8")'
  nsExec::ExecToLog `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command $$ErrorActionPreference = 'Stop'; $$d = $$env:SURJECTION_LEGACY_DIR.TrimEnd('\'); $$found = @(Get-CimInstance -ClassName Win32_Process | Where-Object { ($$_.Name -eq 'agent-loadout-app.exe' -or $$_.Name -eq 'loadout.exe') -and $$_.ExecutablePath -and ((Split-Path -Parent $$_.ExecutablePath).TrimEnd('\') -ieq $$d) }); foreach ($$p in $$found) { Write-Output ('Closing {0} (process {1})' -f $$p.ExecutablePath, $$p.ProcessId); Stop-Process -Id $$p.ProcessId -Force -ErrorAction SilentlyContinue }; if ($$found.Count -gt 0) { Start-Sleep -Milliseconds 500 }; exit 0`
  Pop $R0
  System::Call 'kernel32::SetEnvironmentVariable(t "SURJECTION_LEGACY_DIR", p 0)'
  ${If} $R0 != 0
    DetailPrint "Could not check for running Loadout programs ($R0); a file still in use is left in $R8."
  ${EndIf}
FunctionEnd

; Removes one Loadout shortcut if it points at the old app ($R8), unpinning
; it first, and sets FLAG to 1. Clobbers $0 to $3.
!macro SURJECTION_REMOVE_LEGACY_SHORTCUT LNK FLAG
  ${If} ${FileExists} "${LNK}"
    !insertmacro IsShortcutTarget "${LNK}" "$R8\agent-loadout-app.exe"
    Pop $0
    ${If} $0 = 1
      !insertmacro UnpinShortcut "${LNK}"
      Delete "${LNK}"
      StrCpy ${FLAG} 1
    ${EndIf}
  ${EndIf}
!macroend

Function SurjectionRemoveLegacyLoadout
  Push $0
  Push $1
  Push $2
  Push $3
  Push $R0
  Push $R7
  Push $R8
  StrCpy $SurjectionLegacyStartMenu 0
  StrCpy $SurjectionLegacyDesktop 0

  StrCpy $R7 "0"
  ClearErrors
  EnumRegValue $R0 HKCU "${SURJECTION_LEGACY_UNINSTKEY}" 0
  ${IfNot} ${Errors}
    StrCpy $R7 "1"
  ${EndIf}

  ReadRegStr $R8 HKCU "${SURJECTION_LEGACY_UNINSTKEY}" "InstallLocation"
  ${If} $R8 == ""
    ReadRegStr $R0 HKCU "${SURJECTION_LEGACY_UNINSTKEY}" "UninstallString"
    ${If} $R0 != ""
      ${WordReplace} $R0 '"' "" "+" $R0
      ${GetParent} $R0 $R8
    ${EndIf}
  ${EndIf}
  ${WordReplace} $R8 '"' "" "+" $R8
  ${If} $R8 == ""
    StrCpy $R8 "$LOCALAPPDATA\Programs\Loadout"
  ${EndIf}
  StrCpy $R0 $R8 1 -1
  ${If} $R0 == "\"
    StrCpy $R8 $R8 -1
  ${EndIf}

  ${If} $R7 == "0"
  ${AndIfNot} ${FileExists} "$R8\agent-loadout-app.exe"
    Goto done
  ${EndIf}
  ; Never the data folders.
  ${If} $R8 == "$LOCALAPPDATA\Loadout"
  ${OrIf} $R8 == "$LOCALAPPDATA\Surjection"
    Goto registry
  ${EndIf}

  DetailPrint "Removing Loadout (the former name of Surjection) from $R8. Its data is kept."
  Call SurjectionCloseLegacyProcesses

  Delete "$R8\agent-loadout-app.exe"
  Delete "$R8\loadout.exe"
  Delete "$R8\uninstall.exe"
  RMDir /r "$R8\agent-skill\loadout"
  RMDir "$R8\agent-skill"
  ; Installing into the old folder itself: the folder and its PATH entry stay
  ; (Surjection uses both).
  StrCpy $R0 $INSTDIR 1 -1
  ${If} $R0 == "\"
    StrCpy $R0 $INSTDIR -1
  ${Else}
    StrCpy $R0 $INSTDIR
  ${EndIf}
  ${If} $R8 != $R0
    RMDir "$R8"
    Push $R8
    Call SurjectionRemoveFromUserPath
  ${EndIf}

  registry:
  ; Shortcuts Loadout created (Start menu, optional folder, desktop), only
  ; when they point at the old app.
  ReadRegStr $R0 HKCU "${SURJECTION_LEGACY_PRODUCTKEY}" "Start Menu Folder"
  ${If} $R0 != ""
    !insertmacro SURJECTION_REMOVE_LEGACY_SHORTCUT "$SMPROGRAMS\$R0\Loadout.lnk" $SurjectionLegacyStartMenu
    RMDir "$SMPROGRAMS\$R0"
  ${EndIf}
  !insertmacro SURJECTION_REMOVE_LEGACY_SHORTCUT "$SMPROGRAMS\Loadout.lnk" $SurjectionLegacyStartMenu
  !insertmacro SURJECTION_REMOVE_LEGACY_SHORTCUT "$DESKTOP\Loadout.lnk" $SurjectionLegacyDesktop

  DeleteRegKey HKCU "${SURJECTION_LEGACY_UNINSTKEY}"
  DeleteRegKey HKCU "${SURJECTION_LEGACY_PRODUCTKEY}"

  done:
  Pop $R8
  Pop $R7
  Pop $R0
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Moves the Loadout data folder and repairs client entries (`surject migrate
; loadout`). It is idempotent and also runs at the first start of the CLI or
; app, so a failure here is logged and never fails the install.
Function SurjectionMigrateLoadout
  Push $0
  ${If} ${FileExists} "$INSTDIR\surject.exe"
    DetailPrint "Running surject migrate loadout"
    nsExec::ExecToLog '"$INSTDIR\surject.exe" migrate loadout --quiet'
    Pop $0
    ${If} $0 != 0
      DetailPrint "surject migrate loadout did not finish ($0). It runs again the next time Surjection starts."
    ${EndIf}
  ${EndIf}
  Pop $0
FunctionEnd
