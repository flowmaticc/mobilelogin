#!/usr/bin/env bash
# Pruebas dinámicas pendientes de docs/red-team.md: 12 (token de otro usuario), 17 (QR caducado)
# y 27 (móvil perdido: se quita desde el PC y deja de valer).
# SOLO en una VM o contenedor desechable, como root. Crea los usuarios mltest y mltest2 y un
# servicio /etc/pam.d/mlt-token; arranca un mobilelogind PROPIO (puerto 47291). Se borra todo.
# Necesita: gcc libpam0g-dev python3 y compilados mobilelogind, mobilelogin-ctl y phone-sim en $B.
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
D=$(mktemp -d); chmod 755 "$D"; SOCK=$D/ctl.sock; fallos=0; pids=()
limpiar() {
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; wait 2>/dev/null
  rm -f /etc/pam.d/mlt-token /etc/pam.d/mlt-wait; userdel -r mltest 2>/dev/null; userdel -r mltest2 2>/dev/null; rm -rf "$D"
}
trap limpiar EXIT
chk(){ if [[ "$2" == "$3" ]]; then echo "OK   $1"; else echo "FALLA $1 (obtenido: $3; esperado: $2)"; fallos=1; fi; }
gcc -O2 -fPIC -shared -Wall -Wextra -Werror -o "$D/pam_ml.so" pam/pam_mobilelogin.c -lpam || exit 2
# Cliente PAM mínimo: responde a cualquier pregunta con el token que recibe como argumento.
cat > "$D/canje.c" <<'C'
#include <security/pam_appl.h>
#include <stdlib.h>
#include <string.h>
#include <stdio.h>
static int conv(int n, const struct pam_message **m, struct pam_response **r, void *d) {
    *r = calloc((size_t)n, sizeof **r);
    for (int i = 0; i < n; i++)
        if (m[i]->msg_style == PAM_PROMPT_ECHO_OFF || m[i]->msg_style == PAM_PROMPT_ECHO_ON)
            (*r)[i].resp = strdup((const char *)d);
    return PAM_SUCCESS;
}
int main(int c, char **v) {
    struct pam_conv cv = {conv, v[3]};
    pam_handle_t *h;
    if (c != 4 || pam_start(v[1], v[2], &cv, &h) != PAM_SUCCESS) return 2;
    int rc = pam_authenticate(h, 0);
    pam_end(h, rc);
    return rc == PAM_SUCCESS ? 0 : 1;
}
C
gcc -o "$D/canje" "$D/canje.c" -lpam || exit 2
for u in mltest mltest2; do userdel -r $u 2>/dev/null; useradd -m -s /bin/false $u; done
printf 'auth required %s socket=%s mode=token\n' "$D/pam_ml.so" "$SOCK" > /etc/pam.d/mlt-token
printf 'auth [success=done default=ignore] %s socket=%s mode=wait timeout=6\nauth requisite pam_deny.so\n' "$D/pam_ml.so" "$SOCK" > /etc/pam.d/mlt-wait

"$B/mobilelogind" --db "$D/db.sqlite" --socket "$SOCK" --listen 127.0.0.1:47291 --allow-unattested --no-revocation-check >"$D/mld.log" 2>&1 & pids+=($!)
for _ in $(seq 50); do [[ -S $SOCK ]] && break; sleep 0.1; done
ctl() { "$B/mobilelogin-ctl" --socket "$SOCK" "$@"; }
vincular() {  # vincular USUARIO ESTADO → 0 si el simulador se vincula
  local pay; pay=$(ctl pair --user "$1" --json) || return 2
  "$B/phone-sim" --state "$2" pair --payload "$pay" --name "Simulador $1" >/dev/null 2>&1
}

echo "== 17 · QR caducado"
PAY=$(ctl pair --user mltest --json)
python3 -I - "$D/db.sqlite" <<'PY'
import sqlite3, sys
c = sqlite3.connect(sys.argv[1]); c.execute("UPDATE pairing_tokens SET expires_at = expires_at - 100000"); c.commit()
PY
"$B/phone-sim" --state "$D/caducado.json" pair --payload "$PAY" >/dev/null 2>&1; chk "17 vincular con un QR caducado" si "$([[ $? -ne 0 ]] && echo si || echo no)"
vincular mltest "$D/dev1.json"; chk "17 control: un QR vigente sí vincula" 0 "$?"

echo "== 12 · token de un usuario canjeado en la sesión de OTRO"
"$B/phone-sim" --state "$D/dev1.json" listen --auto approve >/dev/null 2>&1 & pids+=($!)
sleep 1.5
token() {  # token SERVICIO → imprime un token recién emitido para mltest
  python3 -I - "$SOCK" "$1" <<'PY'
import json, socket, sys
path, service = sys.argv[1:3]
def conn():
    s = socket.socket(socket.AF_UNIX); s.settimeout(15); s.connect(path); return s
w = conn(); w.sendall(b'{"cmd":"watch_tokens"}\n')
n = conn(); n.sendall(json.dumps({"cmd": "notify", "user": "mltest", "service": service, "timeout_s": 30}).encode() + b"\n")
buf = b""
while b"\n" not in buf:
    buf += w.recv(4096)
print(json.loads(buf.split(b"\n")[0])["token"])
PY
}
T1=$(token mlt-a); T2=$(token mlt-b); T3=$(token mlt-c)
chk "12 el servicio emitió tokens" si "$([[ -n $T1 && -n $T2 && -n $T3 ]] && echo si || echo no)"
"$D/canje" mlt-token mltest2 "$T1"; chk "12 token de mltest en la sesión de mltest2 → rechazado" 1 "$?"
"$D/canje" mlt-token mltest2 "$T1"; chk "12 y no se puede reutilizar" 1 "$?"
"$D/canje" mlt-token mltest "$T2"; chk "12 control: token de mltest en la sesión de mltest → vale" 0 "$?"
"$D/canje" mlt-token mltest "$T2"; chk "12 un token ya canjeado no vale otra vez" 1 "$?"
"$D/canje" mlt-token mltest "$(printf 'a%.0s' $(seq 40))"; chk "12 token inventado → rechazado" 1 "$?"
sleep 33
"$D/canje" mlt-token mltest "$T3"; chk "12 token caducado (30 s) → rechazado" 1 "$?"

echo "== 27 · móvil perdido: se quita desde el PC y deja de valer"
ID=$(ctl devices --json | python3 -I -c 'import json,sys; print([d["id"] for d in json.load(sys.stdin) if not d.get("revoked_at")][0])')
printf 'wrong\n' | pamtester mlt-wait mltest authenticate >/dev/null 2>&1; chk "27 con el móvil vigente el servicio responde (control)" 0 "$?"
ctl revoke "$ID" >/dev/null 2>&1; sleep 1
printf 'wrong\n' | timeout 30 pamtester mlt-wait mltest authenticate >/dev/null 2>&1; chk "27 móvil revocado: ya no aprueba" 1 "$?"
exit $fallos
