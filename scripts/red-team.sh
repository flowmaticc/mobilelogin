#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Batería adversarial («red team») de MobileLogin. Ataca el servicio INSTALADO como lo haría
# un usuario local sin privilegios o un cliente malicioso, y un servicio de pruebas con el
# móvil simulado para los tokens y las solicitudes simultáneas.
#
#   scripts/red-team.sh            (en una máquina virtual DESECHABLE, con sudo sin contraseña)
#
# Requisitos: MobileLogin instalado y en marcha (servicio de root), python3, sudo, y los
# binarios de desarrollo en $B (mobilelogind y phone-sim; por defecto target/debug).
# Crea y borra un usuario local «mlrojo». Para el servicio unos segundos (prueba RT-13).
# No usa contraseñas reales ni toca la configuración PAM del sistema.
# Documentación de cada prueba: docs/red-team.md.
set -uo pipefail
# Este guion crea usuarios, toca /etc/pam.d y para o sustituye servicios: solo en una máquina virtual o contenedor desechable.
if ! systemd-detect-virt -q 2>/dev/null && [[ "${ML_ES_UNA_VM:-}" != 1 ]]; then
  echo "Este guion modifica el sistema (usuarios, PAM, servicios): ejecútalo SOLO en una VM o contenedor desechable." >&2
  echo "Si lo es y no se detecta como tal, repite con ML_ES_UNA_VM=1." >&2
  exit 2
fi
cd "$(dirname "$0")/.."
B="${B:-$PWD/target/debug}"
SOCK=/run/mobilelogin/ctl.sock
CTL=/usr/sbin/mobilelogin-ctl
ATK=mlrojo
FALLOS=0
T="$(mktemp -d)"; chmod 755 "$T"
limpiar() { kill $(jobs -p) 2>/dev/null; wait 2>/dev/null; sudo userdel -r "$ATK" >/dev/null 2>&1; rm -rf "$T"; }
trap limpiar EXIT

