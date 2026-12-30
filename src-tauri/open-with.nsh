; Offers the program for .mpp files under "Open with" in Windows, and takes that back when it is removed.
; Only that: which program opens them when they are double-clicked stays as it is. So the key for .mpp gets no value
; and no file type of ours, only the name of the program in its list.
; https://learn.microsoft.com/windows/win32/shell/app-registration

!define OPEN_WITH "Software\Classes\Applications\${MAINBINARYNAME}.exe"
!define MPP "Software\Classes\.mpp"

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr SHCTX "${OPEN_WITH}" "FriendlyAppName" "${PRODUCTNAME}"
  WriteRegStr SHCTX "${OPEN_WITH}\SupportedTypes" ".mpp" ""
  WriteRegStr SHCTX "${OPEN_WITH}\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
  WriteRegStr SHCTX "${MPP}\OpenWithList\${MAINBINARYNAME}.exe" "" ""
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; Not when an older version makes room for this one.
  ${If} $UpdateMode <> 1
    DeleteRegKey SHCTX "${OPEN_WITH}"
    DeleteRegKey SHCTX "${MPP}\OpenWithList\${MAINBINARYNAME}.exe"
    ; What is left of the key goes only when nobody else has anything in it.
    DeleteRegKey /ifempty SHCTX "${MPP}\OpenWithList"
    DeleteRegKey /ifempty SHCTX "${MPP}"
  ${EndIf}
!macroend
