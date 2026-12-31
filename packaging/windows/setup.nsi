; The installer for Windows, for one person: no administrator is asked for or needed.
;
; What it does to the computer, and all of it:
;   %LOCALAPPDATA%\Programs\Maia           the program, its licences and uninstall.exe
;   Maia in the start menu                 one shortcut
;   HKCU\...\CurrentVersion\Uninstall\Maia the entry in "Installed apps"
; It registers no file types, starts nothing with Windows, adds nothing to Explorer and leaves PATH
; alone. The uninstaller takes away the three things above by name, and nothing else: a file that
; somebody else put into the folder stays, and so do Maia's settings. Where another program of the
; same name has one of those places, nothing is installed.
;
; Folders of other programs open in Maia only once the person turns that on in Maia, which writes it
; to HKCU\Software\Classes. Installing over a Maia that has them leaves that as it is. The uninstaller
; gives them back before it deletes anything, and does that by itself: Maia may not start any more.
;
; tools/package-windows.sh gives VERSION, NUMBERS, SOURCE and OUTFILE.

Unicode true
ManifestDPIAware true
ManifestSupportedOS Win10
RequestExecutionLevel user
SetCompressor /SOLID lzma
CRCCheck force
; A file that cannot be written ends it. Nobody is asked to go on without, and /S does not either.
AllowSkipFiles off

!include "MUI2.nsh"
!include "WinVer.nsh"
!include "x64.nsh"
!include "FileFunc.nsh"

!define ENTRY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Maia"
!define PUBLISHER "yappologistic"
!define PAGE "https://github.com/yappologistic/Maia"

Name "Maia"
OutFile "${OUTFILE}"
BrandingText "Maia ${VERSION}"

VIProductVersion "${NUMBERS}"
VIAddVersionKey "ProductName" "Maia"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "Installs Maia"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "LegalCopyright" "GPL-3.0-or-later"

!define MUI_ICON "${SOURCE}\maia.ico"
!define MUI_UNICON "${SOURCE}\maia.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TEXT "Maia ${VERSION} is installed for you alone, into$\r$\n$INSTDIR$\r$\n$\r$\nNothing else on this computer is changed: no file types, nothing that starts with Windows, no administrator."
!define MUI_FINISHPAGE_RUN "$INSTDIR\maia.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open Maia"
!define MUI_UNCONFIRMPAGE_TEXT_TOP "Maia is removed from this computer, and folders open as they did before it. Your settings stay in case you come back, in$\r$\n$APPDATA\Maia and $LOCALAPPDATA\Maia. Delete those two yourself if you do not want them."

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; The folder is always this one. It is not asked for, and neither /D= on the command line nor the
; place where the uninstaller lies changes it: files are written and deleted here by name, which
; must never happen in a folder with other things.
!macro OwnFolder
  SetShellVarContext current
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Maia"
!macroend

; Ends it because of `WHAT`, which something else put there.
!macro LeaveAlone WHAT
  MessageBox MB_OK|MB_ICONSTOP "${WHAT}$\r$\n$\r$\nThis is not from Maia's installer, so nothing was changed. Move it away or remove the program it belongs to, then try again." /SD IDOK
  SetErrorLevel 4
  Quit
!macroend

!macro LeaveFileAlone PATH
  ${If} ${FileExists} "${PATH}"
    !insertmacro LeaveAlone "${PATH}"
  ${EndIf}
!macroend

; Waits until nobody runs the program: Windows does not let a file that runs be written.
!macro WaitUntilClosed
  ${Do}
    ${IfNot} ${FileExists} "$INSTDIR\maia.exe"
      ${ExitDo}
    ${EndIf}
    ClearErrors
    FileOpen $0 "$INSTDIR\maia.exe" a
    ${IfNot} ${Errors}
      FileClose $0
      ${ExitDo}
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Maia is open. Close it, then choose Retry." \
      /SD IDCANCEL IDRETRY +3
    SetErrorLevel 2
    Quit
  ${Loop}
!macroend

; Gives `FROM`, if it is there, the name `TO`, which nothing may have. Tries for ten seconds: a virus scanner holds what
; was just written for a moment.
!macro Move FROM TO
  StrCpy $0 0
  ${Do}
    Rename "${FROM}" "${TO}"
    ${IfNot} ${FileExists} "${FROM}"
    ${OrIf} $0 >= 40
      ${ExitDo}
    ${EndIf}
    Sleep 250
    IntOp $0 $0 + 1
  ${Loop}
