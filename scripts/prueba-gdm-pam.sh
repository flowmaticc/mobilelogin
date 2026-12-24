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
# openSUSE (y otras) guardan los servicios PAM del sistema en /usr/lib/pam.d y no en /etc/pam.d: para que estas
# pruebas, que editan /etc/pam.d/NOMBRE directamente, tengan los ficheros, se copian aquí los que falten.
for n in sudo sudo-i sshd gdm-password polkit-1; do
  [[ -f "$d/orig/$n" ]] && continue
  for v in /usr/lib/pam.d /usr/etc/pam.d /usr/share/pam.d; do [[ -f "$v/$n" ]] && { cp -a "$v/$n" "$d/orig/$n"; break; }; done
done
cp -a "$d/orig" "$d/pam"; mount --bind "$d/pam" /etc/pam.d
# El guion exige que exista el módulo; si no está instalado, se simula dentro de este espacio.
# (Debian/Ubuntu: /usr/lib/<arquitectura>/security; Fedora, RHEL y openSUSE: /usr/lib64/security.)
if ! ls /usr/lib/*/security/pam_mobilelogin.so /usr/lib64/security/pam_mobilelogin.so >/dev/null 2>&1; then
  sec=$(dirname "$(ls /usr/lib/*/security/pam_unix.so /usr/lib64/security/pam_unix.so 2>/dev/null | head -n1)")
  mount -t tmpfs tmpfs "$sec"; : > "$sec/pam_mobilelogin.so"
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
for f in sudo sudo-i; do [[ -f /etc/pam.d/$f ]] || continue; chk "G1 $f no vacío" si "$([[ -s /etc/pam.d/$f ]] && echo si || echo no)"; done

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

# R1: un «sufficient» antes de la línea de contraseña puede saltarse el móvil: strict se rechaza
# (se inserta antes de la línea de contraseña, sea «@include common-auth» o «auth include system-auth»)
reset; awk '!d && ($0 ~ /^@include[[:blank:]]+common-auth/ || $0 ~ /^auth[[:blank:]]+(include|substack)[[:blank:]]/) {print "auth sufficient pam_permit.so"; d=1} {print}' /etc/pam.d/sudo > "$d/sudo.r1" && cat "$d/sudo.r1" > /etc/pam.d/sudo
sh $G strict sudo >/dev/null 2>&1; rc=$?
chk "R1 strict con un sufficient previo devuelve error" si "$([[ $rc -ne 0 ]] && echo si || echo no)"
chk "R1 sudo sigue sin línea del móvil" 0 "$(grep -c '^[^#]*pam_mobilelogin' /etc/pam.d/sudo)"
# R1: con @include common-auth, strict lo convierte en substack y off lo deja idéntico
reset; if grep -q '^@include common-auth' /etc/pam.d/sudo; then
  sh $G strict sudo >/dev/null 2>&1
  chk "R1 @include pasa a substack" 1 "$(grep -c '^auth[[:blank:]]*substack[[:blank:]]*common-auth' /etc/pam.d/sudo)"
  chk "R1 ya no queda @include common-auth" 0 "$(grep -c '^@include common-auth' /etc/pam.d/sudo)"
  sh $G off sudo >/dev/null 2>&1
  chk "R1 off devuelve sudo a su forma original" si "$(iguales)"
fi

# R2: strict solo en sudo avisa de que polkit permite quitarlo con la contraseña; en los dos, no avisa
# (solo si el sistema tiene polkit: en un servidor mínimo no hay «polkit-1» y el aviso no aplica)
if [[ -f /etc/pam.d/polkit-1 ]]; then
reset; aviso=$(sh $G strict sudo 2>&1 >/dev/null | grep -c 'mismo modo')
chk "R2 aviso con strict solo en sudo" 1 "$aviso"
aviso=$(sh $G strict polkit 2>&1 >/dev/null | grep -c 'mismo modo')
chk "R2 sin aviso con strict en sudo y polkit" 0 "$aviso"
fi

# U2: sin móvil activo, strict avisa (se simula mobilelogin-ctl sin móviles)
reset; mkdir -p "$d/ctl"; printf '#!/bin/sh\necho "No hay móviles emparejados."\n' > "$d/ctl/mobilelogin-ctl"; chmod +x "$d/ctl/mobilelogin-ctl"
aviso=$(PATH="$d/ctl:$PATH" sh $G strict all 2>&1 >/dev/null | grep -c 'ningún móvil')
chk "U2 aviso de strict sin móviles vinculados" 1 "$aviso"
printf '#!/bin/sh\necho "abc  Pixel  usuario jose  activo  emparejado hoy  atestación: ok"\n' > "$d/ctl/mobilelogin-ctl"
reset; aviso=$(PATH="$d/ctl:$PATH" sh $G strict all 2>&1 >/dev/null | grep -c 'ningún móvil')
chk "U2 sin aviso con un móvil activo" 0 "$aviso"

# 3.3: «contraseña y móvil» al iniciar sesión (gdm) y en la consola (login): solo si se pide con --confirmado
if [[ -f /etc/pam.d/gdm-password ]]; then   # (un servidor sin GNOME no tiene gdm-password)
reset; sh $G strict gdm >/dev/null 2>&1; rc=$?
chk "3.3 strict gdm sin --confirmado: error y no cambia nada" si "$([[ $rc -ne 0 && $(iguales) == si ]] && echo si || echo no)"
reset; sh $G on gdm >/dev/null 2>&1
chk "3.3 con gdm «on» existe gdm-ovirtcred (entrar solo con el móvil)" si "$([[ -f /etc/pam.d/gdm-ovirtcred ]] && echo si || echo no)"
sh $G strict gdm --confirmado >/dev/null 2>&1; rc=$?
chk "3.3 strict gdm --confirmado funciona" 0 "$rc"
chk "3.3 gdm queda en strict" strict "$(sh $G status-all | awk '$1=="gdm"{print $2}')"
chk "3.3 y se quita gdm-ovirtcred (el móvil solo ya no basta)" no "$([[ -f /etc/pam.d/gdm-ovirtcred ]] && echo si || echo no)"
chk "3.3 la línea obligatoria va en gdm-password" 1 "$(grep -c 'mode=wait require' /etc/pam.d/gdm-password)"
sh $G off gdm >/dev/null 2>&1
chk "3.3 off gdm lo deja todo idéntico" si "$(iguales)"
sh $G strict all >/dev/null 2>&1
chk "3.3 «strict all» no toca gdm" off "$(sh $G status-all | awk '$1=="gdm"{print $2}')"
fi
if [[ -f /etc/pam.d/login ]]; then
  reset; sh $G on all >/dev/null 2>&1
  chk "3.3 «on all» no toca la consola (login)" off "$(sh $G status-all | awk '$1=="login"{print $2}')"
  sh $G strict login >/dev/null 2>&1; rc=$?
  chk "3.3 strict login sin --confirmado: error" si "$([[ $rc -ne 0 ]] && echo si || echo no)"
  sh $G strict login --confirmado >/dev/null 2>&1
  chk "3.3 strict login --confirmado" strict "$(sh $G status-all | awk '$1=="login"{print $2}')"
  sh $G off login >/dev/null 2>&1; sh $G off all >/dev/null 2>&1
  chk "3.3 off login y off all lo dejan todo idéntico" si "$(iguales)"
fi

[[ $fallos -eq 0 ]] && echo "TODO CORRECTO" || { echo "HAY FALLOS"; exit 1; }
