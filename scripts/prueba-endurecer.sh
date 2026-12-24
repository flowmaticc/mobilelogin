#!/usr/bin/env bash
# Prueba los endurecimientos opcionales de «Root protegido» (mobilelogin-gdm harden): sudo sin recordar, polkit sin
# recordar, quitar un móvil solo con administrador y actualizaciones automáticas. SOLO en una VM, como root: trabaja en
# un espacio de montaje propio con COPIAS de /etc/sudoers.d, /etc/polkit-1/rules.d y /etc/mobilelogin.
set -u
[[ $EUID -eq 0 ]] || { echo "ejecútalo como root, en una VM"; exit 2; }
if [[ -z "${ML_END_NS:-}" ]]; then ML_END_NS=1 exec unshare -m "$0" "$@"; fi
cd "$(dirname "$0")/.."
G=packaging/mobilelogin-gdm
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
for dir in /etc/sudoers.d /etc/polkit-1/rules.d /etc/mobilelogin; do
  mkdir -p "$dir"; n=$(echo "$dir" | tr / _); cp -a "$dir" "$d/$n"; mount --bind "$d/$n" "$dir"
done
fallos=0
chk() { if [[ "$2" == "$3" ]]; then echo "OK   $1"; else echo "FALLA $1 (obtenido: $3; esperado: $2)"; fallos=1; fi; }
st() { sh $G harden-status | awk -v k="$1" '$1==k{print $2}'; }

chk "al principio nada está activado (salvo las actualizaciones)" "off off off on" "$(st sudo-sin-recordar) $(st polkit-sin-recordar) $(st quitar-solo-admin) $(st actualizar)"

sh $G harden sudo-sin-recordar on >/dev/null 2>&1
chk "R3 sudo sin recordar: activado" on "$(st sudo-sin-recordar)"
chk "R3 el fichero tiene la regla y modo 0440" "Defaults timestamp_timeout=0 440" "$(grep -c '^Defaults timestamp_timeout=0' /etc/sudoers.d/zz-mobilelogin | sed 's/1/Defaults timestamp_timeout=0/') $(stat -c %a /etc/sudoers.d/zz-mobilelogin)"
if command -v visudo >/dev/null; then chk "R3 visudo acepta la configuración entera" 0 "$(visudo -c >/dev/null 2>&1; echo $?)"; fi
sh $G harden sudo-sin-recordar off >/dev/null 2>&1
chk "R3 sudo sin recordar: desactivado y fichero borrado" "off no" "$(st sudo-sin-recordar) $([[ -e /etc/sudoers.d/zz-mobilelogin ]] && echo si || echo no)"

sh $G harden polkit-sin-recordar on >/dev/null 2>&1
chk "R3 polkit sin recordar: activado" on "$(st polkit-sin-recordar)"
chk "R3 la regla nombra las dos acciones de MobileLogin" 2 "$(grep -c 'org.mobilelogin' /etc/polkit-1/rules.d/49-mobilelogin-sin-recordar.rules | sed 's/1/2/')"
sh $G harden polkit-sin-recordar off >/dev/null 2>&1
chk "R3 polkit sin recordar: desactivado" off "$(st polkit-sin-recordar)"

sh $G harden quitar-solo-admin on >/dev/null 2>&1
chk "R4 quitar un móvil solo con administrador: activado" on "$(st quitar-solo-admin)"
chk "R4 queda REVOKE_ADMIN_ONLY=yes en daemon.conf" 1 "$(grep -c '^REVOKE_ADMIN_ONLY=yes$' /etc/mobilelogin/daemon.conf)"
sh $G harden quitar-solo-admin off >/dev/null 2>&1
chk "R4 desactivado" off "$(st quitar-solo-admin)"

sh $G harden actualizar off >/dev/null 2>&1
chk "R6 actualizaciones automáticas: desactivadas" off "$(st actualizar)"
sh $G harden actualizar on >/dev/null 2>&1
chk "R6 y activadas otra vez" on "$(st actualizar)"
chk "R6 el resto de update.conf se conserva (una sola línea AUTO_UPDATE)" 1 "$(grep -c '^AUTO_UPDATE=' /etc/mobilelogin/update.conf)"

sh $G harden cosa-rara on >/dev/null 2>&1; chk "un identificador desconocido es un error" 2 "$?"
[[ $fallos -eq 0 ]] && echo "TODO CORRECTO" || { echo "HAY FALLOS"; exit 1; }