!macroend

; Ends it with the file `FILE` that was there before in its place, and without the new one.
!macro NotReplaced FILE NEW
  Delete "$INSTDIR\${NEW}"
  SetErrorLevel 2
  Abort "${FILE} is in use and could not be replaced. Close Maia and try again."
!macroend

; What opens folders for this person. crates/maia-desktop/src/sys/windows/openers.rs says what Maia
; writes there and how it keeps what was there before; the two have to be changed together.
!define KINDS "Software\Classes"
!define KEPT "Software\io.github.yappologistic.Maia"
; What only one program at a time does.
!define CHANGING "Local\io.github.yappologistic.Maia.folders"
; For the calls below: HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, and the rights to read and to write what
; programs of 64 bits see. This one has 32, and Windows shows those another CLSID.
!define OWN -2147483647
!define EVERYBODYS -2147483646
!define MAY_READ 0x20119
!define MAY_WRITE 0x2011F
; ERROR_FILE_NOT_FOUND and ERROR_NO_MORE_ITEMS
!define NOT_THERE 2
!define NO_MORE 259
; Room for the longest name that a value can have, with the nul at its end, in letters of two bytes.
!define LONGEST_NAME 16384

; Sets `RESULT` to 0 when the key is not there, else to 1, also when that cannot be said.
!macro HasKey ROOT KEY RESULT
  System::Call 'advapi32::RegOpenKeyExW(p ${ROOT}, w "${KEY}", i 0, i ${MAY_READ}, *p 0 r8) i .r9'
  StrCpy ${RESULT} 1
  ${If} $9 = 0
    System::Call 'advapi32::RegCloseKey(p r8)'
  ${ElseIf} $9 = ${NOT_THERE}
    StrCpy ${RESULT} 0
  ${EndIf}
!macroend

; The next three set $9 to 0 when all of it was done.

; Copies all that is in the key `FROM` to `TO`, with each value of the kind that it is. Who may do
; what with the keys is not copied: RegCopyTree does that too, and is refused where a program may
; write a key and not say that.
!macro CopyKey FROM TO
  System::Call 'advapi32::RegOpenKeyExW(p ${OWN}, w "${FROM}", i 0, i ${MAY_READ}, *p 0 r8) i .r9'
  ${If} $9 = 0
    System::Call 'advapi32::RegCreateKeyExW(p ${OWN}, w "${TO}", i 0, p 0, i 0, i ${MAY_WRITE}, p 0, *p 0 r7, p 0) i .r9'
    ${If} $9 = 0
      Call un.CopyAll
      System::Call 'advapi32::RegCloseKey(p r7)'
    ${EndIf}
    System::Call 'advapi32::RegCloseKey(p r8)'
  ${EndIf}
!macroend

; Has the value without a name of the key `TO` be as the one of `FROM`, of any kind, or not there. It
; is written over the one that was there, so that it is one of the two at any time.
!macro CopyValue FROM TO
  StrCpy $6 0
  System::Call 'advapi32::RegOpenKeyExW(p ${OWN}, w "${FROM}", i 0, i ${MAY_READ}, *p 0 r8) i .r9'
  ${If} $9 = 0
    System::Call 'advapi32::RegQueryValueExW(p r8, p 0, p 0, p 0, p 0, *i 0 r6) i .r9'
    ${If} $9 = 0
      ; Two more, for one that is empty gets no room at all.
      IntOp $5 $6 + 2
      System::Alloc $5
      Pop $5
      System::Call 'advapi32::RegQueryValueExW(p r8, p 0, p 0, *i 0 r4, p r5, *i r6 r6) i .r9'
    ${EndIf}
    System::Call 'advapi32::RegCloseKey(p r8)'
  ${EndIf}
  ${If} $9 = 0
    System::Call 'advapi32::RegOpenKeyExW(p ${OWN}, w "${TO}", i 0, i ${MAY_WRITE}, *p 0 r8) i .r9'
    ${If} $9 = 0
      System::Call 'advapi32::RegSetValueExW(p r8, p 0, i 0, i r4, p r5, i r6) i .r9'
      System::Call 'advapi32::RegCloseKey(p r8)'
    ${EndIf}
    System::Free $5
  ${ElseIf} $9 = ${NOT_THERE}
    DeleteRegValue HKCU "${TO}" ""
    StrCpy $9 0
  ${EndIf}
