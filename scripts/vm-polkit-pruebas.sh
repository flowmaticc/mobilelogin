#!/usr/bin/env bash
# SOLO PARA LA VM DE PRUEBAS: deja que el usuario de pruebas use las acciones de
# MobileLogin sin escribir la contraseña en el diálogo de polkit, para poder
# automatizar las pruebas de la interfaz. Nunca instalar en un equipo real.
#   vm-polkit-pruebas.sh on|off
set -euo pipefail
R=/etc/polkit-1/rules.d/49-mobilelogin-solo-pruebas.rules
case "${1:-}" in
  on)
    sudo tee "$R" >/dev/null <<EOF
// SOLO VM DE PRUEBAS de MobileLogin. Borrar con: vm-polkit-pruebas.sh off
polkit.addRule(function (action, subject) {
  if ((action.id == "org.mobilelogin.manage" || action.id == "org.mobilelogin.gdm") &&
      subject.user == "$(whoami)") {
    return polkit.Result.YES;
  }
});
EOF
    echo "Regla de pruebas activada para $(whoami)." ;;
  off)
    sudo rm -f "$R"
    echo "Regla de pruebas eliminada: polkit vuelve a pedir la contraseña." ;;
  *) echo "Uso: $0 on|off" >&2; exit 2 ;;
esac
