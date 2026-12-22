; SubSync Studio — NSIS installer hooks
; فقط فونت‌های کاربری که خود SubSync نصب کرده (طبق manifest) هنگام uninstall حذف می‌شوند.
; نصب فونت‌ها در اولین اجرای برنامه/شروع هر اجرا به‌صورت idempotent انجام می‌شود.

!macro NSIS_HOOK_PREINSTALL
!macroend

!macro NSIS_HOOK_POSTINSTALL
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DetailPrint "Removing SubSync Studio user fonts..."
  IfFileExists "$INSTDIR\persian-subtitle-studio.exe" 0 subsync_fonts_done
  nsExec::ExecToLog '"$INSTDIR\persian-subtitle-studio.exe" --uninstall-fonts'
subsync_fonts_done:
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
!macroend
