; Windows Defender Firewall rules for Bridge (QUIC + LAN Discovery Beacon).
; Added on install for Private profiles; removed cleanly on uninstall.

!macro NSIS_HOOK_POSTINSTALL
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="Bridge (QUIC UDP 47800)"'
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="Bridge (Discovery UDP 47801)"'
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="Bridge Daemon (Private)"'
  nsExec::ExecToLog 'netsh advfirewall firewall add rule name="Bridge (QUIC UDP 47800)" dir=in action=allow protocol=UDP localport=47800 profile=private enable=yes'
  nsExec::ExecToLog 'netsh advfirewall firewall add rule name="Bridge (Discovery UDP 47801)" dir=in action=allow protocol=UDP localport=47801 profile=private enable=yes'
  IfFileExists "$INSTDIR\bridged.exe" 0 +2
    nsExec::ExecToLog 'netsh advfirewall firewall add rule name="Bridge Daemon (Private)" dir=in action=allow program="$INSTDIR\bridged.exe" profile=private enable=yes'
  ; Flush Windows Explorer / Taskbar icon cache so updated app icons appear immediately.
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="Bridge (QUIC UDP 47800)"'
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="Bridge (Discovery UDP 47801)"'
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="Bridge Daemon (Private)"'
!macroend
