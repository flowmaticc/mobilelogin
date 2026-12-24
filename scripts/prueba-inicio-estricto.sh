#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Comportamiento REAL de «contraseña y móvil» al iniciar sesión (3.3): los servicios gdm-password (pantalla de inicio y de
# bloqueo) y login (consola) del propio sistema, con las líneas que pone `mobilelogin-gdm strict gdm|login --confirmado`, el módulo
# PAM recién compilado, un mobilelogind de pruebas y un móvil simulado. pamtester pasa solo por la pila de autenticación
# (no abre el saludo gráfico de GDM). SOLO en una VM o contenedor desechable, como root, con GDM instalado: trabaja en un espacio
# de montaje propio (copia de /etc/pam.d, /run/mobilelogin y el módulo) y crea el usuario mltest.
set -u
[[ $EUID -eq 0 ]] || { echo "ejecútalo como root, en una VM"; exit 2; }
if ! systemd-detect-virt -q 2>/dev/null && [[ "${ML_ES_UNA_VM:-}" != 1 ]]; then
  echo "Este guion modifica el sistema (usuarios, PAM, servicios): ejecútalo SOLO en una VM o contenedor desechable." >&2
  echo "Si lo es y no se detecta como tal, repite con ML_ES_UNA_VM=1." >&2
  exit 2
fi
if [[ -z "${ML_INICIO_NS:-}" ]]; then ML_INICIO_NS=1 exec unshare -m "$0" "$@"; fi
cd "$(dirname "$0")/.."
B="${B:-$PWD/target/debug}"
for x in mobilelogind mobilelogin-ctl phone-sim; do [[ -x "$B/$x" ]] || { echo "falta $B/$x (cargo build)"; exit 2; }; done
command -v pamtester >/dev/null || { echo "falta pamtester"; exit 2; }
[[ -f /etc/pam.d/gdm-password || -f /usr/lib/pam.d/gdm-password ]] || { echo "falta gdm-password (instala GDM)"; exit 2; }
G=packaging/mobilelogin-gdm
d=$(mktemp -d); chmod 755 "$d"; PW='Bueno-123'; fallos=0; pids=()
limpiar() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; wait 2>/dev/null; userdel -r mltest 2>/dev/null; rm -rf "$d"; }
trap limpiar EXIT
# Espacio propio: copia de /etc/pam.d, /run/mobilelogin vacío y el módulo recién compilado encima del instalado.
cp -a /etc/pam.d "$d/pam"; mount --bind "$d/pam" /etc/pam.d
for n in gdm-password login sudo; do   # servicios del sistema fuera de /etc/pam.d (openSUSE)
  [[ -f /etc/pam.d/$n ]] || for v in /usr/lib/pam.d /usr/etc/pam.d; do [[ -f $v/$n ]] && { cp -a "$v/$n" /etc/pam.d/$n; break; }; done