!macroend

; Gives the key `FROM`, which is in `FOLDER`, the name `TO` there, in one step.
!macro RenameKey FOLDER FROM TO
  System::Call 'advapi32::RegOpenKeyExW(p ${OWN}, w "${FOLDER}", i 0, i ${MAY_WRITE}, *p 0 r8) i .r9'
  ${If} $9 = 0
    System::Call 'advapi32::RegRenameKey(p r8, w "${FROM}", w "${TO}") i .r9'
    System::Call 'advapi32::RegCloseKey(p r8)'
  ${EndIf}
!macroend

; Goes back with Maia still there and with what was kept, when the last of these was not done.
!macro OrStay
  ${If} $9 <> 0
    StrCpy $R8 1
    Return
  ${EndIf}
!macroend

; The same when the key `KEY` is there and cannot be read.
!macro OrStayUnread KEY
  System::Call 'advapi32::RegOpenKeyExW(p ${OWN}, w "${KEY}", i 0, i ${MAY_READ}, *p 0 r8) i .r9'
  ${If} $9 = 0
    System::Call 'advapi32::RegCloseKey(p r8)'
  ${ElseIf} $9 <> ${NOT_THERE}
    StrCpy $R8 1
    Return
  ${EndIf}
!macroend

; Copies the values in the open key $8 and the keys below it to the open key $7, and sets $9 to 0 when
; all of it was done. Names and values stay in memory, as NSIS cuts long texts.
Function un.CopyAll
  System::Call 'advapi32::RegQueryInfoKeyW(p r8, p 0, p 0, p 0, p 0, p 0, p 0, p 0, p 0, *i 0 r6, p 0, p 0) i .r9'
  ${If} $9 <> 0
    Return
  ${EndIf}
  IntOp $6 $6 + 1
  System::Alloc $6
  Pop $5
  IntOp $4 ${LONGEST_NAME} * 2
  System::Alloc $4
  Pop $4
  StrCpy $3 0
  ${Do}
    System::Call 'advapi32::RegEnumValueW(p r8, i r3, p r4, *i ${LONGEST_NAME}, p 0, *i 0 r2, p r5, *i r6 r1) i .r9'
    ${If} $9 = 0
      System::Call 'advapi32::RegSetValueExW(p r7, p r4, i 0, i r2, p r5, i r1) i .r9'
    ${EndIf}
    IntOp $3 $3 + 1
  ${LoopUntil} $9 <> 0
  ${If} $9 = ${NO_MORE}
    StrCpy $3 0
    ${Do}
      System::Call 'advapi32::RegEnumKeyExW(p r8, i r3, p r4, *i ${LONGEST_NAME}, p 0, p 0, p 0, p 0) i .r9'
      ${If} $9 = 0
        System::Call 'advapi32::RegOpenKeyExW(p r8, p r4, i 0, i ${MAY_READ}, *p 0 r2) i .r9'
        ${If} $9 = 0
          System::Call 'advapi32::RegCreateKeyExW(p r7, p r4, i 0, p 0, i 0, i ${MAY_WRITE}, p 0, *p 0 r1, p 0) i .r9'
          ${If} $9 = 0
            ; The one for these two uses all of the same variables.
            System::Store "S"
            StrCpy $8 $2
            StrCpy $7 $1
            Call un.CopyAll
            Push $9
            System::Store "L"
            Pop $9
            System::Call 'advapi32::RegCloseKey(p r1)'
          ${EndIf}
          System::Call 'advapi32::RegCloseKey(p r2)'
        ${EndIf}
      ${EndIf}
      IntOp $3 $3 + 1
    ${LoopUntil} $9 <> 0
  ${EndIf}
  System::Free $4
  System::Free $5
  ${If} $9 = ${NO_MORE}
    StrCpy $9 0
  ${EndIf}
FunctionEnd

