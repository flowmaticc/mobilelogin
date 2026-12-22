#!/usr/bin/env bash
# Pruebas de regresión de G1, G2, G4, G5, G6 y G7 de packaging/mobilelogin-gdm (docs/analisis/mobilelogin-gdm.md).
# SOLO en una VM o contenedor desechable, como root. Trabaja en un espacio de montaje propio
# con una COPIA de /etc/pam.d encima, así que no toca la configuración real.
# Necesita en /etc/pam.d: sudo, sudo-i, sshd, gdm-password y polkit-1 (o en /usr/lib/pam.d).
set -u
[[ $EUID -eq 0 ]] || { echo "ejecútalo como root, en una VM"; exit 2; }
if [[ -z "${ML_GDM_TEST_NS:-}" ]]; then
  ML_GDM_TEST_NS=1 exec unshare -m "$0" "$@"
fi
cd "$(dirname "$0")/.."
G=packaging/mobilelogin-gdm
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
cp -a /etc/pam.d "$d/orig"; rm -f "$d"/orig/*.orig-mobilelogin
cp -a "$d/orig" "$d/pam"; mount --bind "$d/pam" /etc/pam.d
# El guion exige que exista el módulo; si no está instalado, se simula dentro de este espacio.
if ! ls /usr/lib/*/security/pam_mobilelogin.so >/dev/null 2>&1; then
  sec=$(dirname "$(ls /usr/lib/*/security/pam_unix.so | head -n1)"); mount -t tmpfs tmpfs "$sec"; : > "$sec/pam_mobilelogin.so"
fi
fallos=0
chk(){ if [[ "$2" == "$3" ]]; then echo "OK   $1"; else echo "FALLA $1 (obtenido: $3; esperado: $2)"; fallos=1; fi; }
reset(){ rm -rf "$d/pam"/* "$d/pam"/.[!.]* 2>/dev/null; cp -a "$d/orig/." /etc/pam.d/; }
iguales(){ diff -r -x '*.orig-mobilelogin' "$d/orig" /etc/pam.d >/dev/null && echo si || echo no; }

reset; sh $G on all >/dev/null 2>&1; sh $G strict all >/dev/null 2>&1; sh $G off all >/dev/null 2>&1
chk "ida y vuelta (on, strict, off) deja todo idéntico" si "$(iguales)"

# G1: si awk falla, ningún fichero queda vacío y el guion avisa con error
reset; mkdir "$d/shim"; printf '#!/bin/sh\nexit 1\n' > "$d/shim/awk"; chmod +x "$d/shim/awk"
PATH="$d/shim:$PATH" sh $G on sudo >/dev/null 2>&1; rc=$?
chk "G1 awk falla: salida distinta de 0" si "$([[ $rc -ne 0 ]] && echo si || echo no)"
chk "G1 awk falla: sudo y sudo-i intactos" si "$(iguales)"
for f in sudo sudo-i; do chk "G1 $f no vacío" si "$([[ -s /etc/pam.d/$f ]] && echo si || echo no)"; done

# G2: leyendo sudo sin parar mientras se alterna on/off, nunca debe verse ausente o vacío
reset; ( for i in $(seq 1 150); do sh $G on sudo >/dev/null 2>&1; sh $G off sudo >/dev/null 2>&1; done ) &
W=$!; malas=0
while kill -0 $W 2>/dev/null; do [[ -s /etc/pam.d/sudo ]] || malas=$((malas+1)); done
chk "G2 lecturas con sudo ausente o vacío" 0 "$malas"

# G4: un enlace simbólico se conserva y se escribe su destino
reset; mv /etc/pam.d/sudo /etc/pam.d/sudo.real; ln -s sudo.real /etc/pam.d/sudo
sh $G on sudo >/dev/null 2>&1
chk "G4 sudo sigue siendo enlace" si "$([[ -L /etc/pam.d/sudo ]] && echo si || echo no)"
chk "G4 el destino lleva la línea" 1 "$(grep -c pam_mobilelogin /etc/pam.d/sudo.real)"
# G5: «strict gdm» pedido expresamente es un error; dentro de «all» no lo es
reset; sh $G strict gdm >/dev/null 2>&1; rc=$?
chk "G5 strict gdm devuelve error" si "$([[ $rc -ne 0 ]] && echo si || echo no)"
sh $G strict all >/dev/null 2>&1; rc=$?
chk "G5 strict all sigue valiendo" 0 "$rc"

# G6: un comentario del administrador que nombra el módulo no cuenta ni se borra
reset; echo '# prueba antes con pam_mobilelogin.so, luego lo quité' >> /etc/pam.d/sudo
chk "G6 el comentario no activa MobileLogin" off "$(sh $G status-all | awk '$1=="sudo"{print $2}')"
sh $G on sudo >/dev/null 2>&1; sh $G off sudo >/dev/null 2>&1
chk "G6 el comentario sobrevive a on y off" 1 "$(grep -c '^# prueba antes con pam_mobilelogin.so' /etc/pam.d/sudo)"

# G7: tras «off» no quedan copias .orig-mobilelogin
reset; sh $G on all >/dev/null 2>&1; sh $G off all >/dev/null 2>&1
chk "G7 sin copias .orig tras off" 0 "$(ls /etc/pam.d | grep -c 'orig-mobilelogin')"
exit $fallos