done
mkdir -p /run/mobilelogin; mount -t tmpfs tmpfs /run/mobilelogin
gcc -O2 -fPIC -shared -Wall -Wextra -Werror -o "$d/pam_ml.so" pam/pam_mobilelogin.c -lpam || exit 2
MODDST="$(ls /usr/lib/*/security/pam_mobilelogin.so /usr/lib64/security/pam_mobilelogin.so 2>/dev/null | head -n1)"
if [[ -z "$MODDST" ]]; then sec=$(dirname "$(ls /usr/lib/*/security/pam_unix.so /usr/lib64/security/pam_unix.so | head -n1)"); mount -t tmpfs tmpfs "$sec"; MODDST="$sec/pam_mobilelogin.so"; fi
: > "$d/placeholder"; [[ -e "$MODDST" ]] || : > "$MODDST"; mount --bind "$d/pam_ml.so" "$MODDST"
userdel -r mltest 2>/dev/null; useradd -m -s /bin/false mltest && echo "mltest:$PW" | chpasswd
"$B/mobilelogind" --db "$d/db.sqlite" --socket /run/mobilelogin/ctl.sock --listen 127.0.0.1:47291 --allow-unattested --no-revocation-check --connect-grace 1 >"$d/mld.log" 2>&1 & pids+=($!)
for _ in $(seq 50); do [[ -S /run/mobilelogin/ctl.sock ]] && break; sleep 0.1; done
CTL=("$B/mobilelogin-ctl" --socket /run/mobilelogin/ctl.sock)
PAY=$("${CTL[@]}" pair --user mltest --json) || { echo "no se pudo crear el código"; exit 2; }
"$B/phone-sim" --state "$d/dev.json" pair --payload "$PAY" --name "Simulador" >/dev/null || { echo "no se pudo vincular el simulador"; exit 2; }
MOVIL=""
movil() {  # movil approve|deny|ninguno
  [[ -n "$MOVIL" ]] && { kill "$MOVIL" 2>/dev/null; wait "$MOVIL" 2>/dev/null; MOVIL=""; }
  [[ "$1" == ninguno ]] && return
  "$B/phone-sim" --state "$d/dev.json" listen --auto "$1" >/dev/null 2>&1 & MOVIL=$!; pids+=($MOVIL)
  for _ in $(seq 50); do "${CTL[@]}" devices 2>/dev/null | grep -qi conectado && break; sleep 0.1; done; sleep 0.5
}
caso() {  # caso SERVICIO CONTRASEÑA ESPERADO(entra|no) DESCRIPCIÓN
  local rc; printf '%s\n' "$2" | timeout 60 pamtester "$1" mltest authenticate >/dev/null 2>&1; rc=$?
  local got=no; [[ $rc -eq 0 ]] && got=entra
  if [[ "$got" == "$3" ]]; then echo "OK   $1 · $4 → $got"; else echo "FALLA $1 · $4 → $got (esperado $3)"; fallos=1; fi
}

echo "== gdm-password con «móvil o contraseña» (on): el móvil solo NO basta aquí (entra por gdm-ovirtcred)"
sh $G on gdm >/dev/null 2>&1
movil approve;  caso gdm-password "mala" no "el móvil aprueba, contraseña mala"
movil ninguno;  caso gdm-password "$PW" entra "contraseña buena, sin móvil"
echo "== gdm-password con «contraseña y móvil» (strict gdm --confirmado)"
sh $G strict gdm --confirmado >/dev/null 2>&1; echo "   (modo: $(sh $G status-all | awk '$1=="gdm"{print $2}'); gdm-ovirtcred existe: $([[ -f /etc/pam.d/gdm-ovirtcred ]] && echo sí || echo no))"
[[ -f /etc/pam.d/gdm-ovirtcred ]] && { echo "FALLA gdm-ovirtcred sigue existiendo en strict"; fallos=1; } || echo "OK   gdm-ovirtcred no existe: entrar solo con el móvil ya no vale"
movil approve;  caso gdm-password "$PW" entra "móvil aprueba, contraseña buena"
                caso gdm-password "mala" no "móvil aprueba, contraseña mala"
movil deny;     caso gdm-password "$PW" no "móvil rechaza, contraseña buena"
movil ninguno;  caso gdm-password "$PW" no "sin móvil conectado, contraseña buena"
sh $G off gdm >/dev/null 2>&1
movil ninguno;  caso gdm-password "$PW" entra "tras «off gdm»: contraseña sola"

if [[ -f /etc/pam.d/login ]]; then
  echo "== login (consola) con «contraseña y móvil»"
  sh $G strict login --confirmado >/dev/null 2>&1
  movil approve;  caso login "$PW" entra "móvil aprueba, contraseña buena"
                  caso login "mala" no "móvil aprueba, contraseña mala"
  movil ninguno;  caso login "$PW" no "sin móvil, contraseña buena"
  sh $G off login >/dev/null 2>&1
  movil ninguno;  caso login "$PW" entra "tras «off login»: contraseña sola"
fi
[[ $fallos -eq 0 ]] && echo "TODO CORRECTO" || { echo "HAY FALLOS"; exit 1; }