; Gives back which program opens `NAME`, as far as it is Maia's still: that is so where the verb
; `VERB` in the key `ABOVE` runs a Maia with `ARGUMENTS`. `LEADS` is 1 where Maia made it the one for a
; double click.
!macro GiveBack NAME ABOVE VERB LEADS ARGUMENTS
  StrCpy $R0 "${KEPT}\${NAME}"
  StrCpy $R1 "${KINDS}\${ABOVE}"
  StrCpy $R2 "${VERB}"
  StrCpy $R3 '"$INSTDIR\maia.exe"${ARGUMENTS}'
  StrCpy $R7 ${LEADS}
  Call un.GiveBack
!macroend

; Takes $R0, $R1, $R2, $R3 and $R7 as above. Sets $R9 to 1 when it changed something, and $R8 to 1 when
; Maia is still there or not all was given back. What was kept is there then as well.
Function un.GiveBack
  ; What cannot be read comes as an empty text below, by which Maia's verb would be somebody else's.
  ; Where nothing was kept Maia changed nothing, so that nobody else's keys keep Maia here.
  !insertmacro HasKey ${OWN} "$R0" $0
  ${If} $0 = 1
    !insertmacro OrStayUnread "$R0"
    !insertmacro OrStayUnread "$R0\Before"
    !insertmacro OrStayUnread "$R0\Before\$R2"
    !insertmacro OrStayUnread "$R0\Before\$R2\command"
    !insertmacro OrStayUnread "$R1"
    !insertmacro OrStayUnread "$R1\$R2"
    !insertmacro OrStayUnread "$R1\$R2\command"
  ${EndIf}
  ReadRegDWORD $R4 HKCU "$R0" "Whole"
  ; Whose verb is there: Maia's, somebody else's, or nobody's.
  StrCpy $R5 "theirs"
  ReadRegStr $0 HKCU "$R1\$R2\command" ""
  Call un.IsMaia
  ReadRegStr $2 HKCU "$R1\$R2\command" "DelegateExecute"
  ${If} $1 = 1
  ${AndIf} $2 == ""
    StrCpy $R5 "ours"
  ${ElseIf} $R4 != 1
    ; Nothing was changed there.
    DeleteRegKey HKCU "$R0"
    Return
  ${Else}
    !insertmacro HasKey ${OWN} "$R1\$R2" $1
    ${If} $1 = 0
      StrCpy $R5 "nobody's"
    ${EndIf}
  ${EndIf}
  StrCpy $R9 1
  DeleteRegKey HKCU "$R1\Maia.new"
  DeleteRegKey HKCU "$R1\Maia.old"

  ; Whether it was Maia that said what a double click does. "none" is what Windows itself has there.
  StrCpy $R6 0
  ReadRegStr $0 HKCU "$R1" ""
  ${If} $R7 = 0
    ; Whatever it says, it is not from Maia.
  ${ElseIf} $0 == "none"
    StrCpy $R6 1
  ${ElseIf} $0 == $R2
  ${AndIf} $R5 != "theirs"
    StrCpy $R6 1
  ${EndIf}

  ${If} $R5 != "theirs"
    ; First, while there is a verb: with the name of one that is missing Windows takes any other.
    ${If} $R6 = 1
      ClearErrors
      WriteRegStr HKCU "$R1" "" "none"
      ${If} ${Errors}
        StrCpy $R8 1
        Return
      ${EndIf}
    ${EndIf}
    ; What was there is made whole under another name. Cut off in it, the next run starts again: half
    ; a verb with the right name would look like somebody else's.
    ; One whose program was removed since would open nothing, where Explorer does.
    ReadRegStr $0 HKCU "$R0\Before\$R2\command" ""
    Call un.StillRuns
    !insertmacro HasKey ${OWN} "$R0\Before\$R2" $0
    ${If} $0 = 1
    ${AndIf} $1 = 1
      !insertmacro CopyKey "$R0\Before\$R2" "$R1\Maia.new"
      !insertmacro OrStay
    ${EndIf}
    ; Each in one step, so that there is never a verb that runs nothing.
    ${If} $R5 == "ours"
      !insertmacro RenameKey "$R1" "$R2" "Maia.old"
      !insertmacro OrStay
    ${EndIf}
    !insertmacro HasKey ${OWN} "$R1\Maia.new" $0
    ${If} $0 = 1
      !insertmacro RenameKey "$R1" "Maia.new" "$R2"
      !insertmacro OrStay
    ${EndIf}
    DeleteRegKey HKCU "$R1\Maia.old"
  ${EndIf}

  ${If} $R6 = 1
    ReadRegStr $0 HKCU "$R0\Before" ""
    StrCpy $1 1
    ${If} $0 != ""
    ${AndIf} $0 != "none"
      Call un.StillLeads
    ${EndIf}
    ${If} $1 = 1
      !insertmacro CopyValue "$R0\Before" "$R1"
      !insertmacro OrStay
    ${Else}
      DeleteRegValue HKCU "$R1" ""
    ${EndIf}
  ${EndIf}

  ; The keys that were made for it, when nothing is in them. Where nobody knows, any that is empty.
  ClearErrors
  ReadRegDWORD $R4 HKCU "$R0" "Made"
  ${If} ${Errors}
    StrCpy $R4 9
  ${EndIf}
  ${DoWhile} $R4 > 0
    ${If} $R1 == "${KINDS}"
      ${ExitDo}
    ${EndIf}
    DeleteRegKey /ifnosubkeys /ifnovalues HKCU "$R1"
    ${un.GetParent} "$R1" $R1
    IntOp $R4 $R4 - 1
  ${Loop}
  ; Windows has the kinds in another file than what was kept and writes each when it likes. They have
  ; to be on the disk before that and Maia are deleted, for the power may go at any time.
  System::Call 'advapi32::RegOpenKeyExW(p ${OWN}, w "${KINDS}", i 0, i ${MAY_READ}, *p 0 r8) i .r9'
  ${If} $9 = 0
    System::Call 'advapi32::RegFlushKey(p r8) i .r9'
    System::Call 'advapi32::RegCloseKey(p r8)'
  ${EndIf}
  !insertmacro OrStay
  DeleteRegKey HKCU "$R0"
