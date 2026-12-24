#!/usr/bin/env bash
# Matriz de pruebas de PAM con el móvil simulado: aprobar, rechazar, sin respuesta, sin móvil,
# sin servicio, contraseña buena y mala, y el móvil de OTRO usuario. Cubre las dos líneas que
# mobilelogin-gdm pone en sudo, polkit y sshd (WAIT_LINE y STRICT_LINE).
#
# SOLO en una VM o contenedor desechable, como root: crea los usuarios mltest y mltest2 y los
# servicios /etc/pam.d/mlt-wait y mlt-strict, y arranca un mobilelogind PROPIO (puerto 47290,
# --allow-unattested) sin tocar el instalado. Todo se borra al terminar.
# Necesita: gcc libpam0g-dev pamtester, y compilados mobilelogind, mobilelogin-ctl y phone-sim
# (cargo build) en $B (por defecto target/debug).
set -u
[[ $EUID -eq 0 ]] || { echo "ejecútalo como root, en una VM"; exit 2; }
# Este guion crea usuarios, toca /etc/pam.d y para o sustituye servicios: solo en una máquina virtual o contenedor desechable.
if ! systemd-detect-virt -q 2>/dev/null && [[ "${ML_ES_UNA_VM:-}" != 1 ]]; then
  echo "Este guion modifica el sistema (usuarios, PAM, servicios): ejecútalo SOLO en una VM o contenedor desechable." >&2
  echo "Si lo es y no se detecta como tal, repite con ML_ES_UNA_VM=1." >&2
  exit 2
fi
cd "$(dirname "$0")/.."
B="${B:-$PWD/target/debug}"
for x in mobilelogind mobilelogin-ctl phone-sim; do [[ -x "$B/$x" ]] || { echo "falta $B/$x (cargo build)"; exit 2; }; done
command -v pamtester >/dev/null || { echo "falta pamtester"; exit 2; }
D=$(mktemp -d); chmod 755 "$D"; SOCK=$D/ctl.sock; PW='Bueno-123'; fallos=0
pids=()
limpiar() {
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; wait 2>/dev/null
  rm -f /etc/pam.d/mlt-wait /etc/pam.d/mlt-strict; userdel -r mltest 2>/dev/null; userdel -r mltest2 2>/dev/null; rm -rf "$D"
}
trap limpiar EXIT
gcc -O2 -fPIC -shared -Wall -Wextra -Werror -o "$D/pam_ml.so" pam/pam_mobilelogin.c -lpam || exit 2
for u in mltest mltest2; do userdel -r $u 2>/dev/null; useradd -m -s /bin/false $u && echo "$u:$PW" | chpasswd; done

# Servicios: mismas líneas que mobilelogin-gdm, con el socket de prueba y pam_unix como contraseña.
cat > /etc/pam.d/mlt-wait <<PAM
auth [success=done default=ignore] $D/pam_ml.so socket=$SOCK mode=wait timeout=6
auth required pam_unix.so
PAM
cat > /etc/pam.d/mlt-strict <<PAM
auth required pam_unix.so
auth required $D/pam_ml.so socket=$SOCK mode=wait require timeout=6
PAM

demonio() { "$B/mobilelogind" --db "$D/db.sqlite" --socket "$SOCK" --listen 127.0.0.1:47290 --allow-unattested --no-revocation-check >"$D/mld.log" 2>&1 & DPID=$!; pids+=("$DPID"); for _ in $(seq 50); do [[ -S $SOCK ]] && break; sleep 0.1; done; }
demonio
PAY=$("$B/mobilelogin-ctl" --socket "$SOCK" pair --user mltest --json) || { echo "no se pudo crear el código"; exit 2; }
"$B/phone-sim" --state "$D/dev.json" pair --payload "$PAY" --name "Simulador prueba" >/dev/null || { echo "no se pudo vincular el simulador"; exit 2; }

MOVIL=""
movil() {  # movil approve|deny|ignore|ninguno
  [[ -n "$MOVIL" ]] && { kill "$MOVIL" 2>/dev/null; wait "$MOVIL" 2>/dev/null; MOVIL=""; }
  [[ "$1" == ninguno ]] && return
  "$B/phone-sim" --state "$D/dev.json" listen --auto "$1" >/dev/null 2>&1 & MOVIL=$!
  for _ in $(seq 50); do "$B/mobilelogin-ctl" --socket "$SOCK" devices 2>/dev/null | grep -qi "conectado" && break; sleep 0.1; done
  sleep 0.5
}
# caso SERVICIO USUARIO CONTRASEÑA ESPERADO(entra|no) DESCRIPCIÓN
caso() {
  local rc; printf '%s\n' "$3" | timeout 40 pamtester "$1" "$2" authenticate >/dev/null 2>&1; rc=$?
  local got=no; [[ $rc -eq 0 ]] && got=entra
  if [[ "$got" == "$4" ]]; then echo "OK   $1 · $5 → $got"; else echo "FALLA $1 · $5 → $got (esperado $4)"; fallos=1; fi
}

echo "== contraseña O móvil (sudo, polkit, ssh: WAIT_LINE)"
movil approve;  caso mlt-wait mltest "$PW" entra "móvil aprueba, contraseña buena"
                caso mlt-wait mltest "mala" entra "móvil aprueba, contraseña mala (el móvil basta)"
movil deny;     caso mlt-wait mltest "$PW" entra "móvil rechaza, contraseña buena"
                caso mlt-wait mltest "mala" no "móvil rechaza, contraseña mala"
movil ninguno;  caso mlt-wait mltest "$PW" entra "sin móvil conectado, contraseña buena"
                caso mlt-wait mltest "mala" no "sin móvil conectado, contraseña mala"
movil ignore;   caso mlt-wait mltest "$PW" entra "móvil sin responder (6 s), contraseña buena"
movil approve;  caso mlt-wait mltest2 "$PW" entra "usuario sin móvil, aunque el de otro aprueba: contraseña buena"
                caso mlt-wait mltest2 "mala" no "usuario sin móvil, aunque el de otro aprueba: contraseña mala"

echo "== contraseña Y móvil (sudo, polkit, ssh en modo estricto: STRICT_LINE)"
movil approve;  caso mlt-strict mltest "$PW" entra "móvil aprueba, contraseña buena"
                caso mlt-strict mltest "mala" no "móvil aprueba, contraseña mala"
                caso mlt-strict mltest2 "$PW" no "el móvil de otro usuario no vale"
movil deny;     caso mlt-strict mltest "$PW" no "móvil rechaza, contraseña buena"
movil ignore;   caso mlt-strict mltest "$PW" no "móvil sin responder, contraseña buena"
movil ninguno;  caso mlt-strict mltest "$PW" no "sin móvil conectado, contraseña buena"

echo "== servicio parado"
movil ninguno; kill "$DPID" 2>/dev/null; wait "$DPID" 2>/dev/null; rm -f "$SOCK"
caso mlt-wait mltest "$PW" entra "sin servicio, contraseña buena (la contraseña siempre funciona)"
caso mlt-wait mltest "mala" no "sin servicio, contraseña mala"
caso mlt-strict mltest "$PW" no "estricto sin servicio: no se entra (recuperar con «mobilelogin-gdm off»)"
exit $fallos
