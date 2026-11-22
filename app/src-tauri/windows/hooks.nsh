; Étapes personnalisées de l'installeur Windows (NSIS).

; À la désinstallation, retire les tâches planifiées de l'application (sauvegardes et
; surveillance). Sans cela, elles resteraient dans le Planificateur de tâches et
; pointeraient vers un programme supprimé. Pas pendant une mise à jour : les plans
; doivent continuer à tourner.
; Les sauvegardes déjà faites sur les disques ne sont jamais touchées.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    nsExec::Exec `powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -Command "Get-ScheduledTask -TaskPath '\Kagibi Backup\' -ErrorAction SilentlyContinue | Unregister-ScheduledTask -Confirm:$$false"`
    Pop $0
  ${EndIf}
!macroend
