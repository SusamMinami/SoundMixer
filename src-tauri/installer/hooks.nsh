; 调音专家 installer styling.
; Included by the Tauri NSIS template before the MUI pages are declared,
; so the MUI2 defaults can be overridden here.
!ifndef MUI_ABORTWARNING
  !define MUI_ABORTWARNING
!endif

!ifdef MUI_BGCOLOR
  !undef MUI_BGCOLOR
!endif
!define MUI_BGCOLOR "F2F2F0"

!ifdef MUI_TEXTCOLOR
  !undef MUI_TEXTCOLOR
!endif
!define MUI_TEXTCOLOR "191919"

!ifdef MUI_INSTFILESPAGE_COLORS
  !undef MUI_INSTFILESPAGE_COLORS
!endif
!define MUI_INSTFILESPAGE_COLORS "191919 F2F2F0"

!define MUI_WELCOMEPAGE_TITLE "安装调音专家"
!define MUI_WELCOMEPAGE_TEXT "空间布局 · 房间校正 · 上混 · 高频修复$\r$\n$\r$\n将调音专家安装到本机，点击「下一步」继续。"

!define MUI_FINISHPAGE_TITLE "调音专家已安装就绪"
!define MUI_FINISHPAGE_TEXT "点击「完成」结束安装。"