FunctionEnd

; Sets $1 to 1 when the command $0 runs Maia as $R3 does, else to 0. Where something was kept, which
; $R4 says, a Maia did that, so any maia.exe is one, wherever it is: the folder may have moved since.
Function un.IsMaia
  StrCpy $1 1
  ${If} $0 == $R3
    Return
  ${EndIf}
  StrCpy $1 0
  StrCpy $2 $0 1
  StrCpy $3 $0 2 2
  ${If} $R4 != 1
  ${OrIf} $2 != '"'
  ${OrIf} $3 != ":\"
    Return
  ${EndIf}
  ; What follows the folder has to be the same in both.
  StrLen $2 '"$INSTDIR'
  StrCpy $3 $R3 "" $2
  StrLen $2 $3
  StrCpy $4 $0 "" -$2
  ${If} $4 != $3
    Return
  ${EndIf}
  ; And what is before that has to be one folder: not another program that is given a maia.exe.
  StrCpy $4 $0 -$2
  StrCpy $2 0
  ${Do}
    IntOp $2 $2 + 1
    StrCpy $3 $4 1 $2
    ${If} $3 == '"'
    ${OrIf} $3 == "%"
      Return
    ${EndIf}
  ${LoopUntil} $3 == ""
  StrCpy $1 1
FunctionEnd

; Sets $1 to 0 when the program of the command $0 is gone. That can be said only of a whole path in
; quotes; for any other command it is 1.
Function un.StillRuns
  StrCpy $1 1
  StrCpy $2 $0 1
  StrCpy $3 $0 2 2
  ${If} $2 != '"'
  ${OrIf} $3 != ":\"
    Return
  ${EndIf}
  StrCpy $2 1
  ${Do}
    IntOp $2 $2 + 1
    StrCpy $3 $0 1 $2
    ${If} $3 == "%"
    ${OrIf} $3 == ""
      Return
    ${EndIf}
  ${LoopUntil} $3 == '"'
  IntOp $2 $2 - 1
  StrCpy $3 $0 $2 1
  ; This program has 32 bits, and Windows shows those another System32, in which most of them are not.
  ${DisableX64FSRedirection}
  ${IfNot} ${FileExists} $3
    StrCpy $1 0
  ${EndIf}
  ${EnableX64FSRedirection}
FunctionEnd

