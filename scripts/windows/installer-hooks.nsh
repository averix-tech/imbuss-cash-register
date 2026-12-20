; Ergänzungen zum NSIS-Installer der Imbuss-bude-Kasse (Tauri 2).
;
; Die Kassendaten liegen pro Windows-Benutzer unter
; %LOCALAPPDATA%\at.imbuss-bude.kasse (Umsätze, Journal, RKSV-Daten,
; automatische Sicherungen). Sie unterliegen der Aufbewahrungspflicht und
; dürfen weder bei einem Update noch bei der Deinstallation verschwinden.
; Die Tauri-Vorlage bietet beim Deinstallieren ein Kästchen „App-Daten
; löschen“ und den Schalter /DELETEAPPDATA an. Beides wird hier vor dem
; Entfernen der Programmdateien unwirksam gemacht.

!macro NSIS_HOOK_PREUNINSTALL
  StrCpy $DeleteAppDataCheckboxState 0
  DetailPrint "Kassendaten bleiben erhalten: %LOCALAPPDATA%\${BUNDLEID}"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  DetailPrint "Kassendaten werden pro Windows-Benutzer unter %LOCALAPPDATA%\${BUNDLEID} gespeichert."
!macroend
