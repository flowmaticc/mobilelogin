#!/usr/bin/env bash
# Pruebas de regresión de F1–F3 de pam_mobilelogin.c (docs/analisis/pam_mobilelogin.md).
# SOLO en una VM o contenedor desechable, como root: crea /etc/pam.d/mlt.
# Necesita gcc libpam0g-dev pamtester strace python3.
set -u
[[ $EUID -eq 0 ]] || { echo "ejecútalo como root, en una VM"; exit 2; }
# Este guion crea usuarios, toca /etc/pam.d y para o sustituye servicios: solo en una máquina virtual o contenedor desechable.
if ! systemd-detect-virt -q 2>/dev/null && [[ "${ML_ES_UNA_VM:-}" != 1 ]]; then
  echo "Este guion modifica el sistema (usuarios, PAM, servicios): ejecútalo SOLO en una VM o contenedor desechable." >&2
  echo "Si lo es y no se detecta como tal, repite con ML_ES_UNA_VM=1." >&2
  exit 2
fi
cd "$(dirname "$0")/.."
d=$(mktemp -d); fallos=0
trap 'kill $P_hang $P_close $P_approve 2>/dev/null; rm -f /etc/pam.d/mlt; rm -rf "$d"' EXIT
gcc -O2 -fPIC -shared -Wall -Wextra -Werror -o "$d/pam_ml.so" pam/pam_mobilelogin.c -lpam || exit 2
cat > "$d/mock.py" <<'PY'
import socket,sys,time
mode,path=sys.argv[1],sys.argv[2]
s=socket.socket(socket.AF_UNIX); s.bind(path); s.listen(0 if mode=="hang" else 8)
if mode=="hang":
    c=socket.socket(socket.AF_UNIX); c.connect(path)   # llena la cola; nunca se acepta
    time.sleep(600)
while True:
    a,_=s.accept()
    if mode=="close": a.close(); continue
    a.recv(4096)
    a.sendall(b'{"event":"result","outcome":"approved"}\n'); a.close()
PY
svc(){ printf 'auth [success=done default=ignore] %s %s\nauth requisite pam_deny.so\n' "$d/pam_ml.so" "$1" > /etc/pam.d/mlt; }
for m in hang close approve; do python3 -I "$d/mock.py" $m "$d/$m.sock" & eval "P_$m=\$!"; done; sleep 1
chk(){ if [[ "$2" == "$3" ]]; then echo "OK   $1"; else echo "FALLA $1 (salida $3, esperada $2)"; fallos=1; fi; }

# F1: servicio colgado → el módulo debe rendirse (PAM_IGNORE) y la pila seguir; no 124
svc "socket=$d/hang.sock timeout=5"; timeout 20 pamtester mlt root authenticate >/dev/null 2>&1; rc=$?
[[ $rc -ne 124 ]] && rc=ok || rc=124; chk "F1 connect sin plazo" ok $rc
# F2: servicio que cierra al instante → sin SIGPIPE (141)
# strace retrasa connect 0,5 s para que el cierre ocurra siempre antes del envío
svc "socket=$d/close.sock"; strace -f -o /dev/null -e trace=connect --inject=connect:delay_exit=500000 pamtester mlt root authenticate >/dev/null 2>&1; rc=$?
[[ $rc -ne 141 ]] && rc=ok || rc=141; chk "F2 sin SIGPIPE" ok $rc
# F3: modo mal escrito → no autentica
svc "socket=$d/approve.sock mode=tokn"; pamtester mlt root authenticate >/dev/null 2>&1; rc=$?
[[ $rc -ne 0 ]] && rc=denegado || rc=autentica; chk "F3 modo desconocido" denegado $rc
# control: wait sigue aprobando
svc "socket=$d/approve.sock"; pamtester mlt root authenticate >/dev/null 2>&1; rc=$?
[[ $rc -eq 0 ]] && rc=autentica || rc=falla; chk "control: mode=wait aprobado" autentica $rc
exit $fallos
