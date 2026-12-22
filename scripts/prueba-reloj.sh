#!/usr/bin/env bash
# Una solicitud vencida NO se puede revivir atrasando el reloj del PC (p. ej. con un NTP falso).
# SOLO en una VM desechable, como root: ATRASA el reloj del sistema 1 h durante unos segundos y lo
# restaura al terminar. Crea el usuario mltest y arranca un mobilelogind propio (puerto 47293).
# Necesita en $B (cargo build): mobilelogind, mobilelogin-ctl y phone-sim, y python3.
set -u
[[ $EUID -eq 0 ]] || { echo "ejecútalo como root, en una VM"; exit 2; }
cd "$(dirname "$0")/.."
B="${B:-$PWD/target/debug}"
for x in mobilelogind mobilelogin-ctl phone-sim; do [[ -x "$B/$x" ]] || { echo "falta $B/$x (cargo build)"; exit 2; }; done
D=$(mktemp -d); chmod 755 "$D"; SOCK=$D/ctl.sock; SALTO=0; pids=(); fallos=0
limpiar() {
  [[ $SALTO -ne 0 ]] && date -s "@$(( $(date +%s) + SALTO ))" >/dev/null   # devolver el reloj
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; wait 2>/dev/null
  userdel -r mltest 2>/dev/null; rm -rf "$D"
}
trap limpiar EXIT
userdel -r mltest 2>/dev/null; useradd -m -s /bin/false mltest
"$B/mobilelogind" --db "$D/db.sqlite" --socket "$SOCK" --listen 127.0.0.1:47293 --allow-unattested --no-revocation-check >"$D/mld.log" 2>&1 & pids+=($!)
for _ in $(seq 50); do [[ -S $SOCK ]] && break; sleep 0.1; done
PAY=$("$B/mobilelogin-ctl" --socket "$SOCK" pair --user mltest --json) || exit 2
"$B/phone-sim" --state "$D/dev.json" pair --payload "$PAY" >/dev/null || exit 2
chk(){ if [[ "$2" == "$3" ]]; then echo "OK   $1"; else echo "FALLA $1 (obtenido: $3; esperado: $2)"; fallos=1; fi; }
eventos(){ python3 -I - "$D/db.sqlite" "$1" <<'PY'
import sqlite3, sys
print(sqlite3.connect(sys.argv[1]).execute("select count(*) from audit where event=?", (sys.argv[2],)).fetchone()[0])
PY
}

# 1) petición sin bloqueo con plazo de 10 s; el móvil NO está conectado todavía
python3 -I - "$SOCK" <<'PY'
import json, socket, sys
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1])
s.sendall(json.dumps({"cmd": "notify", "user": "mltest", "service": "prueba-reloj", "timeout_s": 10}).encode() + b"\n"); s.recv(4096)
PY
sleep 13                      # ya venció (reloj monótono y de pared)
# 2) un NTP falso atrasa el reloj 1 h: según el reloj de pared la petición «volvió a valer»
SALTO=3600; date -s "@$(( $(date +%s) - SALTO ))" >/dev/null
# 3) ahora se conecta el móvil, que aprobaría todo lo que reciba
"$B/phone-sim" --state "$D/dev.json" listen --auto approve >/dev/null 2>&1 & pids+=($!)
sleep 6
chk "la solicitud vencida no se aprueba tras atrasar el reloj" 0 "$(eventos request_approved)"
exit $fallos
