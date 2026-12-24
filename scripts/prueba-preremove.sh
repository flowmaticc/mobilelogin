#!/usr/bin/env bash
# Prueba de packaging/lib/pre-remove: aunque «mobilelogin-gdm off all» falle, no debe quedar ninguna línea
# de MobileLogin en /etc/pam.d (apuntaría a un módulo que se borra y rompería sudo, polkit o ssh).
# SOLO en una VM, como root. Trabaja en un espacio de montaje propio con una COPIA de /etc/pam.d.
set -u
[[ $EUID -eq 0 ]] || { echo "ejecútalo como root, en una VM"; exit 2; }
if [[ -z "${ML_PRE_NS:-}" ]]; then ML_PRE_NS=1 exec unshare -m "$0" "$@"; fi
cd "$(dirname "$0")/.."
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
cp -a /etc/pam.d "$d/pam"; mount --bind "$d/pam" /etc/pam.d
mkdir "$d/bin"
# Órdenes de pega: nada de esto toca el sistema real.
for c in systemctl semodule; do printf '#!/bin/sh\nexit 0\n' > "$d/bin/$c"; done
printf '#!/bin/sh\nexit 1\n' > "$d/gdm-roto"; printf '#!/bin/sh\nexit 0\n' > "$d/fw"; chmod +x "$d"/bin/* "$d/gdm-roto" "$d/fw"
ls /usr/sbin/mobilelogin-gdm /usr/sbin/mobilelogin-firewall >/dev/null 2>&1 || { echo "falta mobilelogin instalado en la VM"; exit 2; }
mount --bind "$d/gdm-roto" /usr/sbin/mobilelogin-gdm; mount --bind "$d/fw" /usr/sbin/mobilelogin-firewall
fallos=0
chk() { if [[ "$2" == "$3" ]]; then echo "OK   $1"; else echo "FALLA $1 (obtenido: $3; esperado: $2)"; fallos=1; fi; }
# Estado «malo»: líneas de MobileLogin en varios ficheros PAM y un comentario del administrador que lo nombra.
echo 'auth    required        pam_mobilelogin.so mode=wait require timeout=30' >> /etc/pam.d/sudo
echo 'auth    [success=done default=ignore]   pam_mobilelogin.so mode=wait timeout=20' >> /etc/pam.d/polkit-1 2>/dev/null || true
echo 'auth    required        pam_mobilelogin.so mode=wait require timeout=30' >> /etc/pam.d/sshd
echo '# esto menciona pam_mobilelogin.so pero es un comentario' >> /etc/pam.d/sudo
PATH="$d/bin:$PATH" sh packaging/lib/pre-remove >/dev/null 2>&1
chk "no queda ninguna línea activa de MobileLogin" 0 "$(grep -rEc '^[[:blank:]]*[^#[:blank:]].*pam_mobilelogin\.so' /etc/pam.d | awk -F: '{s+=$2} END{print s+0}')"
chk "el comentario del administrador se conserva" 1 "$(grep -c '^# esto menciona pam_mobilelogin.so' /etc/pam.d/sudo)"
[[ $fallos -eq 0 ]] && echo "TODO CORRECTO" || { echo "HAY FALLOS"; exit 1; }
