; Ganchos del instalador NSIS de Tauri (bundle > windows > nsis > installerHooks).

; Al actualizar, la app lanza el instalador con /ABRIR para que abra la versión nueva al acabar.
; No se usa el /R de Tauri: abre la app a través del Explorador (RunAsUser) y el instalador se
; quedaba colgado en «Installation Complete» («No responde») aunque la app ya estuviera abierta.
; Exec crea el proceso y sigue sin esperarlo, así que el instalador se cierra solo.
; Con --tras-actualizar la app espera a que el instalador termine y se pone delante.
!macro NSIS_HOOK_POSTINSTALL
  Push $R8
  Push $R9
  ${GetParameters} $R8
  ClearErrors
  ${GetOptions} $R8 "/ABRIR" $R9
  ${IfNot} ${Errors}
    Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --tras-actualizar'
  ${EndIf}
  Pop $R9
  Pop $R8
!macroend