bien() { echo "  ✔ $*"; }
mal() { echo "  ✘ $*"; FALLOS=$((FALLOS + 1)); }
titulo() { echo; echo "== $*"; }
# Ejecuta como el atacante (usuario local normal, sin sudo).
como() { sudo -u "$ATK" -- "$@"; }
# Envía una petición JSON al socket de control y devuelve la primera respuesta.
pide() {  # pide [--como USUARIO] JSON [SOCKET]
  local who=""; [[ "$1" == --como ]] && { who="$2"; shift 2; }
  local cmd=(python3 -I -c '
import socket, sys
s = socket.socket(socket.AF_UNIX); s.settimeout(8); s.connect(sys.argv[2])
s.sendall(sys.argv[1].encode() + b"\n")
d = b""
while not d.endswith(b"\n"):
    c = s.recv(65536)
    if not c: break
    d += c
print(d.decode(errors="replace").strip() or "EOF")' "$1" "${2:-$SOCK}")
  if [[ -n "$who" ]]; then sudo -u "$who" -- "${cmd[@]}" 2>&1; else "${cmd[@]}" 2>&1; fi
}
denegado() { grep -q "no autorizado" <<<"$1"; }
vivo() { systemctl is-active --quiet mobilelogind && sudo "$CTL" info >/dev/null 2>&1; }

sudo useradd -m "$ATK" >/dev/null 2>&1 || true
vivo || { echo "El servicio de MobileLogin no está en marcha"; exit 1; }

titulo "RT-01…07 Usuario local sin privilegios: órdenes reservadas a root"
for req in \
  '{"cmd":"authenticate","user":"root","service":"sudo","timeout_s":5}' \
  '{"cmd":"notify","user":"root","service":"gdm-password","timeout_s":5}' \
  '{"cmd":"redeem","token":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}' \
  '{"cmd":"cancel","user":"root"}' \
  '{"cmd":"watch_tokens"}' \
  '{"cmd":"pair_start","user":"'"$ATK"'","addr":null}' \
  '{"cmd":"trust_network","label":"x"}'; do
  r="$(pide --como "$ATK" "$req")"
  op="$(sed -E 's/.*"cmd":"([a-z_]+)".*/\1/' <<<"$req")"
  denegado "$r" && bien "$op: denegado" || mal "$op permitido a un usuario normal: $r"
done

titulo "RT-08…09 Móviles y actividad de otros usuarios"
OTRO="$(sudo "$CTL" devices --json | python3 -I -c 'import json,sys; d=[x for x in json.load(sys.stdin) if not x.get("revoked_at")]; print(d[0]["id"] if d else "")')"
if [[ -n "$OTRO" ]]; then
  r="$(pide --como "$ATK" '{"cmd":"revoke","device_id":"'"$OTRO"'"}')"
  denegado "$r" && bien "quitar el móvil de otro usuario: denegado" || mal "un usuario quitó un móvil ajeno: $r"
  sudo "$CTL" devices | grep -q "$OTRO.*activo" && bien "el móvil ajeno sigue activo" || mal "el móvil ajeno ya no está activo"
else
  echo "  (no hay ningún móvil vinculado: se omite RT-08)"
fi
n="$(pide --como "$ATK" '{"cmd":"devices"}' | python3 -I -c 'import json,sys; print(len(json.loads(sys.stdin.read())["devices"]))')"
[[ "$n" == 0 ]] && bien "un usuario sin móviles no ve los de nadie" || mal "el usuario ve $n móviles ajenos"
n="$(pide --como "$ATK" '{"cmd":"audit","limit":1000}' | python3 -I -c 'import json,sys; e=json.loads(sys.stdin.read())["entries"]; print(sum(1 for x in e if x.get("user") not in (None, "'"$ATK"'")))')"
[[ "$n" == 0 ]] && bien "la actividad que ve no incluye la de otros usuarios" || mal "ve $n registros de otros usuarios"

titulo "RT-10 Permisos del socket, su directorio y los datos"
[[ "$(stat -c '%a %U' /run/mobilelogin)" == "755 root" ]] && bien "/run/mobilelogin: 755 root" || mal "/run/mobilelogin: $(stat -c '%a %U' /run/mobilelogin)"
[[ "$(stat -c '%U' "$SOCK")" == root ]] && bien "socket de root" || mal "socket de $(stat -c %U "$SOCK")"
como test -r /var/lib/mobilelogin/db.sqlite 2>/dev/null && mal "el usuario puede leer la base de datos" || bien "la base de datos no es legible para usuarios"
como sh -c 'echo x >> /usr/sbin/mobilelogind' 2>/dev/null && mal "el usuario modificó el servicio" || bien "los binarios no son modificables por usuarios"
como sh -c 'echo x > /run/mobilelogin/x' 2>/dev/null && mal "el usuario escribe en /run/mobilelogin" || bien "el usuario no puede crear ficheros junto al socket"

titulo "RT-11 Agotar el socket con conexiones ociosas (300, como usuario normal)"
como python3 -I -c '
import socket, time
s = []
for _ in range(300):
    c = socket.socket(socket.AF_UNIX); c.connect("'"$SOCK"'"); s.append(c)
time.sleep(12)' & HOLD=$!
sleep 1.5
r="$(pide '{"cmd":"info"}')"
grep -q '"event":"info"' <<<"$r" && bien "root sigue atendido con 300 conexiones ociosas del atacante" || mal "root sin respuesta: $r"
kill $HOLD 2>/dev/null; wait $HOLD 2>/dev/null

titulo "RT-12 Mensajes malformados al socket de control (como usuario normal)"
como python3 -I -c '
import os, socket, random
random.seed(1)
casos = [b"\n", b"{\n", b"null\n", b"[]\n", b"{\"cmd\":\"nada\"}\n", b"{\"cmd\":123}\n",
         b"x" * 200000 + b"\n", bytes(random.getrandbits(8) for _ in range(5000)) + b"\n",
         b"{\"cmd\":\"audit\",\"limit\":-1}\n", b"{\"cmd\":\"revoke\",\"device_id\":\"" + b"A" * 70000 + b"\"}\n"]
for _ in range(200):
    casos.append(bytes(random.getrandbits(8) for _ in range(random.randint(1, 300))) + b"\n")
for c in casos:
    try:
        s = socket.socket(socket.AF_UNIX); s.settimeout(3); s.connect("'"$SOCK"'"); s.sendall(c); s.recv(100)
    except OSError:
        pass
' 2>/dev/null
vivo && bien "el servicio sigue vivo tras 210 mensajes malformados" || mal "el servicio cayó con mensajes malformados"

titulo "RT-13 Servicio falso en la ruta del sistema (PAM debe ignorarlo)"
if [[ -x "$B/mobilelogind" ]] && command -v pamtester >/dev/null; then
  printf '#%%PAM-1.0\nauth [success=done default=ignore] pam_mobilelogin.so mode=wait timeout=5\nauth requisite pam_deny.so\n' | sudo tee /etc/pam.d/ml-rojo >/dev/null
  sudo systemctl stop mobilelogind
  sudo install -d -o "$ATK" -m 755 /run/mobilelogin
  # El atacante pone su propio servicio, que aprobaría cualquier cosa, en /run/mobilelogin.
  install -m 0755 "$B/mobilelogind" "$T/falso-mobilelogind"
  como "$T/falso-mobilelogind" --db "/tmp/mlrojo-falso.sqlite" --socket "$SOCK" --listen 127.0.0.1:47281 --allow-unattested >/dev/null 2>&1 &
  # (el servicio falso pone su carpeta en 0700: se mira con sudo)
  for _ in $(seq 50); do sudo test -S "$SOCK" && break; sleep 0.1; done
  if [[ "$(sudo stat -c %U "$SOCK" 2>/dev/null)" == "$ATK" ]]; then
    bien "el servicio falso del atacante escucha en $SOCK"
    S0="$(date '+%Y-%m-%d %H:%M:%S')"
    echo x | sudo pamtester ml-rojo "$ATK" authenticate >/dev/null 2>&1 && mal "PAM aceptó un servicio falso" || bien "PAM no da el acceso por bueno"
    sudo journalctl --since "$S0" --no-pager | grep -q "no es de root" && bien "PAM lo rechaza por no ser de root («no es de root; se ignora»)" || mal "PAM no detectó que el servicio no era de root"
  else
    mal "no se pudo montar el servicio falso (prueba no válida)"
  fi
  sudo rm -f /tmp/mlrojo-falso.sqlite*
  sudo pkill -f "$T/falso-mobilelogind"; sleep 1
  sudo rm -rf /run/mobilelogin /etc/pam.d/ml-rojo
  sudo systemctl start mobilelogind; sleep 3
  vivo && bien "servicio real restaurado" || mal "no se pudo restaurar el servicio real"
else
  echo "  (faltan $B/mobilelogind o pamtester: se omite)"
fi

titulo "RT-14…17 Tokens de GNOME y solicitudes simultáneas (servicio de pruebas + móvil simulado)"
if [[ -x "$B/mobilelogind" && -x "$B/phone-sim" ]]; then
  TS="$T/ctl.sock"; ST="$T/sim.json"; U="$(whoami)"
  "$B/mobilelogind" --db "$T/db.sqlite" --socket "$TS" --listen 127.0.0.1:47282 --allow-unattested 2>"$T/d.log" &
  for _ in $(seq 50); do [[ -S "$TS" ]] && break; sleep 0.1; done
  "$B/phone-sim" --state "$ST" pair --payload "$("$B/mobilelogin-ctl" --socket "$TS" pair --user "$U" --json)" >/dev/null
  # Un observador de tokens (como el ayudante de GNOME) recoge lo que se emite.
  python3 -I -c '
import socket, sys
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1]); s.sendall(b"{\"cmd\":\"watch_tokens\"}\n")
f = s.makefile()
for l in f:
    print(l.strip(), flush=True)' "$TS" > "$T/tokens" & W=$!
  sleep 0.5
  "$B/phone-sim" --state "$ST" listen --auto approve --once >/dev/null 2>&1 &
  sleep 0.5
  pide '{"cmd":"notify","user":"'"$U"'","service":"gdm-password","timeout_s":10}' "$TS" >/dev/null
  for _ in $(seq 30); do grep -q '"token"' "$T/tokens" && break; sleep 0.2; done
  TOK="$(grep -m1 '"token"' "$T/tokens" | python3 -I -c 'import json,sys; print(json.loads(sys.stdin.read())["token"])')"
  if [[ -n "$TOK" ]]; then
    bien "aprobación → token emitido a los observadores"
    r1="$(pide '{"cmd":"redeem","token":"'"$TOK"'"}' "$TS")"; r2="$(pide '{"cmd":"redeem","token":"'"$TOK"'"}' "$TS")"
    grep -q "\"user\":\"$U\"" <<<"$r1" && bien "RT-14 el token se canjea una vez para su usuario" || mal "canje: $r1"
    grep -q '"error"' <<<"$r2" && bien "RT-15 el mismo token no sirve dos veces" || mal "token reutilizado: $r2"
  else
    mal "no se emitió ningún token"
  fi
  r="$(pide '{"cmd":"redeem","token":"'"$(head -c 24 /dev/urandom | base64 | tr '+/' '-_' | tr -d =)"'"}' "$TS")"
  grep -q '"error"' <<<"$r" && bien "RT-16 un token inventado no se acepta" || mal "token inventado aceptado: $r"
  # Caducidad: un token sin canjear deja de valer a los 30 s.
  "$B/phone-sim" --state "$ST" listen --auto approve --once >/dev/null 2>&1 & sleep 0.5
  : > "$T/tokens.n"; tail -f -n0 "$T/tokens" > "$T/tokens.n" & TF=$!
  pide '{"cmd":"notify","user":"'"$U"'","service":"gdm-password","timeout_s":10}' "$TS" >/dev/null
  for _ in $(seq 30); do grep -q '"token"' "$T/tokens.n" && break; sleep 0.2; done
  TOK2="$(grep -m1 '"token"' "$T/tokens.n" | python3 -I -c 'import json,sys; print(json.loads(sys.stdin.read())["token"])')"
  kill $TF 2>/dev/null
  sleep 32
  r="$(pide '{"cmd":"redeem","token":"'"$TOK2"'"}' "$TS")"
  grep -q '"error"' <<<"$r" && bien "RT-17 un token caduca a los 30 s" || mal "token caducado aceptado: $r"
  # Solicitudes simultáneas de dos usuarios: el móvil de U aprueba lo que le llega, y la de
  # root (que no tiene móvil) no puede quedar aprobada por él.
  "$B/phone-sim" --state "$ST" listen --auto approve >/dev/null 2>&1 & SIM=$!; sleep 0.5
  "$B/mobilelogin-ctl" --socket "$TS" test --user "$U" --service sudo --timeout 6 > "$T/a1" 2>&1 & A1=$!
  "$B/mobilelogin-ctl" --socket "$TS" test --user root --service sudo --timeout 6 > "$T/a2" 2>&1 & A2=$!
  wait $A1; e1=$?; wait $A2; e2=$?
  kill $SIM 2>/dev/null
  (( e1 == 0 && e2 != 0 )) && bien "RT-18 con solicitudes simultáneas de dos usuarios, el móvil solo aprueba la de su usuario" \
    || mal "solicitudes simultáneas: usuario $e1, root $e2"
  # Y una firma de una solicitud no sirve para otra pendiente a la vez (cruce de aprobaciones).
  "$B/phone-sim" --state "$ST" listen --auto approve --once --capture "$T/cap.json" >/dev/null 2>&1 & sleep 0.5
  "$B/mobilelogin-ctl" --socket "$TS" test --user "$U" --service sudo --timeout 6 >/dev/null 2>&1
  "$B/phone-sim" --state "$ST" listen --auto approve --once --reuse-signature "$T/cap.json" > "$T/cruce" 2>&1 & S2=$!; sleep 0.5
  "$B/mobilelogin-ctl" --socket "$TS" test --user "$U" --service polkit-1 --timeout 4 >/dev/null 2>&1 \
    && mal "RT-19 una firma de otra solicitud aprobó la nueva" || bien "RT-19 la firma de una solicitud no aprueba otra"
  wait $S2 2>/dev/null
  kill $W 2>/dev/null
else
  echo "  (faltan $B/mobilelogind o $B/phone-sim: se omite)"
fi

echo
if (( FALLOS == 0 )); then echo "RESULTADO: todas las pruebas adversariales correctas"; else echo "RESULTADO: $FALLOS prueba(s) fallida(s)"; fi
exit $(( FALLOS > 0 ))