; Sets $1 to 1 when what $0 names for a double click is there in the key $R1 and runs still, else to
; 0. It is a verb or a list of them, of which Windows takes the first that it finds.
Function un.StillLeads
  StrCpy $1 0
  StrCpy $4 $0
  ; All of it first, for a name may have a space in it.
  StrCpy $5 $0
  ${Do}
    ${If} $5 != ""
      !insertmacro HasKey ${OWN} "$R1\$5" $1
      ${If} $1 = 0
        !insertmacro HasKey ${EVERYBODYS} "$R1\$5" $1
      ${EndIf}
    ${EndIf}
    ${If} $1 = 1
      ReadRegStr $0 HKCU "$R1\$5\command" ""
      ${If} $0 == ""
        ReadRegStr $0 HKLM "$R1\$5\command" ""
      ${EndIf}
      Call un.StillRuns
      Return
    ${EndIf}
    ${If} $4 == ""
      Return
    ${EndIf}
    ; The next one, off what is left of the list.
    StrCpy $5 ""
    ${Do}
      StrCpy $3 $4 1
      StrCpy $4 $4 "" 1
      ${If} $3 == ","
      ${OrIf} $3 == " "
      ${OrIf} $3 == ""
        ${ExitDo}
      ${EndIf}
      StrCpy $5 "$5$3"
    ${Loop}
  ${Loop}
FunctionEnd

; Has folders open in what opened them before Maia. Where that cannot be, Maia stays.
!macro GiveFoldersBack
  StrCpy $R8 0
  StrCpy $R9 0
  SetRegView 64
  ; One at a time, as Maia does it. It is never given back, so that no Maia turns it on once more
  ; before everything is removed; it goes when this ends. SYNCHRONIZE and MUTEX_MODIFY_STATE.
  System::Call 'kernel32::CreateMutexExW(p 0, w "${CHANGING}", i 0, i 0x100001) p .r0'
  System::Call 'kernel32::WaitForSingleObject(p r0, i 10000) i .r1'
  ; WAIT_OBJECT_0, and WAIT_ABANDONED from one that ended without giving it back.
  ${If} $1 <> 0
  ${AndIf} $1 <> 128
    SetErrorLevel 2
    Abort "A Maia is changing what opens folders. Nothing was removed. Try again."
  ${EndIf}
  !insertmacro GiveBack "Directory" "Directory\shell" "open" 1 ' "%1"'
  !insertmacro GiveBack "Drive" "Drive\shell" "open" 1 ' "%1"'
  !insertmacro GiveBack "Keys" "CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell" "opennewwindow" 0 ""
  DeleteRegKey /ifnosubkeys /ifnovalues HKCU "${KEPT}"
  SetRegView lastused
  ${If} $R9 = 1
    ; SHCNE_ASSOCCHANGED: Explorer asks anew what opens things.
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  ${EndIf}
  ${If} $R8 = 1
    SetErrorLevel 2
    Abort "Windows did not let folders be given back to what opened them before Maia. Nothing was removed. Try again."
  ${EndIf}
!macroend

Function .onInit
  ${IfNot} ${AtLeastWin10}
  ${OrIf} ${AtMostWin10}
  ${AndIfNot} ${AtLeastBuild} 17763
    MessageBox MB_OK|MB_ICONSTOP "Maia needs Windows 10 version 1809 or newer." /SD IDOK
    SetErrorLevel 3
    Quit
  ${EndIf}
  ${IfNot} ${RunningX64}
  ${AndIfNot} ${IsNativeARM64}
    MessageBox MB_OK|MB_ICONSTOP "Maia needs a 64-bit Windows." /SD IDOK
    SetErrorLevel 3
    Quit
  ${EndIf}
  !insertmacro OwnFolder
  ReadRegStr $0 HKCU "${ENTRY}" "Publisher"
  ${If} $0 != "${PUBLISHER}"
    ReadRegStr $1 HKCU "${ENTRY}" "DisplayName"
    ${If} "$0$1" != ""
      !insertmacro LeaveAlone "$1 ($0)"
    ${EndIf}
    !insertmacro LeaveFileAlone "$INSTDIR\maia.exe"
    !insertmacro LeaveFileAlone "$INSTDIR\maia.new"
    !insertmacro LeaveFileAlone "$INSTDIR\maia.old"
    !insertmacro LeaveFileAlone "$INSTDIR\uninstall.exe"
    !insertmacro LeaveFileAlone "$INSTDIR\uninstall.new"
    !insertmacro LeaveFileAlone "$INSTDIR\LICENSE.txt"
    !insertmacro LeaveFileAlone "$INSTDIR\THIRD-PARTY-NOTICES.txt"
    !insertmacro LeaveFileAlone "$SMPROGRAMS\Maia.lnk"
  ${EndIf}
  !insertmacro WaitUntilClosed
