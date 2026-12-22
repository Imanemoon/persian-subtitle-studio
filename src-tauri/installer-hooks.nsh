; SubSync Studio - NSIS installer hooks
; - حذف فونت‌های کاربری متعلق به SubSync هنگام uninstall (طبق manifest)
; - ثبت/حذف هویت اعلان برنامه (AUMID) برای نمایش «SubSync Studio» با آیکون خودش

!macro NSIS_HOOK_PREINSTALL
!macroend

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "Software\Classes\AppUserModelId\com.subsync.studio" "DisplayName" "SubSync Studio"
  WriteRegStr HKCU "Software\Classes\AppUserModelId\com.subsync.studio" "IconUri" "$INSTDIR\resources\icons\notification.png"
  WriteRegStr HKCU "Software\Classes\AppUserModelId\com.subsync.studio" "IconBackgroundColor" "0"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DetailPrint "Removing SubSync Studio user fonts and notification identity..."
  IfFileExists "$INSTDIR\persian-subtitle-studio.exe" 0 subsync_cleanup_keys
  nsExec::ExecToLog '"$INSTDIR\persian-subtitle-studio.exe" --uninstall-fonts'
subsync_cleanup_keys:
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\com.subsync.studio"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
!macroend