FunctionEnd

Function un.onInit
  !insertmacro OwnFolder
  !insertmacro WaitUntilClosed
FunctionEnd

Section "Maia"
  SetOutPath "$INSTDIR"
  ; First, as it says that what is here is ours: the next one goes on where this was interrupted.
  WriteRegStr HKCU "${ENTRY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${ENTRY}" "DisplayName" "Maia"
  WriteRegStr HKCU "${ENTRY}" "DisplayIcon" "$INSTDIR\maia.exe"
  WriteRegStr HKCU "${ENTRY}" "URLInfoAbout" "${PAGE}"
  WriteRegStr HKCU "${ENTRY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${ENTRY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${ENTRY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${ENTRY}" "NoModify" 1
  WriteRegDWORD HKCU "${ENTRY}" "NoRepair" 1

  ; Before anything else is replaced: the one of an older Maia, or half of one, gives no folders back
  ; to what opened them. The new one takes its place in one step, and is tried for ten seconds as above.
  ClearErrors
  WriteUninstaller "$INSTDIR\uninstall.new"
  ${If} ${Errors}
    !insertmacro NotReplaced "uninstall.exe" "uninstall.new"
  ${EndIf}
  StrCpy $0 0
  ${Do}
    ; MOVEFILE_REPLACE_EXISTING
    System::Call 'kernel32::MoveFileExW(w "$INSTDIR\uninstall.new", w "$INSTDIR\uninstall.exe", i 1) i .r1'
    ${If} $1 <> 0
      ${ExitDo}
    ${EndIf}
    ${If} $0 >= 40
      !insertmacro NotReplaced "uninstall.exe" "uninstall.new"
    ${EndIf}
    Sleep 250
    IntOp $0 $0 + 1
  ${Loop}
  File "${SOURCE}\LICENSE.txt"
  File "${SOURCE}\THIRD-PARTY-NOTICES.txt"
  ; An earlier try may have ended while the program was aside.
  ${IfNot} ${FileExists} "$INSTDIR\maia.exe"
    Rename "$INSTDIR\maia.old" "$INSTDIR\maia.exe"
  ${EndIf}
  Delete "$INSTDIR\maia.old"
  ; Written beside the one that is there, which goes on working when the disk is full. That one then
  ; goes aside, and comes back when the new one cannot have its place.
  File "/oname=maia.new" "${SOURCE}\maia.exe"
  !insertmacro Move "$INSTDIR\maia.exe" "$INSTDIR\maia.old"
  ${If} ${FileExists} "$INSTDIR\maia.exe"
    !insertmacro NotReplaced "maia.exe" "maia.new"
  ${EndIf}
  !insertmacro Move "$INSTDIR\maia.new" "$INSTDIR\maia.exe"
  ${IfNot} ${FileExists} "$INSTDIR\maia.exe"
    !insertmacro Move "$INSTDIR\maia.old" "$INSTDIR\maia.exe"
    !insertmacro NotReplaced "maia.exe" "maia.new"
  ${EndIf}
  Delete "$INSTDIR\maia.old"
  CreateShortcut "$SMPROGRAMS\Maia.lnk" "$INSTDIR\maia.exe"
  ; SHCNE_ASSOCCHANGED: Explorer keeps the icon of a file by its path, and would go on showing that
  ; of the Maia that was here.
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'

  WriteRegStr HKCU "${ENTRY}" "DisplayVersion" "${VERSION}"
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${ENTRY}" "EstimatedSize" $0
SectionEnd

Section "Uninstall"
  ; First: a folder must never open in a program that is gone.
  !insertmacro GiveFoldersBack
  Delete "$SMPROGRAMS\Maia.lnk"
  Delete "$INSTDIR\maia.exe"
  Delete "$INSTDIR\maia.new"
  Delete "$INSTDIR\maia.old"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\THIRD-PARTY-NOTICES.txt"
  Delete "$INSTDIR\uninstall.exe"
  Delete "$INSTDIR\uninstall.new"
  ; Only when nothing is left in it.
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${ENTRY}"
SectionEnd
